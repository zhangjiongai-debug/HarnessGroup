package rpc

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func readTestRelayFrame(r *bufio.Reader) (byte, []byte, error) {
	var hdr [5]byte
	if _, err := io.ReadFull(r, hdr[:]); err != nil {
		return 0, nil, err
	}
	frameType := hdr[0]
	n := binary.BigEndian.Uint32(hdr[1:5])
	payload := make([]byte, n)
	if n > 0 {
		if _, err := io.ReadFull(r, payload); err != nil {
			return 0, nil, err
		}
	}
	return frameType, payload, nil
}

func TestRelayStreamEndToEndAndAuth(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:         dir,
		AuthToken:       "client-secret",
		WorkerAuthToken: "worker-secret",
	}, st)
	if err != nil {
		t.Fatalf("BuildControlServer: %v", err)
	}
	ts := httptest.NewServer(srv.Handler)
	defer ts.Close()

	wsSess, err := st.CreateSession(ctx, "default", "Workspace Session", false)
	if err != nil || wsSess == nil {
		t.Fatalf("create workspace session: %v", err)
	}
	chatSess, err := st.CreateSession(ctx, "default", "Chat Only", true)
	if err != nil || chatSess == nil {
		t.Fatalf("create chat-only session: %v", err)
	}
	wsSessID := wsSess.GetSummary().GetId()
	chatSessID := chatSess.GetSummary().GetId()

	srv.Hub.Register(&v1.WorkerHello{
		WorkerId: "worker-relay-1",
		Hostname: "mac-studio",
		Os:       "darwin",
		Arch:     "arm64",
	})

	// 1. Worker relay stream must reject wrong WorkerAuthToken.
	badWorkerReq, _ := http.NewRequest(http.MethodPost, ts.URL+relayWorkerStreamPath, nil)
	badWorkerReq.Header.Set("X-Harness-Worker-Id", "worker-relay-1")
	badWorkerReq.Header.Set("Authorization", "Bearer wrong-token")
	badWorkerResp, err := http.DefaultClient.Do(badWorkerReq)
	if err != nil {
		t.Fatalf("bad worker req: %v", err)
	}
	badWorkerResp.Body.Close()
	if badWorkerResp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 for wrong worker token, got %d", badWorkerResp.StatusCode)
	}

	// 2. Open worker relay downlink stream with valid WorkerAuthToken.
	workerCtx, workerCancel := context.WithCancel(ctx)
	defer workerCancel()
	workerReq, _ := http.NewRequestWithContext(workerCtx, http.MethodPost, ts.URL+relayWorkerStreamPath, nil)
	workerReq.Header.Set("X-Harness-Worker-Id", "worker-relay-1")
	workerReq.Header.Set("Authorization", "Bearer worker-secret")
	workerResp, err := http.DefaultClient.Do(workerReq)
	if err != nil {
		t.Fatalf("open worker relay stream: %v", err)
	}
	defer workerResp.Body.Close()
	if workerResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 for worker relay stream, got %d", workerResp.StatusCode)
	}

	workerReader := bufio.NewReader(workerResp.Body)
	ft, _, err := readTestRelayFrame(workerReader)
	if err != nil || ft != scheduler.RelayWireKeepalive {
		t.Fatalf("expected initial keepalive frame, got type=%d err=%v", ft, err)
	}

	// 3. Client queries /api/v1/relay/workers.
	listReq, _ := http.NewRequest(http.MethodPost, ts.URL+relayWorkersPath, strings.NewReader(`{"session_id":"`+wsSessID+`"}`))
	listReq.Header.Set("Authorization", "Bearer client-secret")
	listReq.Header.Set("Content-Type", "application/json")
	listResp, err := http.DefaultClient.Do(listReq)
	if err != nil {
		t.Fatalf("list relay workers: %v", err)
	}
	var listBody relayWorkersResponse
	if err := json.NewDecoder(listResp.Body).Decode(&listBody); err != nil {
		t.Fatalf("decode relay workers: %v", err)
	}
	listResp.Body.Close()
	if !listBody.Available || listBody.DefaultWorkerID != "worker-relay-1" || len(listBody.Workers) != 1 {
		t.Fatalf("unexpected relayWorkers response: %+v", listBody)
	}

	// 4. Reject non-loopback port_forward host and chat-only sessions.
	for _, tc := range []struct {
		name   string
		body   string
		status int
	}{
		{"non_loopback", `{"session_id":"` + wsSessID + `","worker_id":"worker-relay-1","kind":"port_forward","target_host":"10.0.0.10","target_port":3000}`, http.StatusForbidden},
		{"chat_only", `{"session_id":"` + chatSessID + `","worker_id":"worker-relay-1","kind":"pty"}`, http.StatusForbidden},
	} {
		req, _ := http.NewRequest(http.MethodPost, ts.URL+relayStreamOpenPath, strings.NewReader(tc.body))
		req.Header.Set("Authorization", "Bearer client-secret")
		req.Header.Set("Content-Type", "application/json")
		resp, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatalf("%s request failed: %v", tc.name, err)
		}
		resp.Body.Close()
		if resp.StatusCode != tc.status {
			t.Fatalf("%s: expected %d, got %d", tc.name, tc.status, resp.StatusCode)
		}
	}

	// 5. Simulate worker loop echoing data back over /api/v1/relay/worker/send.
	workerDone := make(chan error, 1)
	go func() {
		postWorker := func(streamID, op string, body []byte) error {
			req, _ := http.NewRequest(http.MethodPost, ts.URL+relayWorkerSendPath, bytes.NewReader(body))
			req.Header.Set("Authorization", "Bearer worker-secret")
			req.Header.Set("X-Harness-Worker-Id", "worker-relay-1")
			req.Header.Set("X-Harness-Relay-Stream-Id", streamID)
			req.Header.Set("X-Harness-Relay-Op", op)
			resp, err := http.DefaultClient.Do(req)
			if err != nil {
				return err
			}
			resp.Body.Close()
			return nil
		}

		for {
			ft, payload, err := readTestRelayFrame(workerReader)
			if err != nil {
				workerDone <- err
				return
			}
			switch ft {
			case scheduler.RelayWireKeepalive:
				continue
			case scheduler.RelayWireControlJSON:
				var msg scheduler.RelayControlMsg
				if err := json.Unmarshal(payload, &msg); err != nil {
					workerDone <- err
					return
				}
				if msg.Op == "open" {
					ack, _ := json.Marshal(scheduler.RelayControlMsg{
						Op:       "open_ack",
						StreamID: msg.StreamID,
						WorkerID: "worker-relay-1",
						Ok:       true,
						Shell:    "/bin/zsh",
						Cwd:      "/tmp",
					})
					if err := postWorker(msg.StreamID, "open_ack", ack); err != nil {
						workerDone <- err
						return
					}
				} else if msg.Op == "close" {
					workerDone <- nil
					return
				}
			case scheduler.RelayWireData:
				if len(payload) < 2 {
					continue
				}
				sidLen := int(payload[0])
				streamID := string(payload[1 : 1+sidLen])
				data := payload[1+sidLen:]
				if err := postWorker(streamID, "data", append([]byte("echo:"), data...)); err != nil {
					workerDone <- err
					return
				}
				exitJSON, _ := json.Marshal(scheduler.RelayControlMsg{
					Op:       "exit",
					StreamID: streamID,
					ExitCode: 0,
				})
				if err := postWorker(streamID, "exit", exitJSON); err != nil {
					workerDone <- err
					return
				}
				workerDone <- nil
				return
			}
		}
	}()

	// 6. Client opens PTY relay stream, receives open_ack, sends data, reads echo + exit.
	clientCtx, clientCancel := context.WithTimeout(ctx, 5*time.Second)
	defer clientCancel()
	openReq, _ := http.NewRequestWithContext(clientCtx, http.MethodPost, ts.URL+relayStreamOpenPath, strings.NewReader(`{
		"session_id": "`+wsSessID+`",
		"worker_id": "worker-relay-1",
		"kind": "pty",
		"cols": 100,
		"rows": 30
	}`))
	openReq.Header.Set("Authorization", "Bearer client-secret")
	openReq.Header.Set("Content-Type", "application/json")
	openResp, err := http.DefaultClient.Do(openReq)
	if err != nil {
		t.Fatalf("open client relay stream: %v", err)
	}
	defer openResp.Body.Close()
	if openResp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(openResp.Body)
		t.Fatalf("expected 200 on relayStreamOpen, got %d: %s", openResp.StatusCode, string(body))
	}
	streamID := openResp.Header.Get("X-Harness-Relay-Stream-Id")
	if streamID == "" {
		t.Fatalf("missing X-Harness-Relay-Stream-Id header")
	}

	clientReader := bufio.NewReader(openResp.Body)
	ft, payload, err := readTestRelayFrame(clientReader)
	if err != nil || ft != scheduler.RelayWireControlJSON {
		t.Fatalf("expected open_ack control frame, got type=%d err=%v", ft, err)
	}
	var ack scheduler.RelayControlMsg
	if err := json.Unmarshal(payload, &ack); err != nil || !ack.Ok || ack.Shell != "/bin/zsh" {
		t.Fatalf("unexpected open_ack: %+v err=%v", ack, err)
	}

	sendReq, _ := http.NewRequestWithContext(clientCtx, http.MethodPost, ts.URL+relayStreamSendPath, strings.NewReader("hello-relay"))
	sendReq.Header.Set("Authorization", "Bearer client-secret")
	sendReq.Header.Set("X-Harness-Relay-Stream-Id", streamID)
	sendReq.Header.Set("X-Harness-Relay-Op", "data")
	sendResp, err := http.DefaultClient.Do(sendReq)
	if err != nil {
		t.Fatalf("client send data: %v", err)
	}
	sendResp.Body.Close()
	if sendResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on client send, got %d", sendResp.StatusCode)
	}

	ft, dataPayload, err := readTestRelayFrame(clientReader)
	if err != nil || ft != scheduler.RelayWireData || string(dataPayload) != "echo:hello-relay" {
		t.Fatalf("expected echoed data frame, got type=%d payload=%q err=%v", ft, string(dataPayload), err)
	}

	ft, exitPayload, err := readTestRelayFrame(clientReader)
	if err != nil || ft != scheduler.RelayWireControlJSON {
		t.Fatalf("expected exit control frame, got type=%d err=%v", ft, err)
	}
	var exitMsg scheduler.RelayControlMsg
	if err := json.Unmarshal(exitPayload, &exitMsg); err != nil || exitMsg.Op != "exit" || exitMsg.ExitCode != 0 {
		t.Fatalf("unexpected exit frame: %+v err=%v", exitMsg, err)
	}

	select {
	case err := <-workerDone:
		if err != nil {
			t.Fatalf("worker loop error: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatalf("worker loop did not finish in time")
	}
}

func TestTransportConfigPersistenceAndBroadcast(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:         dir,
		AuthToken:       "client-secret",
		WorkerAuthToken: "worker-secret",
	}, st)
	if err != nil {
		t.Fatalf("BuildControlServer: %v", err)
	}
	ts := httptest.NewServer(srv.Handler)
	defer ts.Close()

	srv.Hub.Register(&v1.WorkerHello{
		WorkerId: "worker-cfg-1",
		Hostname: "worker-node",
		Os:       "linux",
		Arch:     "amd64",
	})

	getCfg := func() bool {
		t.Helper()
		req, _ := http.NewRequest(http.MethodGet, ts.URL+transportConfigPath, nil)
		req.Header.Set("Authorization", "Bearer client-secret")
		resp, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatalf("GET transport config: %v", err)
		}
		defer resp.Body.Close()
		if resp.StatusCode != http.StatusOK {
			t.Fatalf("GET transport config status = %d", resp.StatusCode)
		}
		var out struct {
			QuicDirectEnabled bool `json:"quic_direct_enabled"`
		}
		if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
			t.Fatalf("decode transport config: %v", err)
		}
		return out.QuicDirectEnabled
	}

	setCfg := func(enabled bool) bool {
		t.Helper()
		payload := `{"quic_direct_enabled":false}`
		if enabled {
			payload = `{"quic_direct_enabled":true}`
		}
		req, _ := http.NewRequest(http.MethodPost, ts.URL+transportConfigPath, strings.NewReader(payload))
		req.Header.Set("Authorization", "Bearer client-secret")
		req.Header.Set("Content-Type", "application/json")
		resp, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatalf("POST transport config: %v", err)
		}
		defer resp.Body.Close()
		if resp.StatusCode != http.StatusOK {
			t.Fatalf("POST transport config status = %d", resp.StatusCode)
		}
		var out struct {
			QuicDirectEnabled bool `json:"quic_direct_enabled"`
		}
		if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
			t.Fatalf("decode POST transport config: %v", err)
		}
		return out.QuicDirectEnabled
	}

	// 1. Default is true (NAT hole punching / QUIC direct enabled out of the box).
	if !getCfg() {
		t.Fatalf("expected default quic_direct_enabled=true")
	}

	// 2. Worker connects to relay stream and receives initial keepalive + initial quic_config(true).
	workerCtx, workerCancel := context.WithCancel(ctx)
	defer workerCancel()
	workerReq, _ := http.NewRequestWithContext(workerCtx, http.MethodPost, ts.URL+relayWorkerStreamPath, nil)
	workerReq.Header.Set("X-Harness-Worker-Id", "worker-cfg-1")
	workerReq.Header.Set("Authorization", "Bearer worker-secret")
	workerResp, err := http.DefaultClient.Do(workerReq)
	if err != nil {
		t.Fatalf("open worker relay stream: %v", err)
	}
	defer workerResp.Body.Close()

	workerReader := bufio.NewReader(workerResp.Body)
	readQuicConfigFrame := func() bool {
		t.Helper()
		for {
			ft, payload, err := readTestRelayFrame(workerReader)
			if err != nil {
				t.Fatalf("read relay frame: %v", err)
			}
			if ft == scheduler.RelayWireKeepalive {
				continue
			}
			if ft != scheduler.RelayWireControlJSON {
				t.Fatalf("expected control JSON frame, got %d", ft)
			}
			var msg scheduler.RelayControlMsg
			if err := json.Unmarshal(payload, &msg); err != nil {
				t.Fatalf("unmarshal control frame: %v", err)
			}
			if msg.Op != "quic_config" || msg.QuicDirectEnabled == nil {
				t.Fatalf("expected quic_config frame, got %+v", msg)
			}
			return *msg.QuicDirectEnabled
		}
	}

	if got := readQuicConfigFrame(); !got {
		t.Fatalf("expected initial quic_config=true, got false")
	}

	// 3. Toggle OFF -> persisted in SQLite app_meta and broadcast false live to connected worker.
	if setCfg(false) {
		t.Fatalf("expected POST response quic_direct_enabled=false")
	}
	if got := readQuicConfigFrame(); got {
		t.Fatalf("expected broadcast quic_config=false, got true")
	}
	if getCfg() {
		t.Fatalf("expected GET transport config to return persisted false")
	}
	rawMeta, err := st.GetMeta(ctx, transportQuicDirectMetaKey)
	if err != nil || rawMeta != "false" {
		t.Fatalf("expected app_meta[%q]=false, got %q err=%v", transportQuicDirectMetaKey, rawMeta, err)
	}

	// 4. Toggle ON -> broadcast true live.
	if !setCfg(true) {
		t.Fatalf("expected POST response quic_direct_enabled=true")
	}
	if got := readQuicConfigFrame(); !got {
		t.Fatalf("expected broadcast quic_config=true, got false")
	}
}
