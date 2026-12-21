package store

import (
	"path/filepath"
	"testing"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestA01A03ResultQueueAndTaskOwnership(t *testing.T) {
	for _, busy := range []bool{false, true} {
		ctx := t.Context()
		db, err := OpenSQLite(filepath.Join(t.TempDir(), "test.db"))
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { db.Close() })
		session, err := db.CreateSession(ctx, "default", "original")
		if err != nil {
			t.Fatal(err)
		}
		sid := session.Summary.Id
		enqueue := func(id string) {
			_, err := db.EnqueueTurn(ctx, &v1.RunRecord{RunId: id, SessionId: sid, Status: v1.RunStatus_RUN_STATUS_QUEUED}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: id}}, "opts-"+id)
			if err != nil {
				t.Fatal(err)
			}
		}
		enqueue("parent")
		if busy {
			enqueue("busy")
		}
		if err = db.SaveWakeOptions(ctx, "parent", "opts-parent"); err != nil {
			t.Fatal(err)
		}
		task := &v1.BackgroundTask{Id: "agent", RunId: "parent", SessionId: "wrong", Status: "completed", Messages: []*v1.ChatMessage{{Id: "child"}}}
		ev := &v1.RunEvent{SessionId: sid, RunId: "parent", Seq: 1, Payload: &v1.RunEvent_TaskUpdated{TaskUpdated: task}}
		if err = db.AppendRunEvents(ctx, []*v1.RunEvent{ev}); err == nil {
			t.Fatal("accepted mismatched session")
		}
		task.SessionId = sid
		if err = db.AppendRunEvents(ctx, []*v1.RunEvent{ev}); err != nil {
			t.Fatal(err)
		}
		commit := &v1.TaskCommitBundle{RunId: "parent", SessionId: sid, PendingResults: []string{"late result"}, FinalTodos: []*v1.TodoItem{{Id: "keep"}}}
		next, err := db.CommitRunBundle(ctx, "worker", commit, 0)
		if err != nil || next == nil {
			t.Fatalf("promotion %v %v", next, err)
		}
		if !busy && len(next.Session.Todos) != 1 {
			t.Fatal("result reset parent todos")
		}
		if busy {
			if next.RunID != "busy" {
				t.Fatal("result jumped ahead of queue")
			}
			next, err = db.CommitRunBundle(ctx, "worker", &v1.TaskCommitBundle{RunId: "busy", SessionId: sid}, 0)
		}
		if err != nil || next == nil || next.EncryptedOptions != "opts-parent" || !next.Input.Synthetic || next.Input.Blocks[0].GetText() != "late result" {
			t.Fatalf("wake %v %v", next, err)
		}
		if _, err = db.CommitRunBundle(ctx, "worker", commit, 0); err == nil {
			t.Fatal("duplicate wake")
		}
		tasks, err := db.ListBackgroundTasks(ctx, sid)
		if err != nil || len(tasks) != 1 || tasks[0].Messages[0].Id != "child" {
			t.Fatal(tasks, err)
		}
		if other, _ := db.ListBackgroundTasks(ctx, "wrong"); len(other) != 0 {
			t.Fatal("session leak")
		}
	}
}
