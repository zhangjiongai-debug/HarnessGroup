package rpc

import (
	"context"
	"path/filepath"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

func TestBoardSerialClaimAndRecovery(t *testing.T) {
	path := filepath.Join(t.TempDir(), "team.db")
	open := func() *store.SQLiteStore {
		db, e := store.OpenSQLite(path)
		if e != nil {
			t.Fatal(e)
		}
		return db
	}
	db := open()
	svc := ExecutionService{store: db}
	do := func(op string, q commandInput) (any, error) {
		return svc.command(context.Background(), boardCommand{Project: "default", Operation: op, Input: q})
	}
	must := func(op string, q commandInput) *board {
		res, e := do(op, q)
		if e != nil {
			t.Fatal(e)
		}
		return res.(*board)
	}
	a := must("create_task", commandInput{Subject: "a"}).Tasks[0].ID
	b := must("create_task", commandInput{Subject: "b", AddBlockedBy: []string{a}}).Tasks[1].ID
	for _, id := range []string{"no-such-task", a, b} {
		if _, e := do("update_task", commandInput{TaskID: a, AddBlockedBy: []string{id}}); e == nil {
			t.Fatal("invalid dependency accepted", id)
		}
	}
	if _, e := do("claim_task", commandInput{TaskID: b}); e == nil {
		t.Fatal("claimed blocked task")
	}
	var wg sync.WaitGroup
	var wins atomic.Int32
	for i := 0; i < 20; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, e := do("claim_task", commandInput{TaskID: a}); e == nil {
				wins.Add(1)
			}
		}()
	}
	wg.Wait()
	if wins.Load() != 1 {
		t.Fatal(wins.Load())
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	db = open()
	defer db.Close()
	svc.store = db
	state := must("snapshot", commandInput{})
	if state.task(a).Status != "running" || state.task(b).Level != 1 {
		t.Fatal("lost board")
	}
	if e := state.apply("other", "complete_task", commandInput{TaskID: a}); e == nil {
		t.Fatal("non-owner completion")
	}
	state = must("complete_task", commandInput{TaskID: a})
	if state.task(b).Status != "ready" {
		t.Fatal("downstream did not unlock")
	}
	if _, e := do("delete_task", commandInput{TaskID: a}); e == nil {
		t.Fatal("dangling dependency")
	}
	if must("reset_task", commandInput{TaskID: a}).task(b).Status != "blocked" {
		t.Fatal("reset failed")
	}
	must("delete_task", commandInput{TaskID: b})
}

func TestTeamPlanScope(t *testing.T) {
	b := &board{}
	apply := func(actor, op string, q commandInput) {
		if e := b.apply(actor, op, q); e != nil {
			t.Fatal(e)
		}
	}
	apply("lead", "spawn_teammate", commandInput{Name: "dev"})
	apply("lead", "request_plan", commandInput{Teammate: "dev", Task: "work"})
	m := b.member("dev")
	task := commandInput{TaskID: m.Task}
	apply("dev", "submit_plan", commandInput{Plan: "v1"})
	yes := true
	review := commandInput{Approve: &yes, RequestID: m.Plan}
	apply("dev", "submit_plan", commandInput{Plan: "v2"})
	if b.apply("lead", "review_plan", review) == nil || b.apply("dev", "complete_task", task) == nil {
		t.Fatal("stale review or premature completion")
	}
	review.RequestID = m.Plan
	if b.apply("dev", "review_plan", review) == nil {
		t.Fatal("self approval")
	}
	apply("lead", "review_plan", review)
	apply("dev", "complete_task", task)
	apply("lead", "create_task", commandInput{Subject: "next"})
	b.assign(m, b.Tasks[1])
	if !b.gated(m) || b.apply("lead", "review_plan", review) == nil {
		t.Fatal("approval carried into new task")
	}
	apply("lead", "request_shutdown", commandInput{Teammate: m.Name})
	if b.Tasks[1].Status != "ready" || b.Tasks[1].Worktree != "" {
		t.Fatal("release failed")
	}
}
