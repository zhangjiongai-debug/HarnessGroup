package rpc

import (
	"context"
	"net/http/httptest"
	"path/filepath"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1/harnessv1connect"
)

func isKeepaliveFrame(ev *v1.RunEvent) bool {
	return ev != nil && ev.Seq == 0 && ev.Payload == nil
}

func TestSubscribeRunEventsKeepaliveDuringIdle(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()

	st, err := store.OpenSQLite(filepath.Join(t.TempDir(), "control.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()
	eb := bus.NewEventBus()
	svc := NewExecutionService(st, nil, eb, nil, "", nil)
	svc.runEventKeepalive = 40 * time.Millisecond

	sess, err := st.CreateSession(ctx, "default", "keepalive")
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	sessID := sess.Summary.Id
	runID := "run-keepalive"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: runID, SessionId: sessID, ProjectId: "default", Status: v1.RunStatus_RUN_STATUS_RUNNING}, &v1.SubmitTurnRequest{}, ""); err != nil {
		t.Fatalf("create run: %v", err)
	}
	start := &v1.RunEvent{RunId: runID, SessionId: sessID, Seq: 1, Payload: &v1.RunEvent_StatusChanged{
		StatusChanged: &v1.RunStatusChanged{Status: v1.RunStatus_RUN_STATUS_RUNNING},
	}}
	_ = st.AppendRunEvents(ctx, []*v1.RunEvent{start})
	eb.Publish(start)

	path, h := harnessv1connect.NewExecutionServiceHandler(svc)
	mux := httptest.NewServer(h)
	defer mux.Close()
	_ = path
	client := harnessv1connect.NewExecutionServiceClient(mux.Client(), mux.URL)

	stream, err := client.SubscribeRunEvents(ctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{RunId: runID}))
	if err != nil {
		t.Fatalf("subscribe: %v", err)
	}
	defer stream.Close()

	type recv struct {
		ev  *v1.RunEvent
		err error
		end bool
	}
	ch := make(chan recv, 64)
	go func() {
		for stream.Receive() {
			ch <- recv{ev: stream.Msg()}
		}
		ch <- recv{err: stream.Err(), end: true}
	}()

	keepalives := 0
	deadline := time.After(3 * time.Second)
	for keepalives < 3 {
		select {
		case r := <-ch:
			if r.end {
				t.Fatalf("stream ended early: %v", r.err)
			}
			if isKeepaliveFrame(r.ev) {
				if r.ev.RunId != runID || r.ev.TimestampUnixMs == 0 {
					t.Fatalf("bad keepalive frame: %+v", r.ev)
				}
				keepalives++
			} else if r.ev.Seq != 1 {
				t.Fatalf("unexpected event: %+v", r.ev)
			}
		case <-deadline:
			t.Fatalf("expected keepalive frames during idle, got %d", keepalives)
		}
	}

	// Real events after the idle period are still delivered in order, including ephemeral seq=0 StreamDelta.
	delta := &v1.RunEvent{RunId: runID, SessionId: sessID, Seq: 0, Payload: &v1.RunEvent_StreamDelta{
		StreamDelta: &v1.StreamDelta{MessageId: "m1", Delta: &v1.StreamDelta_Text{Text: "hi"}},
	}}
	done := &v1.RunEvent{RunId: runID, SessionId: sessID, Seq: 2, Payload: &v1.RunEvent_RunCompleted{
		RunCompleted: &v1.RunCompleted{Summary: "ok"},
	}}
	_ = st.AppendRunEvents(ctx, []*v1.RunEvent{delta, done})
	eb.Publish(delta)
	eb.Publish(done)
	_, _ = st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_COMPLETED, "", "", time.Now().UnixMilli())

	var seqs []uint64
	sawDelta := false
	for {
		select {
		case r := <-ch:
			if r.end {
				if r.err != nil {
					t.Fatalf("stream error: %v", r.err)
				}
				goto finished
			}
			if !isKeepaliveFrame(r.ev) {
				if r.ev.GetStreamDelta() != nil {
					sawDelta = true
				}
				seqs = append(seqs, r.ev.Seq)
			}
		case <-time.After(3 * time.Second):
			t.Fatalf("stream did not terminate after terminal event; seqs=%v", seqs)
		}
	}
finished:
	if !sawDelta || len(seqs) != 2 || seqs[0] != 0 || seqs[1] != 2 {
		t.Fatalf("expected live events [0(delta) 2(done)], got seqs=%v sawDelta=%v", seqs, sawDelta)
	}

	// Keepalives and StreamDelta must never be persisted to SQLite.
	stored, err := st.ListRunEventsAfter(ctx, runID, 0)
	if err != nil {
		t.Fatalf("list events: %v", err)
	}
	if len(stored) != 2 {
		t.Fatalf("expected 2 stored durable events, got %d", len(stored))
	}
	for _, ev := range stored {
		if isKeepaliveFrame(ev) {
			t.Fatalf("keepalive persisted: %+v", ev)
		}
		if ev.GetStreamDelta() != nil {
			t.Fatalf("stream delta persisted: %+v", ev)
		}
	}

	// Subscribing to an already finished run replays durable history and closes without keepalives or deltas.
	stream2, err := client.SubscribeRunEvents(ctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{RunId: runID}))
	if err != nil {
		t.Fatalf("subscribe finished: %v", err)
	}
	defer stream2.Close()
	n := 0
	for stream2.Receive() {
		if isKeepaliveFrame(stream2.Msg()) {
			t.Fatalf("keepalive on finished run")
		}
		if stream2.Msg().GetStreamDelta() != nil {
			t.Fatalf("stream delta replayed on finished run")
		}
		n++
	}
	if stream2.Err() != nil || n != 2 {
		t.Fatalf("finished replay: n=%d err=%v", n, stream2.Err())
	}
}

func TestSubscribeRunEventsClosesWhenRunTerminalWithoutEvent(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	st, err := store.OpenSQLite(filepath.Join(t.TempDir(), "control.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()
	eb := bus.NewEventBus()
	svc := NewExecutionService(st, nil, eb, nil, "", nil)
	svc.runEventKeepalive = 30 * time.Millisecond
	sess, _ := st.CreateSession(ctx, "default", "terminal")
	runID := "run-terminal-silent"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: runID, SessionId: sess.Summary.Id, ProjectId: "default", Status: v1.RunStatus_RUN_STATUS_RUNNING}, &v1.SubmitTurnRequest{}, ""); err != nil {
		t.Fatalf("create run: %v", err)
	}
	_, h := harnessv1connect.NewExecutionServiceHandler(svc)
	srv := httptest.NewServer(h)
	defer srv.Close()
	client := harnessv1connect.NewExecutionServiceClient(srv.Client(), srv.URL)
	stream, err := client.SubscribeRunEvents(ctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{RunId: runID}))
	if err != nil {
		t.Fatalf("subscribe: %v", err)
	}
	defer stream.Close()
	doneCh := make(chan error, 1)
	go func() {
		for stream.Receive() {
		}
		doneCh <- stream.Err()
	}()
	time.Sleep(100 * time.Millisecond)
	// Terminal status recorded, but the terminal event never reaches the subscriber.
	final := &v1.RunEvent{RunId: runID, SessionId: sess.Summary.Id, Seq: 1, Payload: &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{}}}
	_ = st.AppendRunEvents(ctx, []*v1.RunEvent{final})
	_, _ = st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_COMPLETED, "", "", time.Now().UnixMilli())
	select {
	case err := <-doneCh:
		if err != nil {
			t.Fatalf("stream error: %v", err)
		}
	case <-time.After(3 * time.Second):
		t.Fatalf("stream kept sending keepalives after run became terminal")
	}

	// Client disconnect stops the handler (no goroutine leak visible as panic); covered by ctx cancellation.
	cctx, ccancel := context.WithCancel(ctx)
	runID += "-silent"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: runID, SessionId: sess.Summary.Id, Status: v1.RunStatus_RUN_STATUS_RUNNING}, &v1.SubmitTurnRequest{}, ""); err != nil {
		t.Fatal(err)
	}
	s3, err := client.SubscribeRunEvents(cctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{RunId: runID, AfterSeq: 1}))
	if err != nil {
		t.Fatalf("subscribe: %v", err)
	}
	if !s3.Receive() || !isKeepaliveFrame(s3.Msg()) {
		t.Fatalf("expected keepalive on silent running run")
	}
	ccancel()
	_ = s3.Close()
}
