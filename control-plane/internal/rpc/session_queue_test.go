package rpc

import (
	"errors"
	"fmt"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func newQueueService(t *testing.T) (*ExecutionService, *scheduler.WorkerConn) {
	t.Helper()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { st.Close() })
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	eb := bus.NewEventBus()
	hub := scheduler.NewHub("test", st, eb)
	svc := NewExecutionService(st, vault, eb, hub, "", nil)
	return svc, hub.Register(&v1.WorkerHello{WorkerId: "worker", MaxConcurrency: 8})
}

func submitText(t *testing.T, svc *ExecutionService, sid, text string) *v1.SubmitTurnResponse {
	t.Helper()
	res, err := svc.SubmitTurn(t.Context(), connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId: sid, UserInput: &v1.ChatMessage{Id: text, Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: text}}}},
	}))
	if err != nil {
		t.Fatal(err)
	}
	return res.Msg
}

func dispatched(t *testing.T, w *scheduler.WorkerConn, runID string) *v1.TaskDispatchBundle {
	t.Helper()
	select {
	case frame := <-w.SendCh:
		b := frame.GetDispatchRun()
		if b.GetRunId() != runID {
			t.Fatalf("dispatched %s, want %s", b.GetRunId(), runID)
		}
		return b
	case <-time.After(3 * time.Second):
		t.Fatalf("timeout waiting for %s", runID)
	}
	return nil
}

func TestSessionQueue(t *testing.T) {
	svc, worker := newQueueService(t)
	a := submitText(t, svc, "", "A")
	first := dispatched(t, worker, a.RunId)
	b := submitText(t, svc, a.SessionId, "B")
	c := submitText(t, svc, a.SessionId, "C")
	if b.Status != v1.RunStatus_RUN_STATUS_QUEUED {
		t.Fatalf("second turn bypassed busy session: %v", b.Status)
	}
	other := submitText(t, svc, "", "independent")
	dispatched(t, worker, other.RunId)
	commit := &v1.TaskCommitBundle{RunId: a.RunId, SessionId: a.SessionId,
		FinalMessages:   []*v1.ChatMessage{first.UserInput, {Id: "reply-A", Role: "assistant"}},
		FinalTodos:      []*v1.TodoItem{{Id: "todo-A"}},
		MemoryMutations: []*v1.MemoryMutation{{Op: v1.MemoryMutationOp_MEMORY_MUTATION_OP_UPSERT, Item: &v1.MemoryItem{Slug: "learned-in-A"}}}}
	promoted, err := svc.store.CommitRunBundle(t.Context(), worker.WorkerID, commit, warmAffinityTTLms)
	if err != nil {
		t.Fatal(err)
	}
	svc.hub.CompleteRun(worker.WorkerID, a.RunId, promoted)
	next := dispatched(t, worker, b.RunId)
	if len(next.HistoryMessages) != 2 || next.HistoryMessages[1].Id != "reply-A" || next.UserInput.Id != "B" {
		t.Fatalf("bad history for B: %v", next.HistoryMessages)
	}

	if len(next.Todos) != 0 || len(next.Memories) != 1 || next.Memories[0].Slug != "learned-in-A" {
		t.Fatal("new task must reset todos and retain committed memory")
	}
	for _, id := range []string{a.RunId, c.RunId} {
		commit.RunId = id
		if _, err := svc.store.CommitRunBundle(t.Context(), worker.WorkerID, commit, 0); !errors.Is(err, store.ErrStaleRun) {
			t.Fatalf("accepted non-owner commit: %v", err)
		}
	}
	if _, err := svc.store.UpdateRunStatus(t.Context(), a.RunId, v1.RunStatus_RUN_STATUS_RUNNING, worker.WorkerID, "", 0); !errors.Is(err, store.ErrStaleRun) {
		t.Fatal("reopened finished run")
	}
	if _, err := svc.store.UpdateSession(t.Context(), &v1.UpdateSessionRequest{SessionId: a.SessionId, Title: "renamed"}); err != nil {
		t.Fatal(err)
	}
	completeTurn(t, svc, worker, next)
	last := dispatched(t, worker, c.RunId)
	completeTurn(t, svc, worker, last)
	commit.RunId = a.RunId
	if _, err := svc.store.CommitRunBundle(t.Context(), worker.WorkerID, commit, 0); !errors.Is(err, store.ErrStaleRun) {
		t.Fatal("stale replay after all turns completed")
	}
	detail, err := svc.store.GetSession(t.Context(), a.SessionId)
	if err != nil {
		t.Fatal(err)
	}
	if detail.Summary.ActiveRunId != "" || detail.Summary.Title != "renamed" || len(detail.Messages) != 6 {
		t.Fatalf("bad final summary %v", detail.Summary)
	}
	for i, want := range []string{"A", "reply-A", "B", "reply-B", "C", "reply-C"} {
		if detail.Messages[i].Id != want {
			t.Fatalf("message %d: want %s, got %v", i, want, detail.Messages[i].Id)
		}
	}
}

func completeTurn(t *testing.T, svc *ExecutionService, worker *scheduler.WorkerConn, turn *v1.TaskDispatchBundle) {
	t.Helper()
	messages := append(turn.HistoryMessages, turn.UserInput, &v1.ChatMessage{Id: "reply-" + turn.UserInput.Id, Role: "assistant"})
	next, err := svc.store.CommitRunBundle(t.Context(), worker.WorkerID, &v1.TaskCommitBundle{RunId: turn.RunId, SessionId: turn.SessionId, FinalMessages: messages}, warmAffinityTTLms)
	if err != nil {
		t.Fatal(err)
	}
	svc.hub.CompleteRun(worker.WorkerID, turn.RunId, next)
}

func TestSessionQueueCancellationAndWorkerLoss(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	a := submitText(t, svc, "", "A")
	dispatched(t, worker, a.RunId)
	b := submitText(t, svc, a.SessionId, "B")
	c := submitText(t, svc, a.SessionId, "C")
	d := submitText(t, svc, a.SessionId, "D")
	cancel := func(id string) {
		t.Helper()
		if _, err := svc.CancelRun(ctx, connect.NewRequest(&v1.CancelRunRequest{RunId: id})); err != nil {
			t.Fatal(err)
		}
		rec, err := svc.store.GetRun(ctx, id)
		if err != nil || rec.Status != v1.RunStatus_RUN_STATUS_CANCELLED {
			t.Fatalf("cancel %v: %v", rec, err)
		}
	}
	cancel(b.RunId)
	detail, err := svc.store.GetSession(ctx, a.SessionId)
	if err != nil || detail.Summary.ActiveRunId != a.RunId || len(detail.Messages) != 1 {
		t.Fatalf("cancel changed owner: %v %v", detail, err)
	}
	svc.hub.Unregister(worker, 0)
	lost, err := svc.store.GetRun(ctx, a.RunId)
	if err != nil || lost.Status != v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST {
		t.Fatalf("loss: %v %v", lost, err)
	}
	// Wait for C to move from session queue into the no-worker scheduler queue.
	deadline := time.Now().Add(3 * time.Second)
	for {
		_, err := svc.CancelRun(ctx, connect.NewRequest(&v1.CancelRunRequest{RunId: c.RunId}))
		if err == nil {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal(err)
		}
		time.Sleep(time.Millisecond)
	}
	w := svc.hub.Register(&v1.WorkerHello{WorkerId: "other"})
	last := dispatched(t, w, d.RunId)
	completeTurn(t, svc, w, last)
	if _, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{RunId: a.RunId, SessionId: a.SessionId}, 0); !errors.Is(err, store.ErrStaleRun) {
		t.Fatalf("late commit from lost worker: %v", err)
	}
}

func TestSessionQueueExclusiveOperations(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	a := submitText(t, svc, "", "A")
	first := dispatched(t, worker, a.RunId)
	compact := &v1.SubmitTurnRequest{SessionId: a.SessionId, CompactContext: true}
	inline := &v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{SessionId: a.SessionId}}
	conflict := func(req *v1.SubmitTurnRequest) {
		t.Helper()
		if _, err := svc.SubmitTurn(ctx, connect.NewRequest(req)); connect.CodeOf(err) != connect.CodeAborted {
			t.Fatalf("want conflict, got %v", err)
		}
	}
	conflict(compact)
	conflict(inline)
	if err := svc.store.DeleteSession(ctx, a.SessionId); !errors.Is(err, store.ErrSessionBusy) {
		t.Fatalf("busy delete: %v", err)
	}
	completeTurn(t, svc, worker, first)
	conflict(inline)
	runs, err := svc.store.ListRuns(ctx, a.SessionId, 10)
	if err != nil || len(runs) != 1 {
		t.Fatalf("rejected operation persisted: %v %v", runs, err)
	}
	res, err := svc.SubmitTurn(ctx, connect.NewRequest(compact))
	if err != nil {
		t.Fatal(err)
	}
	bundle := dispatched(t, worker, res.Msg.RunId)
	if !bundle.CompactContext || bundle.UserInput != nil || len(bundle.HistoryMessages) != 2 {
		t.Fatal("invalid compaction bundle")
	}
	b := submitText(t, svc, a.SessionId, "B")
	next, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{RunId: bundle.RunId, SessionId: a.SessionId, FinalMessages: []*v1.ChatMessage{{Id: "summary"}}}, 0)
	if err != nil {
		t.Fatal(err)
	}
	svc.hub.CompleteRun(worker.WorkerID, bundle.RunId, next)
	after := dispatched(t, worker, b.RunId)
	if len(after.HistoryMessages) != 1 || after.HistoryMessages[0].Id != "summary" {
		t.Fatal("B did not use compacted history")
	}
	completeTurn(t, svc, worker, after)
}

func TestSessionQueueConcurrentAdmission(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	sess, err := svc.store.CreateSession(ctx, "default", "race")
	if err != nil {
		t.Fatal(err)
	}
	const count = 16
	start := make(chan struct{})
	var wg sync.WaitGroup
	wg.Add(count)
	for i := range count {
		go func() {
			defer wg.Done()
			<-start
			_, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{SessionId: sess.Summary.Id, UserInput: &v1.ChatMessage{Id: fmt.Sprint(i)}}))
			if err != nil {
				t.Errorf("submit %d: %v", i, err)
			}
		}()
	}
	close(start)
	wg.Wait()
	seen := map[string]bool{}
	for i := range count {
		detail, err := svc.store.GetSession(ctx, sess.Summary.Id)
		if err != nil {
			t.Fatal(err)
		}
		b := dispatched(t, worker, detail.Summary.ActiveRunId)
		if len(b.HistoryMessages) != 2*i || seen[b.UserInput.Id] || len(worker.SendCh) != 0 {
			t.Fatalf("turn %d input=%v history=%d", i, b.UserInput.Id, len(b.HistoryMessages))
		}
		seen[b.UserInput.Id] = true
		completeTurn(t, svc, worker, b)
	}
}

func TestSessionQueueDispatchFailureAdvances(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	a := submitText(t, svc, "", "A")
	first := dispatched(t, worker, a.RunId)
	key := "unreadable"
	if _, err := svc.store.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "broken", Name: "broken"}, &key); err != nil {
		t.Fatal(err)
	}
	res, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId: a.SessionId, UserInput: &v1.ChatMessage{Id: "B"}, MainModelProfileId: "broken",
	}))
	if err != nil || res.Msg.Status != v1.RunStatus_RUN_STATUS_QUEUED {
		t.Fatalf("assembled B too early: %v", err)
	}
	c := submitText(t, svc, a.SessionId, "C")
	completeTurn(t, svc, worker, first)
	last := dispatched(t, worker, c.RunId)
	b, err := svc.store.GetRun(ctx, res.Msg.RunId)
	if err != nil || b.Status != v1.RunStatus_RUN_STATUS_FAILED || b.FinishedAtUnixMs == 0 {
		t.Fatalf("B was not finalized: %v %v", b, err)
	}
	if len(last.HistoryMessages) != 3 || last.HistoryMessages[2].Id != "B" {
		t.Fatal("failed B lost its input")
	}
	completeTurn(t, svc, worker, last)
}
