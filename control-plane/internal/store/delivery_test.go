package store

import (
	"errors"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
	"path/filepath"
	"testing"
)

func TestFinalVersionAtomicReplay(t *testing.T) {
	ctx := t.Context()
	path := filepath.Join(t.TempDir(), "control.db")
	open := func() *SQLiteStore {
		st, err := OpenSQLite(path)
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { st.Close() })
		return st
	}
	st := open()
	session, err := st.CreateSession(ctx, "default", "test")
	if err != nil {
		t.Fatal(err)
	}
	sid := session.Summary.Id
	activate := func(id string, resume bool) *ReadyTurn {
		req := &v1.SubmitTurnRequest{ContinueRun: resume, UserInput: &v1.ChatMessage{Role: "user", Id: id}}
		turn, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: id, SessionId: sid}, req, "")
		if err != nil || turn == nil {
			t.Fatal(err)
		}
		return turn
	}
	activate("a", false)
	bundle := &v1.TaskCommitBundle{RunId: "a", SessionId: sid, CommitVersion: 1,
		FinalTodos:      []*v1.TodoItem{{Content: "keep"}},
		UsageRecords:    []*v1.UsageRecord{{Id: "once"}},
		FileChanges:     []*v1.FileChangeDiff{{Path: "x"}},
		MemoryMutations: []*v1.MemoryMutation{{Op: v1.MemoryMutationOp_MEMORY_MUTATION_OP_UPSERT, Item: &v1.MemoryItem{Slug: "once"}}}}
	ev := &v1.RunEvent{RunId: "a", SessionId: sid, Seq: 1, Payload: &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{}}}
	commit := func() error {
		_, err := st.CommitWorkerRun(ctx, "worker", bundle, 0, ev)
		return err
	}
	if _, err := st.db.Exec("CREATE TRIGGER fail_memory BEFORE INSERT ON memories BEGIN SELECT RAISE(ABORT,'fail'); END"); err != nil {
		t.Fatal(err)
	}
	if err := commit(); err == nil {
		t.Fatal("missing commit failure")
	}
	if events, err := st.ListRunEventsAfter(ctx, "a", 0); err != nil || len(events) != 0 {
		t.Fatal("terminal escaped rollback", events, err)
	}
	if _, err := st.db.Exec("DROP TRIGGER fail_memory"); err != nil {
		t.Fatal(err)
	}
	if err := commit(); err != nil {
		t.Fatal(err)
	}
	st = open()
	if err := commit(); !errors.Is(err, ErrCommitted) {
		t.Fatal("lost ack replay", err)
	}
	bundle.CommitVersion++
	if err := commit(); !errors.Is(err, ErrStaleRun) {
		t.Fatal("accepted a different final version", err)
	}
	if events, err := st.ListRunEventsAfter(ctx, "a", 0); err != nil || len(events) != 1 || !proto.Equal(events[0], ev) {
		t.Fatal(events, err)
	}
	if mem, err := st.ListMemories(ctx, "default"); err != nil || len(mem) != 1 || mem[0].Version != 1 {
		t.Fatal(mem, err)
	}
	if result, err := st.GetSession(ctx, sid); err != nil || len(result.FileChanges) != 1 || len(result.UsageRecords) != 1 {
		t.Fatal(result, err)
	}

	// Simulate the protobuf wire losing presence of an empty repeated field.
	for _, id := range []string{"unchanged", "clear"} {
		if len(activate(id, true).Session.Todos) != 1 {
			t.Fatal("continue lost checklist", id)
		}
		data, err := proto.Marshal(&v1.TaskCommitBundle{RunId: id, SessionId: sid, ReplaceTodos: id == "clear", FinalTodos: []*v1.TodoItem{}})
		if err != nil {
			t.Fatal(err)
		}
		var decoded v1.TaskCommitBundle
		if err := proto.Unmarshal(data, &decoded); err != nil {
			t.Fatal(err)
		}
		if _, err := st.CommitRunBundle(ctx, "w", &decoded, 0); err != nil {
			t.Fatal(err)
		}
	}
	if result, err := st.GetSession(ctx, sid); err != nil || len(result.Todos) != 0 {
		t.Fatal("clear not durable", result, err)
	}
	if len(activate("resume", true).Session.Todos) != 0 {
		t.Fatal("redispatched cleared todos")
	}
}
