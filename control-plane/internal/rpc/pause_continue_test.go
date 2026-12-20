package rpc

import (
	"errors"
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestPauseAndContinueRunLifecycle(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()

	// 1. Empty brand-new session cannot ContinueRun without UserInput.
	created, err := svc.store.CreateSession(ctx, "default", "empty")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId:   created.Summary.Id,
		ContinueRun: true,
	})); connect.CodeOf(err) != connect.CodeFailedPrecondition {
		t.Fatalf("expected FailedPrecondition for empty continue_run, got %v", err)
	}

	// 2. Submit initial turn and pause it on the worker.
	firstResp := submitText(t, svc, "", "implement feature")
	firstDispatch := dispatched(t, worker, firstResp.RunId)

	// While session is busy, ContinueRun must return Aborted (conflict) instead of queueing silently.
	if _, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId:   firstResp.SessionId,
		ContinueRun: true,
	})); connect.CodeOf(err) != connect.CodeAborted {
		t.Fatalf("expected Aborted for busy continue_run, got %v", err)
	}

	pauseEvent := &v1.RunEvent{
		RunId:     firstResp.RunId,
		SessionId: firstResp.SessionId,
		Seq:       1,
		Payload: &v1.RunEvent_RunPaused{
			RunPaused: &v1.RunPaused{
				Reason:               v1.PauseReason_PAUSE_REASON_TURN_LIMIT,
				Detail:               "已达到单次运行轮数上限（10 轮），交接摘要已生成，可点击继续执行",
				GoalUnverifiedReason: "目标未验证：独立目标评估请求失败 (HTTP 401)",
			},
		},
	}
	if !bus.IsTerminalEvent(pauseEvent) {
		t.Fatal("expected RunPaused to be recognized as a terminal event by EventBus")
	}

	committedMsgs := []*v1.ChatMessage{
		firstDispatch.UserInput,
		{
			Id:   "handoff-1",
			Role: "assistant",
			Blocks: []*v1.ContentBlock{
				{Kind: &v1.ContentBlock_Text{Text: "已完成阶段一，等待继续"}},
			},
		},
	}
	nextPromoted, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{
		RunId:                firstResp.RunId,
		SessionId:            firstResp.SessionId,
		FinalMessages:        committedMsgs,
		PauseReason:          v1.PauseReason_PAUSE_REASON_TURN_LIMIT,
		PauseDetail:          "已达到单次运行轮数上限（10 轮），交接摘要已生成，可点击继续执行",
		GoalUnverifiedReason: "目标未验证：独立目标评估请求失败 (HTTP 401)",
	}, warmAffinityTTLms)
	if err != nil {
		t.Fatalf("commit paused run: %v", err)
	}
	if nextPromoted != nil {
		t.Fatalf("expected no queued turn promoted, got %v", nextPromoted)
	}
	svc.hub.CompleteRun(worker.WorkerID, firstResp.RunId, nextPromoted)

	// Verify RunRecord and SessionSummary reflect RUN_STATUS_PAUSED and pause metadata.
	runRec, err := svc.GetRun(ctx, connect.NewRequest(&v1.GetRunRequest{RunId: firstResp.RunId}))
	if err != nil {
		t.Fatalf("GetRun: %v", err)
	}
	if runRec.Msg.Run.Status != v1.RunStatus_RUN_STATUS_PAUSED ||
		runRec.Msg.Run.PauseReason != v1.PauseReason_PAUSE_REASON_TURN_LIMIT ||
		runRec.Msg.Run.PauseDetail == "" ||
		runRec.Msg.Run.GoalUnverifiedReason == "" {
		t.Fatalf("unexpected paused RunRecord: %+v", runRec.Msg)
	}

	// Reopening a paused run must be rejected as stale.
	if _, err := svc.store.UpdateRunStatus(ctx, firstResp.RunId, v1.RunStatus_RUN_STATUS_RUNNING, worker.WorkerID, "", 0); !errors.Is(err, store.ErrStaleRun) {
		t.Fatalf("expected ErrStaleRun when reopening paused run, got %v", err)
	}

	sessDetail, err := svc.store.GetSession(ctx, firstResp.SessionId)
	if err != nil {
		t.Fatalf("GetSession: %v", err)
	}
	if sessDetail.Summary.ActiveRunId != "" ||
		sessDetail.Summary.LastRunStatus != v1.RunStatus_RUN_STATUS_PAUSED ||
		sessDetail.Summary.LastPauseReason != v1.PauseReason_PAUSE_REASON_TURN_LIMIT ||
		sessDetail.Summary.LastGoalUnverifiedReason == "" {
		t.Fatalf("unexpected paused SessionSummary: %+v", sessDetail.Summary)
	}

	// 3. Resume via ContinueRun without UserInput -> dispatches ContinueRun=true, UserInput=nil, and clears old pause metadata.
	contResp, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId:   firstResp.SessionId,
		ContinueRun: true,
	}))
	if err != nil {
		t.Fatalf("SubmitTurn(ContinueRun): %v", err)
	}
	contDispatch := dispatched(t, worker, contResp.Msg.RunId)
	if !contDispatch.ContinueRun {
		t.Fatal("expected dispatched bundle to have ContinueRun=true")
	}
	if contDispatch.UserInput != nil {
		t.Fatalf("expected UserInput=nil on continue_run dispatch, got %+v", contDispatch.UserInput)
	}
	if len(contDispatch.HistoryMessages) != 2 {
		t.Fatalf("expected 2 history messages without extra user turn, got %d", len(contDispatch.HistoryMessages))
	}

	activeDetail, err := svc.store.GetSession(ctx, firstResp.SessionId)
	if err != nil {
		t.Fatal(err)
	}
	if activeDetail.Summary.LastPauseReason != v1.PauseReason_PAUSE_REASON_UNSPECIFIED ||
		activeDetail.Summary.LastPauseDetail != "" ||
		activeDetail.Summary.LastGoalUnverifiedReason != "" {
		t.Fatalf("expected pause metadata to clear on continue activation, got %+v", activeDetail.Summary)
	}

	// 4. Complete the resumed run normally -> status becomes RUN_STATUS_COMPLETED.
	finalMsgs := append(contDispatch.HistoryMessages, &v1.ChatMessage{
		Id:   "final-2",
		Role: "assistant",
		Blocks: []*v1.ContentBlock{
			{Kind: &v1.ContentBlock_Text{Text: "全部完成"}},
		},
	})
	if _, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{
		RunId:         contDispatch.RunId,
		SessionId:     contDispatch.SessionId,
		FinalMessages: finalMsgs,
	}, warmAffinityTTLms); err != nil {
		t.Fatalf("commit completed run: %v", err)
	}
	svc.hub.CompleteRun(worker.WorkerID, contDispatch.RunId, nil)

	doneDetail, err := svc.store.GetSession(ctx, firstResp.SessionId)
	if err != nil {
		t.Fatal(err)
	}
	if doneDetail.Summary.LastRunStatus != v1.RunStatus_RUN_STATUS_COMPLETED || len(doneDetail.Messages) != 3 {
		t.Fatalf("expected completed session with 3 messages, got status=%v len=%d", doneDetail.Summary.LastRunStatus, len(doneDetail.Messages))
	}
}

func TestExplicitInvalidEvaluatorProfileDoesNotSilentlyFallbackToMain(t *testing.T) {
	svc, _ := newQueueService(t)
	ctx := t.Context()

	encMain, err := svc.vault.Encrypt("sk-main-secret")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := svc.store.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:        "main-prof",
		Name:      "Main Model",
		Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
		BaseUrl:   "https://api.example.com/v1",
		Model:     "gpt-main",
		IsDefault: true,
	}, &encMain); err != nil {
		t.Fatal(err)
	}

	evalID := "broken-or-deleted-eval"
	routing, err := svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId:      "main-prof",
		EvaluatorModelProfileId: evalID,
	}, nil)
	if err != nil {
		t.Fatalf("resolveModelRouting: %v", err)
	}
	if routing.Evaluator == nil {
		t.Fatal("expected non-nil unconfigured Evaluator endpoint so worker reports 目标未验证 instead of silently falling back to Main")
	}
	if routing.Evaluator.ApiKey != "" || routing.Evaluator.BaseUrl != "" {
		t.Fatalf("expected broken evaluator endpoint to have empty credentials/url, got %+v", routing.Evaluator)
	}
}
