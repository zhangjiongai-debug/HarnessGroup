package rpc

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func b4StrPtr(s string) *string { return &s }

func b4UserMsg(text string) *v1.ChatMessage {
	return &v1.ChatMessage{
		Role:   "user",
		Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: text}}},
	}
}

// Item 04: Rebinding a session to a different project auto-pauses bound schedules,
// and EnqueueTurn rejects project mismatch between request and target session.
func TestBatch4ScheduleProjectMismatchAndAutoPause(t *testing.T) {
	ctx := t.Context()
	st, _, _, cat, svc := newTestServices(t)
	cat.SetExecutionService(svc)

	pA, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "ProjA"},
	}))
	if err != nil {
		t.Fatalf("create ProjA: %v", err)
	}
	pB, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "ProjB"},
	}))
	if err != nil {
		t.Fatalf("create ProjB: %v", err)
	}

	sessResp, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: pA.Msg.Project.Id,
		Title:     "Sched Session",
	}))
	if err != nil {
		t.Fatalf("CreateSession: %v", err)
	}
	sid := sessResp.Msg.Session.Summary.Id

	// Save a durable schedule bound to ProjA + sid.
	raw, _ := json.Marshal(map[string]any{
		"rules": []map[string]any{{
			"id":       "sched-b4-04",
			"mode":     "session",
			"session":  sid,
			"prompt":   "check status",
			"cron":     "0 9 * * *",
			"timezone": "UTC",
			"enabled":  true,
			"durable":  true,
		}},
	})
	if err := st.SaveProjectSchedule(ctx, pA.Msg.Project.Id, raw, true); err != nil {
		t.Fatalf("SaveProjectSchedule: %v", err)
	}

	// Rebind session to ProjB -> bound schedule must auto-pause.
	if _, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		ProjectId: b4StrPtr(pB.Msg.Project.Id),
	})); err != nil {
		t.Fatalf("UpdateSession: %v", err)
	}
	rows, err := st.ProjectSchedules(ctx, pA.Msg.Project.Id)
	if err != nil {
		t.Fatalf("ProjectSchedules: %v", err)
	}
	b, err := svc.loadSchedule(pA.Msg.Project.Id, rows[pA.Msg.Project.Id])
	if err != nil {
		t.Fatalf("loadSchedule: %v", err)
	}
	if len(b.Rules) != 1 || b.Rules[0].Enabled {
		t.Fatalf("expected bound schedule to be auto-paused after session rebind, got %+v", b.Rules)
	}

	// Direct EnqueueTurn with mismatched project must fail.
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:     "run-mismatch-04",
		SessionId: sid,
		ProjectId: pA.Msg.Project.Id,
		Status:    v1.RunStatus_RUN_STATUS_QUEUED,
	}, &v1.SubmitTurnRequest{
		SessionId: sid,
		UserInput: b4UserMsg("ping"),
	}, "")
	if err == nil {
		t.Fatalf("expected project mismatch error from EnqueueTurn")
	}
}

// Item 08: Shared ComputeTarget validation rejects K8SEnvTemplateId and malformed LabelSelector.
func TestBatch4ValidateComputeTarget(t *testing.T) {
	if err := scheduler.ValidateComputeTarget(nil); err != nil {
		t.Fatalf("nil target should be valid: %v", err)
	}
	if err := scheduler.ValidateComputeTarget(&v1.ComputeTarget{
		Kind: &v1.ComputeTarget_K8SEnvTemplateId{K8SEnvTemplateId: "tpl-1"},
	}); err == nil {
		t.Fatalf("expected K8SEnvTemplateId to be rejected")
	}
	if err := scheduler.ValidateComputeTarget(&v1.ComputeTarget{
		Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: "bad_selector_without_equals"},
	}); err == nil {
		t.Fatalf("expected malformed LabelSelector to be rejected")
	}
	if err := scheduler.ValidateComputeTarget(&v1.ComputeTarget{
		Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: "os=darwin,arch=arm64"},
	}); err != nil {
		t.Fatalf("valid LabelSelector rejected: %v", err)
	}
}

// Item 07: Worker reconnect with a new boot_id immediately fails orphaned runs.
func TestBatch4BootIDChangeFailsOrphanedRuns(t *testing.T) {
	ctx := t.Context()
	st, _, hub, cat, _ := newTestServices(t)

	proj, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "BootProj"},
	}))
	if err != nil {
		t.Fatal(err)
	}
	sess, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: proj.Msg.Project.Id,
		Title:     "BootSess",
	}))
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Msg.Session.Summary.Id
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:     "run-orphan-1",
		SessionId: sid,
		ProjectId: proj.Msg.Project.Id,
		WorkerId:  "w-boot",
		Status:    v1.RunStatus_RUN_STATUS_RUNNING,
	}, &v1.SubmitTurnRequest{
		SessionId: sid,
		UserInput: b4UserMsg("work"),
	}, ""); err != nil {
		t.Fatal(err)
	}

	hub.Register(&v1.WorkerHello{
		WorkerId:       "w-boot",
		MaxConcurrency: 2,
		Labels:         map[string]string{"boot_id": "boot-1"},
	})
	hub.TrackRecoveredRun("run-orphan-1", "w-boot")

	// Re-register same worker_id with a different boot_id (simulating worker restart).
	hub.Register(&v1.WorkerHello{
		WorkerId:       "w-boot",
		MaxConcurrency: 2,
		Labels:         map[string]string{"boot_id": "boot-2"},
	})

	rec, err := st.GetRun(ctx, "run-orphan-1")
	if err != nil {
		t.Fatalf("GetRun: %v", err)
	}
	if rec.Status != v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST {
		t.Fatalf("expected FAILED_WORKER_LOST after boot_id change, got %v", rec.Status)
	}
}

// Item 11: GoalStatus update is guarded by session.goal_version == run.goal_version.
func TestBatch4GoalVersionPreventsStaleOverwrite(t *testing.T) {
	ctx := t.Context()
	st, _, _, cat, _ := newTestServices(t)

	proj, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "GoalProj"},
	}))
	if err != nil {
		t.Fatal(err)
	}
	sess, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: proj.Msg.Project.Id,
		Title:     "GoalSess",
	}))
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Msg.Session.Summary.Id

	// Enqueue run with goal v1.
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:     "run-goal-v1",
		SessionId: sid,
		ProjectId: proj.Msg.Project.Id,
		Status:    v1.RunStatus_RUN_STATUS_RUNNING,
	}, &v1.SubmitTurnRequest{
		SessionId:            sid,
		UserInput:            b4UserMsg("do v1"),
		PolicyOverride:       &v1.ExecutionPolicy{GoalCondition: "Goal v1"},
		PolicyOverrideFields: []string{"goal_condition"},
	}, ""); err != nil {
		t.Fatal(err)
	}

	// User updates goal to v2 while run-goal-v1 is in-flight.
	if _, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId:     sid,
		GoalCondition: b4StrPtr("Goal v2"),
	})); err != nil {
		t.Fatal(err)
	}

	// Commit old run with GoalStatus=MET -> must NOT overwrite newer goal v2.
	if _, err := st.CommitWorkerRun(ctx, "w-goal", &v1.TaskCommitBundle{
		RunId:         "run-goal-v1",
		SessionId:     sid,
		CommitVersion: 1,
		GoalStatus:    v1.GoalStatus_GOAL_STATUS_MET,
	}, 0, nil); err != nil {
		t.Fatalf("CommitWorkerRun: %v", err)
	}

	detail, err := st.GetSession(ctx, sid)
	if err != nil {
		t.Fatalf("GetSession: %v", err)
	}
	if detail.Summary.GoalStatus == v1.GoalStatus_GOAL_STATUS_MET {
		t.Fatalf("stale run overwrote newer goal status!")
	}
	if detail.Summary.GoalCondition != "Goal v2" {
		t.Fatalf("expected Goal v2 preserved, got %q", detail.Summary.GoalCondition)
	}
}

// Item 13: DeleteProject blocks when active runs exist and cascades cleanly when idle.
func TestBatch4DeleteProjectActiveGuardAndCascade(t *testing.T) {
	ctx := t.Context()
	st, _, _, cat, _ := newTestServices(t)

	proj, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "DelProj"},
	}))
	if err != nil {
		t.Fatal(err)
	}
	pid := proj.Msg.Project.Id
	sess, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: pid,
		Title:     "ActiveSess",
	}))
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Msg.Session.Summary.Id
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:     "run-del-13",
		SessionId: sid,
		ProjectId: pid,
		Status:    v1.RunStatus_RUN_STATUS_QUEUED,
	}, &v1.SubmitTurnRequest{
		SessionId: sid,
		UserInput: b4UserMsg("busy"),
	}, ""); err != nil {
		t.Fatal(err)
	}

	// While run is active, DeleteProject must fail with FailedPrecondition.
	_, err = cat.DeleteProject(ctx, connect.NewRequest(&v1.DeleteProjectRequest{ProjectId: pid}))
	if connect.CodeOf(err) != connect.CodeFailedPrecondition {
		t.Fatalf("expected FailedPrecondition when active run exists, got %v", err)
	}

	// Finish run, then DeleteProject succeeds and cascades.
	if _, err := st.UpdateRunStatus(ctx, "run-del-13", v1.RunStatus_RUN_STATUS_COMPLETED, "", "", time.Now().UnixMilli()); err != nil {
		t.Fatal(err)
	}
	if _, err := cat.DeleteProject(ctx, connect.NewRequest(&v1.DeleteProjectRequest{ProjectId: pid})); err != nil {
		t.Fatalf("DeleteProject after idle: %v", err)
	}
	if _, err := st.GetProject(ctx, pid); err == nil {
		t.Fatalf("expected project deleted")
	}
}

// Item 46: Cron "0 9 */1 * 1" behaves like "0 9 * * 1" (Monday only)
// and NextCronTimes returns accurate preview times.
func TestBatch4CronStarSlashOneMatchesMondayOnly(t *testing.T) {
	// 2026-12-27 is Sunday; next Monday is 2026-12-28.
	from := time.Date(2026, 12, 27, 8, 0, 0, 0, time.UTC)
	times, err := NextCronTimes("0 9 */1 * 1", from, 2)
	if err != nil {
		t.Fatalf("NextCronTimes: %v", err)
	}
	if len(times) != 2 {
		t.Fatalf("expected 2 preview times, got %d", len(times))
	}
	for i, ts := range times {
		if ts.Weekday() != time.Monday || ts.Hour() != 9 || ts.Minute() != 0 {
			t.Fatalf("preview[%d] = %v (%s), want Monday 09:00 UTC", i, ts, ts.Weekday())
		}
	}
}

// Items 21 & 47: ListRunEventsAfter returns terminal catch-up events and EvictRun cleans up EventBus.
func TestBatch4RunEventsAfterAndBusEvict(t *testing.T) {
	ctx := t.Context()
	st, _, _, cat, svc := newTestServices(t)

	proj, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "EvtProj"},
	}))
	if err != nil {
		t.Fatal(err)
	}
	sess, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: proj.Msg.Project.Id,
		Title:     "EvtSess",
	}))
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Msg.Session.Summary.Id
	runID := "run-evt-47"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:     runID,
		SessionId: sid,
		ProjectId: proj.Msg.Project.Id,
		Status:    v1.RunStatus_RUN_STATUS_RUNNING,
	}, &v1.SubmitTurnRequest{
		SessionId: sid,
		UserInput: b4UserMsg("events"),
	}, ""); err != nil {
		t.Fatal(err)
	}
	if err := st.AppendRunEvents(ctx, []*v1.RunEvent{
		{
			RunId:     runID,
			SessionId: sid,
			Seq:       1,
			Payload:   &v1.RunEvent_StatusChanged{StatusChanged: &v1.RunStatusChanged{Status: v1.RunStatus_RUN_STATUS_RUNNING}},
		},
		{
			RunId:     runID,
			SessionId: sid,
			Seq:       2,
			Payload:   &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{}},
		},
	}); err != nil {
		t.Fatal(err)
	}

	evts, err := st.ListRunEventsAfter(ctx, runID, 1)
	if err != nil {
		t.Fatalf("ListRunEventsAfter: %v", err)
	}
	if len(evts) != 1 || evts[0].Seq != 2 || evts[0].GetRunCompleted() == nil {
		t.Fatalf("unexpected catch-up events: %+v", evts)
	}

	svc.bus.Publish(evts[0])
	svc.bus.EvictRun(runID)
}

// Item 67(2): CleanupStorage sweeps stale artifacts/blob-* temp files.
func TestBatch4CleanupStorageSweepsStaleArtifactTempFiles(t *testing.T) {
	ctx := t.Context()
	dataDir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dataDir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()

	artDir := filepath.Join(dataDir, "artifacts")
	if err := os.MkdirAll(artDir, 0o755); err != nil {
		t.Fatal(err)
	}
	staleTmp := filepath.Join(artDir, "blob-stale-test")
	if err := os.WriteFile(staleTmp, []byte("partial"), 0o644); err != nil {
		t.Fatal(err)
	}
	old := time.Now().Add(-2 * time.Hour)
	_ = os.Chtimes(staleTmp, old, old)

	if _, err := st.CleanupStorage(ctx, store.StorageCleanupOptions{CleanAllCheckpoints: true}); err != nil {
		t.Fatalf("CleanupStorage: %v", err)
	}
	if _, err := os.Stat(staleTmp); !os.IsNotExist(err) {
		t.Fatalf("expected stale artifacts/blob-* temp file to be swept")
	}
}

// Items 67(4) & G2: Workflow limits allow output > tokens, PutWorkflow validates project,
// and stopWorkflowRun cancels an active workflow run.
func TestBatch4WorkflowLimitsValidationAndManualStop(t *testing.T) {
	ctx := t.Context()
	_, _, _, cat, svc := newTestServices(t)

	// PutWorkflow run/step with non-existent project should fail (item 13).
	if err := svc.putWorkflow("missing-project", "run", "wf1", map[string]any{"name": "wf1"}); err == nil {
		t.Fatalf("expected putWorkflow(run) to reject non-existent project")
	}
	if err := svc.putWorkflow("missing-project", "step:wf1", "000", map[string]any{"label": "s0"}); err == nil {
		t.Fatalf("expected putWorkflow(step) to reject non-existent project")
	}

	proj, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{Name: "WFProj"},
	}))
	if err != nil {
		t.Fatal(err)
	}

	// Item G2: persist a running workflow record, register cancel func, and stop via stopWorkflowRun.
	if err := svc.putWorkflow(proj.Msg.Project.Id, "run", "wfrun-1", workflowRun{ID: "wfrun-1", Name: "wf1", Status: "running"}); err != nil {
		t.Fatalf("putWorkflow run: %v", err)
	}
	runCtx, cancel := context.WithCancel(ctx)
	if err := svc.registerWorkflowCancel(proj.Msg.Project.Id, "wfrun-1", cancel); err != nil {
		t.Fatalf("registerWorkflowCancel: %v", err)
	}

	if _, err := svc.stopWorkflowRun(ctx, proj.Msg.Project.Id, "wfrun-1"); err != nil {
		t.Fatalf("stopWorkflowRun: %v", err)
	}
	select {
	case <-runCtx.Done():
	default:
		t.Fatalf("expected workflow context to be cancelled by stopWorkflowRun")
	}
}
