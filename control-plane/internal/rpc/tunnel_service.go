package rpc

import (
	"context"
	"errors"
	"io"
	"strings"
	"sync"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const warmAffinityTTLms = 15 * 60 * 1000 // 15 minutes soft affinity cache hint

type WorkerTunnelService struct {
	store      store.Store
	bus        *bus.EventBus
	hub        *scheduler.Hub
	reconGrace time.Duration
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
			},
		},
	}
	var sendMu sync.Mutex
	safeSend := func(f *v1.ControlToWorkerFrame) error {
		sendMu.Lock()
		defer sendMu.Unlock()
		return stream.Send(f)
	}
	if err := safeSend(welcome); err != nil {
		return err
	}

	// 2. 200ms RunEvent coalescing batch writer for high-frequency token deltas.
	batchCh := make(chan *v1.RunEvent, 1024)
	flushImmediateCh := make(chan chan struct{}, 16)
	doneCh := make(chan struct{})
	var batchWG sync.WaitGroup
	batchWG.Add(1)
	go func() {
		defer batchWG.Done()
		ticker := time.NewTicker(200 * time.Millisecond)
		defer ticker.Stop()

		var pending []*v1.RunEvent
		flush := func() {
			if len(pending) == 0 {
				return
			}
			if err := s.store.AppendRunEvents(context.Background(), pending); err == nil {
				maxSeq := pending[len(pending)-1].Seq
				_ = safeSend(&v1.ControlToWorkerFrame{
					ControlSeq: conn.NextSeq(),
					Frame:      &v1.ControlToWorkerFrame_AckEventSeq{AckEventSeq: maxSeq},
				})
			}
			pending = pending[:0]
		}

		for {
			select {
			case ev := <-batchCh:
				pending = append(pending, ev)
				if !isStreamDelta(ev) || len(pending) >= 128 {
					flush()
				}
			case ack := <-flushImmediateCh:
			drainLoop:
				for {
					select {
					case ev := <-batchCh:
						pending = append(pending, ev)
					default:
						flush()
						close(ack)
						break drainLoop
					}
				}
			case <-ticker.C:
				flush()
			case <-doneCh:
				for {
					select {
					case ev := <-batchCh:
						pending = append(pending, ev)
					default:
						flush()
						return
					}
				}
			}
		}
	}()

	// 3. Outbound pump sending ControlToWorkerFrames from Hub.
	errCh := make(chan error, 1)
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			case <-doneCh:
				return
			case frame := <-conn.SendCh:
				if err := safeSend(frame); err != nil {
					select {
					case errCh <- err:
					default:
					}
					return
				}
			}
		}
	}()

	defer func() {
		close(doneCh)
		batchWG.Wait()
	}()

	// The Rust worker emits the terminal event before RunCommit. Clients reload
	// the session on that event, so keep it private until the handoff is durable.
	terminal := make(map[string]*v1.RunEvent)
	publish := func(ev *v1.RunEvent) {
		s.bus.Publish(ev)
		select {
		case batchCh <- ev:
		default:
			_ = s.store.AppendRunEvents(context.WithoutCancel(ctx), []*v1.RunEvent{ev})
		}
	}

	// 4. Inbound pump processing frames from the Rust worker.
	for {
		select {
		case sendErr := <-errCh:
			return sendErr
		default:
		}

		in, err := stream.Receive()
		if errors.Is(err, io.EOF) {
			return nil
		}
		if err != nil {
			return err
		}

		switch f := in.Frame.(type) {
		case *v1.WorkerToControlFrame_Heartbeat:
			if f.Heartbeat != nil {
				s.hub.UpdateHeartbeat(conn.WorkerID, f.Heartbeat)
			}

		case *v1.WorkerToControlFrame_UpdateReport:
			if f.UpdateReport != nil && f.UpdateReport.Status != nil {
				s.hub.UpdateWorkerUpdateStatus(conn.WorkerID, f.UpdateReport.Status)
			}

		case *v1.WorkerToControlFrame_RunEvent:
			ev := f.RunEvent
			if ev == nil {
				continue
			}
			if ev.TimestampUnixMs == 0 {
				ev.TimestampUnixMs = time.Now().UnixMilli()
			}
			if bus.IsTerminalEvent(ev) {
				rec, err := s.store.GetRun(ctx, ev.RunId)
				if err != nil || rec.SessionId != ev.SessionId || (rec.WorkerId != "" && rec.WorkerId != conn.WorkerID) {
					continue
				}
				if rec.FinishedAtUnixMs == 0 {
					terminal[ev.RunId] = ev
				} else if rec.Status != v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST && ev.Seq > rec.LatestSeq {
					// Also support workers that send the commit first.
					if rec.Status == v1.RunStatus_RUN_STATUS_FAILED && (ev.GetRunCompleted() != nil || ev.GetRunPaused() != nil) {
						ev.Payload = &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{
							Code: "RUN_FAILED", Message: rec.ErrorMessage, Retryable: true,
						}}
					}
					publish(ev)
				}
				continue
			}
			// Persist milestone state transitions immediately before broadcasting.
			switch p := ev.Payload.(type) {
			case *v1.RunEvent_StatusChanged:
				if p.StatusChanged != nil {
					if _, err := s.store.UpdateRunStatus(ctx, ev.RunId, p.StatusChanged.Status, conn.WorkerID, "", 0); err != nil {
						continue
					}
				}
			case *v1.RunEvent_InterruptRaised:
				if p.InterruptRaised != nil {
					if _, err := s.store.UpdateRunStatus(ctx, ev.RunId, v1.RunStatus_RUN_STATUS_WAITING_APPROVAL, conn.WorkerID, "", 0); err != nil {
						continue
					}
					_ = s.store.SavePendingInterrupt(ctx, p.InterruptRaised)
				}
			}
			publish(ev)

		case *v1.WorkerToControlFrame_RunCommit:
			if f.RunCommit == nil {
				continue
			}
			// Drain any buffered RunEvents before committing final state.
			flushed := make(chan struct{})
			flushImmediateCh <- flushed
			<-flushed

			ev := terminal[f.RunCommit.RunId]
			delete(terminal, f.RunCommit.RunId)
			if err := s.checkGitCapture(context.WithoutCancel(ctx), verifiedCapture, f.RunCommit, ev); err != nil {
				return connect.NewError(connect.CodeInternal, err)
			}
			next, err := s.store.CommitRunBundle(context.WithoutCancel(ctx), conn.WorkerID, f.RunCommit, warmAffinityTTLms)
			if errors.Is(err, store.ErrInvalidArtifact) {
				// Preserve the conversation and release the queue even if a receipt was invalid.
				c := f.RunCommit
				c.Artifacts = nil
				c.ErrorMessage = strings.TrimSpace(c.ErrorMessage + "\n" + err.Error())
				if ev != nil && !c.Cancelled {
					ev.Payload = &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{Code: "ARTIFACT_INVALID", Message: c.ErrorMessage, Retryable: true}}
				} else if status := ev.GetStatusChanged(); status != nil {
					status.Detail = c.ErrorMessage
				}
				next, err = s.store.CommitRunBundle(context.WithoutCancel(ctx), conn.WorkerID, c, warmAffinityTTLms)
			}
			if errors.Is(err, store.ErrStaleRun) || errors.Is(err, store.ErrNotFound) {
				continue
			}
			if err != nil {
				return connect.NewError(connect.CodeInternal, err)
			}
			if ev != nil {
				publish(ev)
			}
			s.hub.CompleteRun(conn.WorkerID, f.RunCommit.RunId, next)
		}
	}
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
