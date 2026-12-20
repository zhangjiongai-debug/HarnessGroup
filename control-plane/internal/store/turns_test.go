package store

import (
	"errors"
	"path/filepath"
	"testing"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestAdmissionAcrossConnectionsAndCommitRollback(t *testing.T) {
	ctx := t.Context()
	path := filepath.Join(t.TempDir(), "queue.db")
	open := func() *SQLiteStore {
		t.Helper()
		st, err := OpenSQLite(path)
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { st.Close() })
		return st
	}
	dbs := []*SQLiteStore{open(), open()}
	st := dbs[0]
	session, err := st.CreateSession(ctx, "default", "shared")
	if err != nil {
		t.Fatal(err)
	}
	sid := session.Summary.Id
	type result struct {
		turn *ReadyTurn
		err  error
	}
	start := make(chan struct{})
	results := make(chan result, 2)
	for i, id := range []string{"A", "B"} {
		go func() {
			<-start
			turn, err := dbs[i].EnqueueTurn(ctx,
				&v1.RunRecord{RunId: id, SessionId: sid, Status: v1.RunStatus_RUN_STATUS_QUEUED},
				&v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: id}}, "options-"+id)
			results <- result{turn, err}
		}()
	}
	close(start)
	var active *ReadyTurn
	for range dbs {
		r := <-results
		if r.err != nil {
			t.Fatal(r.err)
		}
		if r.turn != nil {
			if active != nil {
				t.Fatal("two connections acquired the same session")
			}
			active = r.turn
		}
	}
	if active == nil {
		t.Fatal("no owner")
	}
	other := map[string]string{"A": "B", "B": "A"}[active.RunID]
	commit := &v1.TaskCommitBundle{RunId: active.RunID, SessionId: sid, FinalMessages: []*v1.ChatMessage{active.Input, {Id: "reply"}},
		ArchiveDelta: []*v1.ChatMessage{active.Input}, GoalReviews: []string{"met"}, GitOutcome: &v1.GitOutcome{HeadSha: "base"}}

	// Trigger a write failure after the queue head has been selected. Neither
	// history nor ownership may move forward until the transaction succeeds.
	if _, err := st.db.ExecContext(ctx, `CREATE TRIGGER fail_session BEFORE UPDATE ON sessions
		BEGIN SELECT RAISE(ABORT, 'injected failure'); END`); err != nil {
		t.Fatal(err)
	}
	if next, err := st.CommitRunBundle(ctx, "worker", commit, 0); err == nil || next != nil {
		t.Fatal("failed commit dispatched a turn")
	}
	detail, err := dbs[1].GetSession(ctx, sid)
	if err != nil || detail.Summary.ActiveRunId != active.RunID || len(detail.Messages) != 1 || len(detail.Archive) != 0 || len(detail.GoalReviews) != 0 {
		t.Fatalf("rollback: %v, %v", detail, err)
	}
	if captured, err := dbs[1].HasGitCapture(ctx, sid); err != nil || captured {
		t.Fatalf("capture marker escaped rollback: %v, %v", captured, err)
	}
	if _, err := st.db.ExecContext(ctx, "DROP TRIGGER fail_session"); err != nil {
		t.Fatal(err)
	}
	next, err := dbs[1].CommitRunBundle(ctx, "worker", commit, 0)
	if err != nil || next == nil || next.RunID != other || next.EncryptedOptions != "options-"+other || len(next.Session.Messages) != 2 || len(next.Session.Archive) != 1 || len(next.Session.GoalReviews) != 1 {
		t.Fatalf("promotion: %v, %v", next, err)
	}
	if captured, err := st.HasGitCapture(ctx, sid); err != nil || !captured {
		t.Fatalf("missing committed capture marker: %v, %v", captured, err)
	}
	if _, err := st.CommitRunBundle(ctx, "worker", commit, 0); !errors.Is(err, ErrStaleRun) {
		t.Fatalf("accepted replay: %v", err)
	}
}
