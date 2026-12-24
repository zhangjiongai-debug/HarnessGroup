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

func TestTodoSnapshotSurvivesDisconnectAndLegacyCommit(t *testing.T) {
	ctx := t.Context()
	st, err := OpenSQLite(filepath.Join(t.TempDir(), "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	for _, mode := range []string{"lost", "legacy", "verified", "cancelled", "paused"} {
		t.Run(mode, func(t *testing.T) {
			sess, err := st.CreateSession(ctx, "default", mode)
			if err != nil {
				t.Fatal(err)
			}
			sid := sess.Summary.Id
			_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: mode, SessionId: sid}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Role: "user", Id: mode}}, "")
			if err != nil {
				t.Fatal(err)
			}
			items := []*v1.TodoItem{
				{Id: "first", Status: v1.TodoStatus_TODO_STATUS_COMPLETED, Source: "model"},
				{Id: "pub", Status: v1.TodoStatus_TODO_STATUS_IN_PROGRESS, Content: "publish", ToolUseId: "call", Attempt: 2},
				{Id: "later", Status: v1.TodoStatus_TODO_STATUS_PENDING},
			}
			ev := &v1.RunEvent{RunId: mode, SessionId: sid, Seq: 1, Payload: &v1.RunEvent_TodosUpdated{TodosUpdated: &v1.TodosUpdated{Todos: items}}}
			if _, err := st.AppendWorkerEvents(ctx, "w", []*v1.RunEvent{ev}); err != nil {
				t.Fatal(err)
			}
			live, err := st.GetSession(ctx, sid)
			if err != nil || !proto.Equal(live.Todos[1], items[1]) {
				t.Fatal(err, live)
			}
			want := "unverified"
			if mode == "lost" {
				want = "failed"
				_, err = st.UpdateRunStatus(ctx, mode, v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST, "w", "lost", 100)
			} else {
				c := &v1.TaskCommitBundle{RunId: mode, SessionId: sid, CommitVersion: 1, FinalTodos: items, ReplaceTodos: true}
				switch mode {
				case "verified":
					items[1].Status = v1.TodoStatus_TODO_STATUS_COMPLETED
					items[1].Source = "github"
					items[1].Target = "github:owner/repo publish.yml v1 app.zip abc"
					want = ""
				case "cancelled":
					c.Cancelled = true
					want = mode
				case "paused":
					c.PauseDetail = "test"
					want = mode
				}
				_, err = st.CommitRunBundle(ctx, "w", c, 0)
			}
			if err != nil {
				t.Fatal(err)
			}
			final, err := st.GetSession(ctx, sid)
			if err != nil || len(final.Todos) != 3 {
				t.Fatal(err, final)
			}
			result := final.Todos[1]
			if result.Outcome != want || result.ToolUseId != "call" || result.Attempt != 2 ||
				!proto.Equal(final.Todos[0], items[0]) || !proto.Equal(final.Todos[2], items[2]) {
				t.Fatal(final.Todos)
			}
			if mode == "verified" {
				if !proto.Equal(result, items[1]) {
					t.Fatal(result)
				}
			} else if result.Status != v1.TodoStatus_TODO_STATUS_PENDING {
				t.Fatal(result)
			}
		})
	}
}
