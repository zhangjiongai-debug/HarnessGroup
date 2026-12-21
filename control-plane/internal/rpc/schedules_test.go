package rpc

import (
	"path/filepath"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestCronFields(t *testing.T) {
	now := time.Date(2026, 12, 20, 9, 30, 0, 0, time.UTC)
	for _, expr := range []string{"* * * *", "* * * * * *", "60 * * * *", "0 24 * * *", "0 0 0 * *", "0 0 * 13 *", "* * * * 8", "* * * * 3-2", "*/0 * * * *", "0, * * * *", "1/2 * * * *", "0 9 * */1/2 *"} {
		if _, err := cronMatches(expr, now); err == nil {
			t.Error(expr)
		}
	}
	for expr, want := range map[string]bool{"*/15 8-10 1,20 * 1-5": true, "30 9 * 12 7": true, "30 9 1 * 0": true, "30 9 * * 1-5": false, "0-59/7 * * * *": false} {
		if got, err := cronMatches(expr, now); err != nil || got != want {
			t.Error(expr, got, err)
		}
	}
}
func cronDo(t *testing.T, s *ExecutionService, op string, q commandInput) *schedule {
	t.Helper()
	v, e := s.command(t.Context(), boardCommand{Project: "default", Operation: op, Input: q})
	if e != nil {
		t.Fatal(op, e)
	}
	return v.(*schedule)
}
func TestCronRestartAndDedup(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "rules.db")
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	open := func() (*ExecutionService, *scheduler.WorkerConn) {
		db, e := store.OpenSQLite(path)
		if e != nil {
			t.Fatal(e)
		}
		eb := bus.NewEventBus()
		hub := scheduler.NewHub("test", db, eb)
		return NewExecutionService(db, vault, eb, hub, "", nil), hub.Register(&v1.WorkerHello{WorkerId: "worker", MaxConcurrency: 8})
	}
	svc, w := open()
	no := false
	q := commandInput{Cron: "* * * * *", Prompt: "durable"}
	cronDo(t, svc, "schedule_cron", q)
	q.Durable = &no
	q.Prompt = "temporary"
	if len(cronDo(t, svc, "schedule_cron", q).Rules) != 2 {
		t.Fatal("temporary missing")
	}
	now := time.Now().Add(2 * time.Minute)
	if err := svc.advanceSchedules(t.Context(), now); err != nil {
		t.Fatal(err)
	}
	before := cronDo(t, svc, "list_crons", commandInput{})
	if len(before.Runs) != 2 {
		t.Fatal(before)
	}
	for i := 1; i >= 0; i-- {
		completeTurn(t, svc, w, dispatched(t, w, before.Runs[i].ID))
	}
	svc.store.Close()
	svc, w = open()
	defer svc.store.Close()
	if err := svc.advanceSchedules(t.Context(), now); err != nil {
		t.Fatal(err)
	}
	got := cronDo(t, svc, "list_crons", commandInput{})
	if len(got.Rules) != 1 || got.Rules[0].Prompt != "durable" || len(got.Runs) != 2 || !got.Runs[0].Done {
		t.Fatal(got)
	}
	if err := svc.advanceSchedules(t.Context(), now.Add(time.Minute)); err != nil {
		t.Fatal(err)
	}
	got = cronDo(t, svc, "list_crons", commandInput{})
	if len(got.Runs) != 3 || got.Runs[0].Prompt != "durable" {
		t.Fatal(got)
	}
	completeTurn(t, svc, w, dispatched(t, w, got.Runs[0].ID))
}

func TestCronValidationToggleAndFailure(t *testing.T) {
	svc, _ := newQueueService(t)
	ctx := t.Context()
	foreign, err := svc.store.CreateSession(ctx, "other", "foreign")
	if err != nil {
		t.Fatal(err)
	}
	for _, q := range []commandInput{
		{Timezone: "Invalid/Zone"}, {Mode: "unknown"}, {Mode: "session", Session: foreign.Summary.Id},
	} {
		q.Prompt = "test"
		q.Cron = "* * * * *"
		if _, e := svc.command(ctx, boardCommand{Project: "default", Operation: "schedule_cron", Input: q}); e == nil {
			t.Error(q)
		}
	}
	sess, err := svc.store.CreateSession(ctx, "default", "bound")
	if err != nil {
		t.Fatal(err)
	}
	q := commandInput{Mode: "session", Session: sess.Summary.Id, Prompt: "test", Cron: "0 9 * * *", Timezone: "Asia/Shanghai"}
	rule := cronDo(t, svc, "schedule_cron", q).Rules[0]
	enabled := false
	toggle := commandInput{ID: rule.ID, Enabled: &enabled}
	cronDo(t, svc, "enable_cron", toggle)
	now := time.Now().UTC().AddDate(0, 0, 2).Truncate(24 * time.Hour).Add(time.Hour)
	if err := svc.advanceSchedules(ctx, now); err != nil {
		t.Fatal(err)
	}
	enabled = true
	if len(cronDo(t, svc, "enable_cron", toggle).Runs) != 0 {
		t.Fatal("disabled rule fired")
	}
	if err := svc.store.DeleteSession(ctx, q.Session); err != nil {
		t.Fatal(err)
	}
	if err := svc.advanceSchedules(ctx, now); err != nil {
		t.Fatal(err)
	}
	b := cronDo(t, svc, "list_crons", commandInput{})
	if len(b.Runs) != 1 || b.Runs[0].Status != "FAILED" || b.Runs[0].Error == "" || !b.Rules[0].Enabled {
		t.Fatal(b)
	}
}

func TestCronDispatchAndHistory(t *testing.T) {
	svc, w := newQueueService(t)
	ctx := t.Context()
	no := false
	now := time.Now().Add(2 * time.Minute)
	q := commandInput{Cron: "* * * * *", Timezone: "Asia/Shanghai", Prompt: "report", Recurring: &no, Worker: w.WorkerID}
	r := cronDo(t, svc, "schedule_cron", q).Rules[0]
	if r.Mode != "isolated" || !r.Durable {
		t.Fatal(r)
	}
	tick := func() {
		t.Helper()
		if err := svc.advanceSchedules(ctx, now); err != nil {
			t.Fatal(err)
		}
	}
	tick()
	tick()
	b := cronDo(t, svc, "list_crons", commandInput{})
	if len(b.Runs) != 1 || b.Rules[0].Enabled {
		t.Fatal(b)
	}
	run := b.Runs[0]
	d := dispatched(t, w, run.ID)
	if d.ProjectId != "default" || d.Target.GetWorkerId() != w.WorkerID || !d.Policy.HeadlessBackground || len(d.HistoryMessages) != 0 {
		t.Fatal(d)
	}
	ev := &v1.RunEvent{RunId: run.ID, SessionId: d.SessionId, Seq: 1, Payload: &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{Summary: "report ready", TotalUsage: &v1.TokenUsage{InputTokens: 12, OutputTokens: 5}}}}
	if err := svc.store.AppendRunEvents(ctx, []*v1.RunEvent{ev}); err != nil {
		t.Fatal(err)
	}
	completeTurn(t, svc, w, d)
	tick()
	b = cronDo(t, svc, "run_cron", commandInput{ID: r.ID})
	if len(b.Runs) != 2 || !b.Runs[0].Manual || b.Runs[1].Summary != "report ready" || b.Runs[1].Input != 12 || b.Runs[1].Output != 5 || !b.Runs[1].Done {
		t.Fatal(b.Runs[1])
	}
	other := dispatched(t, w, b.Runs[0].ID)
	if other.SessionId == d.SessionId || len(other.HistoryMessages) != 0 {
		t.Fatal("reused context")
	}
	b = cronDo(t, svc, "cancel_cron", commandInput{ID: r.ID})
	if len(b.Rules) != 0 || len(b.Runs) != 2 || b.Runs[0].Done {
		t.Fatal(b)
	}
	cronDo(t, svc, "stop_cron_run", commandInput{ID: other.RunId})
	select {
	case frame := <-w.SendCh:
		if frame.GetCancelRunId() != other.RunId {
			t.Fatal(frame)
		}
	case <-time.After(time.Second):
		t.Fatal("no cancellation")
	}
}
func TestCronToolsAndSessionQueue(t *testing.T) {
	svc, w := newQueueService(t)
	ctx := t.Context()
	res, e := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Role: "user"}, PolicyOverride: &v1.ExecutionPolicy{ToolFeatures: &v1.ToolFeaturePolicy{ScheduleToolsEnabled: true}}, Target: &v1.ComputeTarget{Kind: &v1.ComputeTarget_WorkerId{WorkerId: w.WorkerID}}}))
	if e != nil {
		t.Fatal(e)
	}
	first := dispatched(t, w, res.Msg.RunId)
	c := boardCommand{Operation: "schedule_cron", Project: "spoof", Run: first.RunId, Ticket: first.ArtifactUploadToken, Input: commandInput{Mode: "session", Cron: "* * * * *", Prompt: "next", Session: "other", Worker: "spoof"}}
	v, e := svc.command(ctx, c)
	if e != nil {
		t.Fatal(e)
	}
	r := v.(*cronRule)
	if r.Session != first.SessionId || r.Worker != w.WorkerID || !r.Recurring {
		t.Fatal(r)
	}
	c.Operation = "list_crons"
	if v, e = svc.command(ctx, c); e != nil || len(v.([]*cronRule)) != 1 {
		t.Fatal(v, e)
	}
	c.Operation = "create_task"
	c.Input.Subject = "unrelated"
	if _, e = svc.command(ctx, c); e == nil {
		t.Fatal("schedule granted task access")
	}
	now := time.Now().Add(2 * time.Minute)
	for range 2 {
		if err := svc.advanceSchedules(ctx, now); err != nil {
			t.Fatal(err)
		}
	}
	b := cronDo(t, svc, "list_crons", commandInput{})
	if len(b.Runs) != 1 || b.Runs[0].Status != "QUEUED" {
		t.Fatal(b)
	}
	c.Operation = "cancel_cron"
	c.Input.ID = r.ID
	if _, e = svc.command(ctx, c); e != nil {
		t.Fatal(e)
	}
	completeTurn(t, svc, w, first)
	d := dispatched(t, w, b.Runs[0].ID)
	if d.SessionId != first.SessionId || len(d.HistoryMessages) != 2 || !d.Policy.HeadlessBackground || d.UserInput.Blocks[0].GetText() != "next" {
		t.Fatal(d)
	}
}
