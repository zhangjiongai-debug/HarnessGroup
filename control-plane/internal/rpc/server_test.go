package rpc_test

import (
	"bytes"
	"context"
	"crypto/tls"
	"io"
	"net"
	"net/http"
	"path/filepath"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/rpc"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1/harnessv1connect"
	"golang.org/x/net/http2"
)

func newH2CClient() *http.Client {
	return &http.Client{
		Transport: &http2.Transport{
			AllowHTTP: true,
			DialTLSContext: func(ctx context.Context, network, addr string, _ *tls.Config) (net.Conn, error) {
				var d net.Dialer
				return d.DialContext(ctx, network, addr)
			},
		},
	}
}

func TestControlPlaneEndToEndStatelessFlow(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()

	tmpDir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(tmpDir, "control.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	baseURL := "http://" + ln.Addr().String()

	cp, err := rpc.BuildControlServer(ctx, rpc.ServerConfig{
		DataDir:   tmpDir,
		PublicURL: baseURL,
	}, st)
	if err != nil {
		t.Fatalf("build server: %v", err)
	}
	httpSrv := &http.Server{Handler: cp.Handler}
	go func() { _ = httpSrv.Serve(ln) }()
	defer httpSrv.Close()

	h2Client := newH2CClient()
	catClient := harnessv1connect.NewCatalogServiceClient(h2Client, baseURL)
	clusClient := harnessv1connect.NewClusterAdminServiceClient(h2Client, baseURL)
	execClient := harnessv1connect.NewExecutionServiceClient(h2Client, baseURL)
	// Use gRPC wire option on tunnel client to verify native tonic gRPC compatibility!
	tunClient := harnessv1connect.NewWorkerTunnelServiceClient(h2Client, baseURL, connect.WithGRPC())

	// 1. Store encrypted API key in ModelProfile vault and verify plaintext never leaks back.
	secretKey := "sk-live-secret-987654"
	upProf, err := catClient.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{
			Id:        "deepseek-main",
			Name:      "DeepSeek Prod",
			Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
			BaseUrl:   "https://api.deepseek.com/v1",
			Model:     "deepseek-chat",
			Stream:    true,
			IsDefault: true,
		},
		ApiKey: &secretKey,
	}))
	if err != nil {
		t.Fatalf("upsert profile: %v", err)
	}
	if !upProf.Msg.Profile.HasApiKey || upProf.Msg.Profile.MaskedApiKey == secretKey {
		t.Fatalf("expected masked key, got %+v", upProf.Msg.Profile)
	}

	// 2. Seed a project memory & skill to verify assembly into TaskDispatchBundle.
	_, err = catClient.UpsertMemory(ctx, connect.NewRequest(&v1.UpsertMemoryRequest{
		ProjectId: "default",
		Memory: &v1.MemoryItem{
			Slug:       "arch-rule",
			Name:       "Architecture Rule",
			MemoryType: "project",
			Body:       "Workers are 100% stateless.",
		},
	}))
	if err != nil {
		t.Fatalf("upsert memory: %v", err)
	}

	// 3. Connect simulated stateless worker over reverse gRPC bidi tunnel.
	bidi := tunClient.OpenTunnel(ctx)
	if err := bidi.Send(&v1.WorkerToControlFrame{
		Frame: &v1.WorkerToControlFrame_Hello{
			Hello: &v1.WorkerHello{
				WorkerId:       "mac-worker-1",
				Hostname:       "macbook-pro",
				Os:             "darwin",
				Arch:           "arm64",
				Labels:         map[string]string{"xcode": "true"},
				MaxConcurrency: 2,
				ApiVersion:     "v1.0.0",
			},
		},
	}); err != nil {
		t.Fatalf("send hello: %v", err)
	}
	welcomeFrame, err := bidi.Receive()
	if err != nil || welcomeFrame.GetWelcome() == nil {
		t.Fatalf("expected welcome frame, got %v (err=%v)", welcomeFrame, err)
	}

	workersRes, err := clusClient.ListWorkers(ctx, connect.NewRequest(&v1.ListWorkersRequest{}))
	if err != nil || len(workersRes.Msg.Workers) != 1 {
		t.Fatalf("expected 1 online worker, got %v (err=%v)", workersRes, err)
	}

	// 4. Worker loop in goroutine: receives TaskDispatchBundle, streams delta, raises approval interrupt,
	//    waits for ResolveInterrupt, then sends TaskCommitBundle with MemoryMutation + Git diff.
	workerErrCh := make(chan error, 1)
	go func() {
		defer close(workerErrCh)
		defer bidi.CloseRequest()

		var bundle *v1.TaskDispatchBundle
		for {
			f, err := bidi.Receive()
			if err != nil {
				workerErrCh <- err
				return
			}
			if d := f.GetDispatchRun(); d != nil {
				bundle = d
				break
			}
		}

		// Verify secret API key and project memory were injected in-memory into TaskDispatchBundle!
		if bundle.Models.GetMain().GetApiKey() != secretKey {
			t.Errorf("worker expected decrypted api_key, got %q", bundle.Models.GetMain().GetApiKey())
		}
		if len(bundle.Memories) != 1 || bundle.Memories[0].Slug != "arch-rule" {
			t.Errorf("worker expected memory arch-rule, got %+v", bundle.Memories)
		}

		// Emit stream delta (seq=1) & tool interrupt (seq=2)
		_ = bidi.Send(&v1.WorkerToControlFrame{
			Frame: &v1.WorkerToControlFrame_RunEvent{
				RunEvent: &v1.RunEvent{
					RunId:     bundle.RunId,
					SessionId: bundle.SessionId,
					Seq:       1,
					Payload: &v1.RunEvent_StreamDelta{
						StreamDelta: &v1.StreamDelta{
							MessageId: "m-assist-1",
							Delta:     &v1.StreamDelta_Text{Text: "Checking workspace..."},
						},
					},
				},
			},
		})
		_ = bidi.Send(&v1.WorkerToControlFrame{
			Frame: &v1.WorkerToControlFrame_RunEvent{
				RunEvent: &v1.RunEvent{
					RunId:     bundle.RunId,
					SessionId: bundle.SessionId,
					Seq:       2,
					Payload: &v1.RunEvent_InterruptRaised{
						InterruptRaised: &v1.InterruptRequest{
							InterruptId:     "int-1",
							RunId:           bundle.RunId,
							SessionId:       bundle.SessionId,
							Kind:            v1.InterruptKind_INTERRUPT_KIND_TOOL_APPROVAL,
							ToolName:        "bash",
							InputJson:       `{"command":"git status","bypass_sandbox":true}`,
							Reason:          "Requires bypass_sandbox",
							SuggestedPrefix: "git status",
						},
					},
				},
			},
		})

		// Wait for ResolveInterrupt from Control Plane (ignoring AckEventSeq frames)
		for {
			f, err := bidi.Receive()
			if err != nil {
				workerErrCh <- err
				return
			}
			if res := f.GetResolveInterrupt(); res != nil {
				if res.Decision != v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_ONCE {
					t.Errorf("unexpected interrupt decision: %v", res.Decision)
				}
				break
			}
		}

		// Commit final state + new memory mutation + terminal RunCompleted event (seq=3)
		finalAssistant := &v1.ChatMessage{
			Id:   "m-assist-1",
			Role: "assistant",
			Blocks: []*v1.ContentBlock{
				{Kind: &v1.ContentBlock_Text{Text: "Done! Workspace is clean."}},
			},
		}
		_ = bidi.Send(&v1.WorkerToControlFrame{
			Frame: &v1.WorkerToControlFrame_RunCommit{
				RunCommit: &v1.TaskCommitBundle{
					RunId:         bundle.RunId,
					SessionId:     bundle.SessionId,
					FinalMessages: []*v1.ChatMessage{bundle.UserInput, finalAssistant},
					MemoryMutations: []*v1.MemoryMutation{
						{
							Op: v1.MemoryMutationOp_MEMORY_MUTATION_OP_UPSERT,
							Item: &v1.MemoryItem{
								Slug:       "learned-fact",
								Name:       "Learned Fact",
								MemoryType: "feedback",
								Body:       "Tests pass on darwin/arm64.",
							},
						},
					},
					GitOutcome: &v1.GitOutcome{
						HeadSha:              "abc1234",
						UncommittedDiffPatch: "diff --git a/a.txt b/a.txt\n+hello\n",
					},
				},
			},
		})
		_ = bidi.Send(&v1.WorkerToControlFrame{
			Frame: &v1.WorkerToControlFrame_RunEvent{
				RunEvent: &v1.RunEvent{
					RunId:     bundle.RunId,
					SessionId: bundle.SessionId,
					Seq:       3,
					Payload: &v1.RunEvent_RunCompleted{
						RunCompleted: &v1.RunCompleted{Summary: "Done"},
					},
				},
			},
		})
	}()

	// 5. UI submits turn targeting darwin worker via label selector!
	subRes, err := execClient.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "default",
		Target: &v1.ComputeTarget{
			Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: "os=darwin,xcode=true"},
		},
		UserInput: &v1.ChatMessage{
			Role: "user",
			Blocks: []*v1.ContentBlock{
				{Kind: &v1.ContentBlock_Text{Text: "Run git status"}},
			},
		},
	}))
	if err != nil {
		t.Fatalf("submit turn: %v", err)
	}

	// 6. Subscribe to RunEvents with after_seq=0, resolve interrupt when raised, and read until completion.
	evStream, err := execClient.SubscribeRunEvents(ctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{
		RunId:    subRes.Msg.RunId,
		AfterSeq: 0,
	}))
	if err != nil {
		t.Fatalf("subscribe events: %v", err)
	}
	defer evStream.Close()

	var sawDelta, sawInterrupt, sawComplete bool
	for evStream.Receive() {
		ev := evStream.Msg()
		switch p := ev.Payload.(type) {
		case *v1.RunEvent_StreamDelta:
			sawDelta = true
		case *v1.RunEvent_InterruptRaised:
			sawInterrupt = true
			_, err := execClient.ResolveInterrupt(ctx, connect.NewRequest(&v1.ResolveInterruptRequest{
				Resolution: &v1.InterruptResolution{
					InterruptId: p.InterruptRaised.InterruptId,
					RunId:       subRes.Msg.RunId,
					Decision:    v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_ONCE,
				},
			}))
			if err != nil {
				t.Fatalf("resolve interrupt: %v", err)
			}
		case *v1.RunEvent_RunCompleted:
			sawComplete = true
		}
	}
	if err := evStream.Err(); err != nil {
		t.Fatalf("event stream error: %v", err)
	}
	if !sawDelta || !sawInterrupt || !sawComplete {
		t.Fatalf("missing expected events: delta=%v interrupt=%v complete=%v", sawDelta, sawInterrupt, sawComplete)
	}

	if werr := <-workerErrCh; werr != nil && werr != io.EOF {
		t.Fatalf("worker tunnel err: %v", werr)
	}

	// 7. Verify session messages, warm_worker_id affinity, and optimistic MemoryMutation persistence!
	sessRes, err := catClient.GetSession(ctx, connect.NewRequest(&v1.GetSessionRequest{
		SessionId: subRes.Msg.SessionId,
	}))
	if err != nil {
		t.Fatalf("get session: %v", err)
	}
	if len(sessRes.Msg.Session.Messages) != 2 {
		t.Fatalf("expected 2 persisted messages, got %d", len(sessRes.Msg.Session.Messages))
	}
	if sessRes.Msg.Session.Summary.WarmWorkerId != "mac-worker-1" {
		t.Fatalf("expected warm_worker_id=mac-worker-1, got %q", sessRes.Msg.Session.Summary.WarmWorkerId)
	}

	memRes, err := catClient.ListMemories(ctx, connect.NewRequest(&v1.ListMemoriesRequest{ProjectId: "default"}))
	if err != nil || len(memRes.Msg.Memories) != 2 {
		t.Fatalf("expected 2 memories after mutation commit, got %+v (err=%v)", memRes, err)
	}

	// 8. Verify streaming artifact PUT + GET round-trip.
	payload := []byte("compiled binary artifact bytes 1234567890")
	putReq, _ := http.NewRequestWithContext(ctx, http.MethodPut,
		baseURL+"/api/v1/artifacts/art-test-1?run_id="+subRes.Msg.RunId+"&filename=out.bin",
		bytes.NewReader(payload))
	putReq.Header.Set("Authorization", "Bearer "+cp.Artifacts.MintToken(subRes.Msg.SessionId, subRes.Msg.RunId))
	putResp, err := http.DefaultClient.Do(putReq)
	if err != nil || putResp.StatusCode != http.StatusOK {
		t.Fatalf("artifact upload failed: status=%v err=%v", putResp, err)
	}
	_ = putResp.Body.Close()

	getResp, err := http.DefaultClient.Get(baseURL + "/api/v1/artifacts/art-test-1")
	if err != nil || getResp.StatusCode != http.StatusOK {
		t.Fatalf("artifact download failed: status=%v err=%v", getResp, err)
	}
	downloaded, _ := io.ReadAll(getResp.Body)
	_ = getResp.Body.Close()
	if !bytes.Equal(downloaded, payload) {
		t.Fatalf("artifact payload mismatch: got %q", downloaded)
	}
}
