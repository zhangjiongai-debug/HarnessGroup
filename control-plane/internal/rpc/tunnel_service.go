package rpc

import (
	"context"
	"crypto/subtle"
	"errors"
	"io"
	"strconv"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const warmAffinityTTLms = 15 * 60 * 1000 // 15 minutes soft affinity cache hint

type WorkerTunnelService struct {
	oauth         *ChatGPTOAuthManager
	store         store.Store
	bus           *bus.EventBus
	hub             *scheduler.Hub
	reconGrace      time.Duration
	workerAuthToken string
	onRunComplete   func(runID, sessionID string)
	onRunTerminal   func(runID, sessionID string)
}

func NewWorkerTunnelService(st store.Store, eb *bus.EventBus, hub *scheduler.Hub) *WorkerTunnelService {
	return &WorkerTunnelService{
		store:      st,
		bus:        eb,
		hub:        hub,
		reconGrace: 10 * time.Second,
	}
}

func (s *WorkerTunnelService) OpenTunnel(
	ctx context.Context,
	stream *connect.BidiStream[v1.WorkerToControlFrame, v1.ControlToWorkerFrame],
) error {
	// 1. Expect initial WorkerHello handshake frame.
	first, err := stream.Receive()
	if err != nil {
		return err
	}
	helloFrame, ok := first.Frame.(*v1.WorkerToControlFrame_Hello)
	if !ok || helloFrame.Hello == nil || helloFrame.Hello.WorkerId == "" {
		return connect.NewError(connect.CodeInvalidArgument, errors.New("first tunnel frame must be WorkerHello with worker_id"))
	}
	if s.workerAuthToken != "" {
		if subtle.ConstantTimeCompare([]byte(helloFrame.Hello.AuthToken), []byte(s.workerAuthToken)) != 1 {
			return connect.NewError(connect.CodeUnauthenticated, errors.New("invalid worker auth_token"))
		}
	}

	conn := s.hub.Register(helloFrame.Hello)
	defer s.hub.Unregister(conn, s.reconGrace)
	// v1 workers only send GitOutcome after both Git trees were captured.
	// A legacy worker may send HEAD and an empty patch even if git diff failed.
	verifiedCapture := stream.RequestHeader().Get("X-Harness-Git-Snapshot") == "v1"

	// Send WelcomeAck immediately before any dispatched runs.
	welcome := &v1.ControlToWorkerFrame{
		ControlSeq: conn.NextSeq(),
		Frame: &v1.ControlToWorkerFrame_Welcome{
			Welcome: &v1.WelcomeAck{
				ApiVersion:           APIVersion,
				InstanceId:           s.hub.InstanceID(),
				HeartbeatIntervalSec: 10,
				SupportsRunAck:       true,
			},
		},
	}
	if err := stream.Send(welcome); err != nil {
		return err
	}
	send := func(frame *v1.ControlToWorkerFrame) error {
		frame.ControlSeq = conn.NextSeq()
		return stream.Send(frame)
	}
	scoped := stream.RequestHeader().Get("X-Harness-Run-Ack") == "v1"
	ack := func(a *v1.RunAck) error {
		if !scoped {
			if a.EventSeq == 0 {
				return nil
			}
			return send(&v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_AckEventSeq{AckEventSeq: a.EventSeq}})
		}
		return send(&v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_RunAck{RunAck: a}})
	}

	resolutions, err := s.store.PendingResolutions(ctx, conn.WorkerID)
	if err != nil {
		return err
	}
	for _, res := range resolutions {
		if err := send(&v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_ResolveInterrupt{ResolveInterrupt: res}}); err != nil {
			return err
		}
	}

	// One writer owns batching, commit barriers and all outbound frames.
	// Disconnect on any persistence error so the worker replays unacked data.
	incoming := make(chan *v1.WorkerToControlFrame, 128)
	receiveErr := make(chan error, 1)
	done := make(chan struct{})
	defer close(done)
	go func() {
		defer close(incoming)
		for {
			frame, err := stream.Receive()
			if err != nil {
				receiveErr <- err
				return
			}
			select {
			case incoming <- frame:
			case <-done:
				return
			}
		}
	}()
	ticker := time.NewTicker(100 * time.Millisecond)
	defer ticker.Stop()
	batches := map[string][]*v1.RunEvent{}
	count := 0
	durable := context.WithoutCancel(ctx)
	flush := func() error {
		for id, batch := range batches {
			fresh, err := s.store.AppendWorkerEvents(durable, conn.WorkerID, batch)
			delete(batches, id)
			if errors.Is(err, store.ErrStaleRun) || errors.Is(err, store.ErrNotFound) {
				// A run may have lost its lease during the outage. Its commit
				// will be explicitly rejected. Don't block unrelated runs.
				if scoped {
					if err := ack(&v1.RunAck{RunId: id, EventSeq: batch[len(batch)-1].Seq, Rejected: true}); err != nil {
						return err
					}
				}
				continue
			}
			if err != nil {
				return err
			}
			for _, ev := range fresh {
				if !isStreamDelta(ev) {
					s.bus.Publish(ev)
				}
				if bs := ev.GetBrowserState(); bs != nil {
					s.hub.PublishBrowserEvent(conn.WorkerID, &v1.BrowserStreamEvent{
						SessionId:       ev.SessionId,
						State:           bs,
						TimestampUnixMs: ev.TimestampUnixMs,
					})
				}
			}
			if err := ack(&v1.RunAck{RunId: id, EventSeq: batch[len(batch)-1].Seq}); err != nil {
				return err
			}
		}
		count = 0
		return nil
	}

	terminal := map[string]*v1.RunEvent{}
	for {
		select {
		case <-ctx.Done():
			_ = flush()
			return ctx.Err()
		case frame := <-conn.SendCh:
			if err := send(frame); err != nil {
				return err
			}
			s.hub.NotifyWorkerWritable(conn)
		case <-ticker.C:
			if err := flush(); err != nil {
				return err
			}
		case in, ok := <-incoming:
			if !ok {
				if err := flush(); err != nil {
					return err
				}
				err := <-receiveErr
				if errors.Is(err, io.EOF) {
					return nil
				}
				return err
			}
			switch f := in.Frame.(type) {
			case *v1.WorkerToControlFrame_Refresh:
				q := f.Refresh
				if q == nil {
					continue
				}
				if s.oauth == nil || !conn.ClaimRefresh(q.RunId, q.ProfileId) {
					diag.Log("worker_token_refresh_request", map[string]any{"run_id": q.RunId, "profile_id": q.ProfileId, "worker_id": conn.WorkerID, "granted": false})
					conn.Send(&v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_Refreshed{Refreshed: &v1.TokenRefreshResponse{RequestId: q.RequestId, Error: "无有效的运行刷新授权"}}})
					continue
				}
				go func() {
					refreshCtx, cancel := context.WithTimeout(ctx, 20*time.Second)
					defer cancel()
					result := &v1.TokenRefreshResponse{RequestId: q.RequestId}
					diag.Log("worker_token_refresh_request", map[string]any{"run_id": q.RunId, "profile_id": q.ProfileId, "worker_id": conn.WorkerID, "granted": true})
					token, expiresAtMs, err := s.oauth.AccessTokenWithExpiry(refreshCtx, q.ProfileId, true)
					if err != nil || token == "" {
						result.Error = "请重新登录 ChatGPT"
						errText := ""
						if err != nil {
							errText = err.Error()
						}
						diag.Log("worker_token_refresh_result", map[string]any{"run_id": q.RunId, "profile_id": q.ProfileId, "worker_id": conn.WorkerID, "success": false, "error": errText})
					} else {
						diag.Log("worker_token_refresh_result", map[string]any{"run_id": q.RunId, "profile_id": q.ProfileId, "worker_id": conn.WorkerID, "success": true, "expiry_remaining_ms": diag.RemainingMs(expiresAtMs)})

						result.AccessToken = token
						if expiresAtMs > 0 {
							// Backward-compatible expiry transport: on success `error` is unused (workers
							// only read it when access_token is empty), so carry the expiry there as
							// "expires_at_unix_ms=<n>" without changing the wire schema.
							result.Error = chatGPTRefreshExpiryPrefix + strconv.FormatInt(expiresAtMs, 10)
						}
					}
					conn.Send(&v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_Refreshed{Refreshed: result}})
				}()
			case *v1.WorkerToControlFrame_Heartbeat:
				if f.Heartbeat != nil {
					s.hub.UpdateHeartbeat(conn.WorkerID, f.Heartbeat)
				}
			case *v1.WorkerToControlFrame_UpdateReport:
				if f.UpdateReport != nil && f.UpdateReport.Status != nil {
					st := f.UpdateReport.Status
					diag.Log("worker_update_report", map[string]any{
						"worker_id":       conn.WorkerID,
						"phase":           st.GetPhase().String(),
						"current_version": st.GetCurrentVersion(),
						"target_version":  st.GetTargetVersion(),
						"latest_version":  st.GetLatestVersion(),
						"commit":          st.GetCommit(),
						"message":         truncDiag(RedactSecrets(st.GetMessage()), 500),
						"error":           truncDiag(RedactSecrets(st.GetError()), 1000),
					})
					s.hub.UpdateWorkerUpdateStatus(conn.WorkerID, f.UpdateReport.Status)
				}
			case *v1.WorkerToControlFrame_WorkspaceActionResult:
				if f.WorkspaceActionResult != nil {
					s.hub.CompleteWorkspaceAction(f.WorkspaceActionResult)
				}
			case *v1.WorkerToControlFrame_BrowserStream:
				if f.BrowserStream != nil {
					s.hub.PublishBrowserEvent(conn.WorkerID, f.BrowserStream)
				}
			case *v1.WorkerToControlFrame_RunEvent:
				ev := f.RunEvent
				if ev == nil {
					continue
				}
				if ev.TimestampUnixMs == 0 {
					ev.TimestampUnixMs = time.Now().UnixMilli()
				}
				if isStreamDelta(ev) {
					s.bus.Publish(ev)
					if ev.Seq == 0 {
						// Ephemeral streaming deltas bypass SQLite persistence, batching, and RunAck.
						continue
					}
				}
				// ACP audit rows are persisted once during RunCommit to avoid duplicate writes (item 67).
				if bus.IsTerminalEvent(ev) {
					if !scoped {
						// Older implementations may send the commit first.
						rec, err := s.store.GetRun(ctx, ev.RunId)
						if err != nil {
							return err
						}
						if rec.FinishedAtUnixMs != 0 {
							if rec.WorkerId == conn.WorkerID && rec.SessionId == ev.SessionId && ev.Seq > rec.LatestSeq && rec.Status != v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST {
								if rec.Status == v1.RunStatus_RUN_STATUS_FAILED {
									ev.Payload = &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{Code: "RUN_FAILED", Message: rec.ErrorMessage, Retryable: true}}
								}
								if err := s.store.AppendRunEvents(durable, []*v1.RunEvent{ev}); err != nil {
									return err
								}
								diagRunEvent(conn.WorkerID, ev)
								s.bus.Publish(ev)
							}
							continue
						}
					}
					terminal[ev.RunId] = ev
					continue
				}
				diagRunEvent(conn.WorkerID, ev)
				batches[ev.RunId] = append(batches[ev.RunId], ev)
				count++
				if !isStreamDelta(ev) || count >= 128 {
					if err := flush(); err != nil {
						return err
					}
				}
			case *v1.WorkerToControlFrame_RunCommit:
				c := f.RunCommit
				if c == nil {
					continue
				}
				if err := flush(); err != nil {
					return err
				}
				ev := terminal[c.RunId]
				if scoped && (ev == nil || c.CommitVersion == 0) {
					return errors.New("missing terminal event or commit version")
				}
				delete(terminal, c.RunId)
				a, err := s.commit(durable, conn.WorkerID, verifiedCapture, c, ev)
				if err != nil {
					return err
				}
				if err := ack(a); err != nil {
					return err
				}
			}
		}
	}
}

func (s *WorkerTunnelService) commit(ctx context.Context, workerID string, verified bool, c *v1.TaskCommitBundle, ev *v1.RunEvent) (*v1.RunAck, error) {
	if err := s.checkGitCapture(ctx, verified, c, ev); err != nil {
		return nil, err
	}
	if len(c.ActivityLogs) > 0 {
		var projID string
		if sess, err := s.store.GetSession(ctx, c.SessionId); err == nil && sess != nil && sess.Summary != nil {
			projID = sess.Summary.ProjectId
		}
		persistAcpAuditsFromCommit(ctx, s.store, projID, c)
	}
	persist := func() (*store.ReadyTurn, error) {
		return s.store.CommitWorkerRun(ctx, workerID, c, warmAffinityTTLms, ev)
	}
	next, err := persist()
	if errors.Is(err, store.ErrInvalidArtifact) {
		c.Artifacts = nil
		c.ErrorMessage = strings.TrimSpace(c.ErrorMessage + "\n" + err.Error())
		if ev != nil && !c.Cancelled {
			ev.Payload = &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{Code: "ARTIFACT_INVALID", Message: c.ErrorMessage, Retryable: true}}
		} else if status := ev.GetStatusChanged(); status != nil {
			status.Detail = c.ErrorMessage
		}
		next, err = persist()
	}
	a := &v1.RunAck{RunId: c.RunId, CommitVersion: c.CommitVersion, EventSeq: ev.GetSeq()}
	switch {
	case errors.Is(err, store.ErrCommitted):
		// The previous response was lost. Never republish or promote twice.
		return a, nil
	case errors.Is(err, store.ErrStaleRun), errors.Is(err, store.ErrNotFound):
		a.Rejected = true
		a.EventSeq = 0
		return a, nil
	case err != nil:
		return nil, err
	}
	if ev != nil {
		diagRunEvent(workerID, ev)
		s.bus.Publish(ev)
	}
	s.hub.CompleteRun(workerID, c.RunId, next)
	if s.onRunComplete != nil && !c.Cancelled && c.ErrorMessage == "" && c.PauseReason == v1.PauseReason_PAUSE_REASON_UNSPECIFIED && c.PauseDetail == "" {
		s.onRunComplete(c.RunId, c.SessionId)
	}
	if s.onRunTerminal != nil {
		s.onRunTerminal(c.RunId, c.SessionId)
	}
	return a, nil
}

// Normalize ambiguous empty outcomes before persistence. A legacy worker with
// no previous patch and no reported changes has nothing to overwrite.
func (s *WorkerTunnelService) checkGitCapture(ctx context.Context, verified bool, commit *v1.TaskCommitBundle, terminal *v1.RunEvent) error {
	git := commit.GitOutcome
	if git == nil || git.UncommittedDiffPatch != "" || (verified && git.HeadSha != "" && len(git.ChangedFiles) == 0) {
		return nil
	}
	commit.GitOutcome = nil
	if !verified && len(git.ChangedFiles) == 0 {
		session, err := s.store.GetSession(ctx, commit.SessionId)
		if errors.Is(err, store.ErrNotFound) {
			return nil // CommitRunBundle will reject stale commits.
		}
		if err != nil {
			return err
		}
		if session.LatestDiffPatch == "" {
			return nil
		}
	}
	reason := "工作端未能确认 Git 变更已完整采集，保留上一轮快照。请使用支持 Git 快照的工作端重试。"
	if commit.ErrorMessage != "" {
		reason = commit.ErrorMessage + "\n" + reason
	}
	commit.ErrorMessage = reason
	if commit.Cancelled {
		if status := terminal.GetStatusChanged(); status != nil {
			status.Detail = reason
		}
	} else if terminal != nil {
		terminal.Payload = &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{
			Code: "GIT_CAPTURE_UNCONFIRMED", Message: reason, Retryable: true,
		}}
	}
	return nil
}

func isStreamDelta(ev *v1.RunEvent) bool {
	_, ok := ev.Payload.(*v1.RunEvent_StreamDelta)
	return ok
}
