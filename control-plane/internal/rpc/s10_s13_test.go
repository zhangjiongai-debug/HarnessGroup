package rpc

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func strPtr(s string) *string { return &s }
func boolPtr(b bool) *bool    { return &b }

func TestS10ChatOnlyIsolationAndIdleProjectBinding(t *testing.T) {
	st, _, hub, cat, exec := newTestServices(t)
	ctx := context.Background()

	// Seed a model, project with repo + custom prompt + hooks, memory, skill, and MCP server.
	key := "sk-test"
	_, err := cat.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{
			Id:        "m1",
			Name:      "Main",
			Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
			BaseUrl:   "http://127.0.0.1:1/v1",
			Model:     "gpt-4o",
			IsDefault: true,
		},
		ApiKey: &key,
	}))
	if err != nil {
		t.Fatalf("upsert model: %v", err)
	}
	_, err = cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:             "proj-a",
			Name:           "Project A",
			DefaultRepoUrl: "https://example.com/repo-a.git",
			DefaultBranch:  "main",
			DefaultPolicy: &v1.ExecutionPolicy{
				CustomSystemPrompt: "PROJECT_A_RULE_MARKER",
				Hooks:              []*v1.ShellHookSpec{{Stage: v1.HookStage_HOOK_STAGE_PRE_TOOL_USE, Command: "echo hi"}},
			},
			UseDefaultMcpIds: true,
			DefaultMcpIds:    []string{"mcp-a"},
		},
	}))
	if err != nil {
		t.Fatalf("upsert proj-a: %v", err)
	}
	_, err = cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:             "proj-b",
			Name:           "Project B",
			DefaultRepoUrl: "https://example.com/repo-b.git",
			DefaultBranch:  "main",
		},
	}))
	if err != nil {
		t.Fatalf("upsert proj-b: %v", err)
	}
	_, _ = cat.UpsertMemory(ctx, connect.NewRequest(&v1.UpsertMemoryRequest{
		ProjectId: "proj-a",
		Memory:    &v1.MemoryItem{Slug: "mem-a", Name: "Mem A", Description: "DESC_A", Body: "BODY_A"},
	}))
	_, _ = cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "proj-a",
		Skill:     &v1.SkillBundle{Id: "sk-a", Scope: "project", Name: "skill-a", Description: "SK_A", SkillMd: "md"},
	}))
	_, _ = cat.UpsertMcpServer(ctx, connect.NewRequest(&v1.UpsertMcpServerRequest{
		McpServer: &v1.McpServerSpec{
			Id:               "mcp-a",
			Name:             "srv-a",
			EnabledByDefault: true,
			Transport:        &v1.McpServerSpec_Http{Http: &v1.HttpMcp{Url: "http://127.0.0.1:9999/mcp"}},
		},
	}))

	// Register a worker so we can inspect the dispatched TaskDispatchBundle directly.
	conn := hub.Register(&v1.WorkerHello{WorkerId: "w-s10", MaxConcurrency: 4})
	defer hub.Unregister(conn, time.Second)

	// 1. Create explicit chat-only session.
	cs, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{
		ProjectId: "proj-a",
		Title:     "纯聊天测试",
		ChatOnly:  true,
	}))
	if err != nil {
		t.Fatalf("create chat-only session: %v", err)
	}
	sid := cs.Msg.Session.Summary.Id
	if !cs.Msg.Session.Summary.ChatOnly {
		t.Fatalf("expected chat_only=true")
	}

	// Plan mode & goal must be rejected in chat-only mode.
	if _, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		PlanMode:  boolPtr(true),
	})); connect.CodeOf(err) != connect.CodeInvalidArgument {
		t.Fatalf("expected InvalidArgument for plan_mode in chat-only, got %v", err)
	}

	// 2. Submit a turn in chat-only mode -> bundle must contain NO workspace, NO memories, NO skills, NO MCP, NO rules/hooks.
	sub1, err := exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "proj-a",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hello chat"}}}},
	}))
	if err != nil {
		t.Fatalf("submit chat-only turn: %v", err)
	}
	frame1 := <-conn.SendCh
	b1 := frame1.GetDispatchRun()
	if b1 == nil || !b1.ChatOnly {
		t.Fatalf("expected chat_only dispatch bundle, got %+v", b1)
	}
	if b1.Workspace != nil || len(b1.Memories) != 0 || len(b1.Skills) != 0 || len(b1.McpServers) != 0 {
		t.Fatalf("chat-only leaked project resources: ws=%v mem=%d sk=%d mcp=%d", b1.Workspace, len(b1.Memories), len(b1.Skills), len(b1.McpServers))
	}
	if b1.Policy.CustomSystemPrompt != "" || len(b1.Policy.Hooks) != 0 || b1.Policy.PlanMode || b1.Policy.GoalCondition != "" {
		t.Fatalf("chat-only leaked policy rules: %+v", b1.Policy)
	}

	// 3. Binding project while session is BUSY must be rejected with CodeAborted.
	if _, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		ProjectId: strPtr("proj-a"),
		ChatOnly:  boolPtr(false),
	})); connect.CodeOf(err) != connect.CodeAborted {
		t.Fatalf("expected CodeAborted while busy, got %v", err)
	}

	// Complete run 1.
	_, err = st.CommitWorkerRun(ctx, "w-s10", &v1.TaskCommitBundle{
		RunId:         sub1.Msg.RunId,
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: []*v1.ChatMessage{
			{Id: "m-u1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hello chat"}}}},
			{Id: "m-a1", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hi there"}}}},
		},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit run 1: %v", err)
	}

	// 4. Now idle: bind to proj-a -> history preserved, chat_only becomes false!
	upd, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		ProjectId: strPtr("proj-a"),
	}))
	if err != nil {
		t.Fatalf("bind to proj-a: %v", err)
	}
	if upd.Msg.Summary.ChatOnly || upd.Msg.Summary.ProjectId != "proj-a" {
		t.Fatalf("expected bound to proj-a with chat_only=false, got %+v", upd.Msg.Summary)
	}
	detail, _ := cat.GetSession(ctx, connect.NewRequest(&v1.GetSessionRequest{SessionId: sid}))
	if len(detail.Msg.Session.Messages) != 2 {
		t.Fatalf("expected conversation history preserved after binding, got %d messages", len(detail.Msg.Session.Messages))
	}

	// Submit turn 2 -> now receives proj-a workspace, rules, memories, skills, and MCP!
	sub2, err := exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "proj-a",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "check repo"}}}},
	}))
	if err != nil {
		t.Fatalf("submit turn 2: %v", err)
	}
	frame2 := <-conn.SendCh
	b2 := frame2.GetDispatchRun()
	if b2.ChatOnly || b2.GetWorkspace().GetGit().GetRepoUrl() != "https://example.com/repo-a.git" {
		t.Fatalf("expected proj-a git workspace, got %+v", b2.Workspace)
	}
	if len(b2.Memories) != 1 || len(b2.Skills) != 1 || len(b2.McpServers) != 1 || b2.Policy.CustomSystemPrompt != "PROJECT_A_RULE_MARKER" {
		t.Fatalf("expected proj-a resources loaded: mem=%d sk=%d mcp=%d prompt=%q", len(b2.Memories), len(b2.Skills), len(b2.McpServers), b2.Policy.CustomSystemPrompt)
	}

	// Commit run 2 with git snapshot + add a session grant, then switch to proj-b and verify cleanup!
	_, err = st.CommitWorkerRun(ctx, "w-s10", &v1.TaskCommitBundle{
		RunId:         sub2.Msg.RunId,
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: append(detail.Msg.Session.Messages,
			&v1.ChatMessage{Id: "m-u2", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "check repo"}}}},
			&v1.ChatMessage{Id: "m-a2", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "checked"}}}},
		),
		GitOutcome: &v1.GitOutcome{HeadSha: "abc123", UncommittedDiffPatch: "HarnessGroup-Git-V1-dummy"},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit run 2: %v", err)
	}

	// Switch to proj-b while idle -> preserves 4 messages, clears git snapshot!
	if _, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		ProjectId: strPtr("proj-b"),
	})); err != nil {
		t.Fatalf("switch to proj-b: %v", err)
	}
	afterSwitch, _ := cat.GetSession(ctx, connect.NewRequest(&v1.GetSessionRequest{SessionId: sid}))
	if len(afterSwitch.Msg.Session.Messages) != 4 {
		t.Fatalf("expected 4 messages preserved after switch, got %d", len(afterSwitch.Msg.Session.Messages))
	}
	if afterSwitch.Msg.Session.LatestDiffPatch != "" {
		t.Fatalf("expected old project git snapshot cleared on project switch, got %q", afterSwitch.Msg.Session.LatestDiffPatch)
	}
}

func TestS11CrossClientPlanAndGoalLifecycle(t *testing.T) {
	st, _, hub, cat, exec := newTestServices(t)
	ctx := context.Background()

	key := "sk-test"
	_, _ = cat.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{Id: "m1", Name: "Main", Kind: v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE, BaseUrl: "http://127.0.0.1:1/v1", Model: "gpt-4o", IsDefault: true},
		ApiKey:  &key,
	}))
	conn := hub.Register(&v1.WorkerHello{WorkerId: "w-s11", MaxConcurrency: 4})
	defer hub.Unregister(conn, time.Second)

	cs, _ := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "plan-goal"}))
	sid := cs.Msg.Session.Summary.Id

	// Client A enables plan mode.
	upd, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		PlanMode:  boolPtr(true),
	}))
	if err != nil || !upd.Msg.Summary.PlanMode {
		t.Fatalf("enable plan mode: %v %+v", err, upd)
	}

	// Client B reads session -> sees plan_mode = true.
	sub1, err := exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "default",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "propose plan"}}}},
	}))
	if err != nil {
		t.Fatalf("submit plan turn: %v", err)
	}
	b1 := (<-conn.SendCh).GetDispatchRun()
	if !b1.Policy.PlanMode {
		t.Fatalf("expected worker bundle to inherit server-held plan_mode=true")
	}

	// Worker commits finished plan reply -> server marks plan_pending_approval = true!
	_, err = st.CommitWorkerRun(ctx, "w-s11", &v1.TaskCommitBundle{
		RunId:         sub1.Msg.RunId,
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: []*v1.ChatMessage{
			{Id: "u1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "propose plan"}}}},
			{Id: "a1", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "Step 1: edit\nStep 2: test"}}}},
		},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit plan turn: %v", err)
	}
	gotB, _ := cat.GetSession(ctx, connect.NewRequest(&v1.GetSessionRequest{SessionId: sid}))
	if !gotB.Msg.Session.Summary.PlanMode || !gotB.Msg.Session.Summary.PlanPendingApproval {
		t.Fatalf("Client B expected plan_mode=true & plan_pending_approval=true, got %+v", gotB.Msg.Session.Summary)
	}

	// Client B approves plan (exits plan mode) and sets a goal.
	_, err = cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId:     sid,
		PlanMode:      boolPtr(false),
		GoalCondition: strPtr("all unit tests pass"),
	}))
	if err != nil {
		t.Fatalf("approve plan + set goal: %v", err)
	}

	sub2, err := exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "default",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "execute plan"}}}},
	}))
	if err != nil {
		t.Fatalf("submit goal turn: %v", err)
	}
	b2 := (<-conn.SendCh).GetDispatchRun()
	if b2.Policy.PlanMode || b2.Policy.GoalCondition != "all unit tests pass" {
		t.Fatalf("expected plan_mode=false & inherited goal_condition, got %+v", b2.Policy)
	}

	// Worker marks goal MET with structured review entry.
	_, err = st.CommitWorkerRun(ctx, "w-s11", &v1.TaskCommitBundle{
		RunId:         sub2.Msg.RunId,
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: append(gotB.Msg.Session.Messages,
			&v1.ChatMessage{Id: "u2", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "execute plan"}}}},
			&v1.ChatMessage{Id: "a2", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "all passed"}}}},
		),
		GoalStatus:  v1.GoalStatus_GOAL_STATUS_MET,
		GoalReviews: []string{"目标已达成：all tests pass"},
		GoalReviewEntries: []*v1.GoalReviewEntry{{
			RunId:      sub2.Msg.RunId,
			Outcome:    v1.GoalStatus_GOAL_STATUS_MET,
			Reason:     "all tests pass",
			BlockCount: 0,
		}},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit goal met: %v", err)
	}

	// Another client reads session: sees GOAL_STATUS_MET and review entries.
	gotC, _ := cat.GetSession(ctx, connect.NewRequest(&v1.GetSessionRequest{SessionId: sid}))
	if gotC.Msg.Session.Summary.GoalStatus != v1.GoalStatus_GOAL_STATUS_MET || len(gotC.Msg.Session.GoalReviewEntries) != 1 {
		t.Fatalf("expected GOAL_STATUS_MET + 1 review entry, got %+v / %d", gotC.Msg.Session.Summary, len(gotC.Msg.Session.GoalReviewEntries))
	}

	// Another client submits a follow-up message (even if a legacy client resends the same goalCondition):
	// an already-MET goal MUST NOT re-trigger!
	_, err = exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId:      "default",
		SessionId:      sid,
		UserInput:      &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "thanks"}}}},
		PolicyOverride: &v1.ExecutionPolicy{GoalCondition: "all unit tests pass"},
	}))
	if err != nil {
		t.Fatalf("submit post-met turn: %v", err)
	}
	b3 := (<-conn.SendCh).GetDispatchRun()
	if b3.Policy.GoalCondition != "" {
		t.Fatalf("MET goal must NOT re-trigger on subsequent turns, got %q", b3.Policy.GoalCondition)
	}
}

func TestS12DuplicateSessionAndAutoTitleWithManualLock(t *testing.T) {
	st, _, hub, cat, exec := newTestServices(t)
	ctx := context.Background()

	// Start a mock OpenAI Chat server that returns a concise Chinese title on call 1 and HTTP 500 on call 2.
	var callNum atomic.Int32
	mockLLM := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		n := callNum.Add(1)
		if n == 1 {
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]any{
				"choices": []any{map[string]any{
					"message": map[string]any{"content": "「修复登录鉴权异常」"},
				}},
				"usage": map[string]any{
					"prompt_tokens":     120,
					"completion_tokens": 14,
				},
			})
			return
		}
		http.Error(w, "upstream failure", http.StatusInternalServerError)
	}))
	defer mockLLM.Close()

	key := "sk-aux"
	_, err := cat.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{
			Id:        "aux-model",
			Name:      "Aux",
			Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
			BaseUrl:   mockLLM.URL + "/v1",
			Model:     "gpt-4o-mini",
			Stream:    false,
			IsDefault: true,
		},
		ApiKey: &key,
	}))
	if err != nil {
		t.Fatalf("upsert aux model: %v", err)
	}

	conn := hub.Register(&v1.WorkerHello{WorkerId: "w-s12", MaxConcurrency: 4})
	defer hub.Unregister(conn, time.Second)

	cs, _ := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "新会话"}))
	sid := cs.Msg.Session.Summary.Id

	// Run 1 produces messages, an artifact, a checkpoint, and a session grant.
	sub1, err := exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "default",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "请帮我排查登录鉴权 401 报错"}}}},
	}))
	if err != nil {
		t.Fatalf("submit turn 1: %v", err)
	}
	<-conn.SendCh

	// Save a committed artifact + raise & approve a session grant during run 1.
	artPath := filepath.Join(t.TempDir(), "report.txt")
	_ = os.WriteFile(artPath, []byte("ok"), 0o600)
	artMeta := &v1.ArtifactMeta{
		Id:              "art-s12-1",
		RunId:           sub1.Msg.RunId,
		Filename:        "report.txt",
		MimeType:        "text/plain",
		SizeBytes:       2,
		Sha256:          "2689367b205c16ce32ed4200942b8b8b1e262dfc70d9bc9fbc77c49699a4f1df",
		DownloadUrl:     "/api/v1/artifacts/art-s12-1",
		ExpiresAtUnixMs: time.Now().Add(24 * time.Hour).UnixMilli(),
	}
	if err := st.SaveArtifact(ctx, artMeta, artPath); err != nil {
		t.Fatalf("save artifact: %v", err)
	}
	if _, err := st.AppendWorkerEvents(ctx, "w-s12", []*v1.RunEvent{{
		RunId:     sub1.Msg.RunId,
		SessionId: sid,
		Seq:       1,
		Payload: &v1.RunEvent_InterruptRaised{InterruptRaised: &v1.InterruptRequest{
			InterruptId: "int-1",
			RunId:       sub1.Msg.RunId,
			SessionId:   sid,
			ToolName:    "write_file",
			Reason:      "confirm write",
		}},
	}}); err != nil {
		t.Fatalf("raise interrupt: %v", err)
	}
	if err := st.QueueResolution(ctx, &v1.InterruptResolution{
		InterruptId: "int-1",
		RunId:       sub1.Msg.RunId,
		Decision:    v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_FOR_SESSION,
	}); err != nil {
		t.Fatalf("queue grant resolution: %v", err)
	}

	_, err = st.CommitWorkerRun(ctx, "w-s12", &v1.TaskCommitBundle{
		RunId:         sub1.Msg.RunId,
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: []*v1.ChatMessage{
			{Id: "u1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "请帮我排查登录鉴权 401 报错"}}}},
			{Id: "a1", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "已修复 token 刷新逻辑并通过回归测试。"}}}},
		},
		ArchiveDelta: []*v1.ChatMessage{
			{Id: "arch-1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "archived text"}}}},
		},
		GitOutcome: &v1.GitOutcome{HeadSha: "deadbeef", UncommittedDiffPatch: "HarnessGroup-Git-V1-patch"},
		Artifacts:  []*v1.ArtifactMeta{artMeta},
		Checkpoints: []*v1.CheckpointRecord{{
			Id:        "cp-1",
			SessionId: sid,
			Title:     "before fix",
			Kind:      v1.CheckpointKind_CHECKPOINT_KIND_MANUAL,
		}},
		UsageRecords: []*v1.UsageRecord{{
			Id:       "u-main-1",
			Category: v1.UsageCategory_USAGE_CATEGORY_MAIN,
			Usage:    &v1.TokenUsage{InputTokens: 300, OutputTokens: 80},
		}},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit run 1: %v", err)
	}

	// 1. Model-summarized auto-title succeeds and records USAGE_CATEGORY_TITLE with run_id & session_id!
	genReq := connect.NewRequest(&v1.GenerateSessionTitleRequest{
		SessionId:               sid,
		RunId:                   sub1.Msg.RunId,
		AuxiliaryModelProfileId: "aux-model",
	})
	genResp, err := cat.GenerateSessionTitle(ctx, genReq)
	if err != nil {
		t.Fatalf("generate title: %v", err)
	}
	if !genResp.Msg.Updated || genResp.Msg.GeneratedTitle != "修复登录鉴权异常" || genResp.Msg.Summary.Title != "修复登录鉴权异常" {
		t.Fatalf("unexpected generated title: %+v", genResp.Msg)
	}
	if genResp.Msg.UsageRecord == nil || genResp.Msg.UsageRecord.Category != v1.UsageCategory_USAGE_CATEGORY_TITLE ||
		genResp.Msg.UsageRecord.RunId != sub1.Msg.RunId || genResp.Msg.UsageRecord.SessionId != sid {
		t.Fatalf("expected title usage record with run_id & session_id, got %+v", genResp.Msg.UsageRecord)
	}

	// 2. Model failure on a non-manual session preserves old title!
	genFail, err := cat.GenerateSessionTitle(ctx, connect.NewRequest(&v1.GenerateSessionTitleRequest{
		SessionId:               sid,
		RunId:                   sub1.Msg.RunId,
		AuxiliaryModelProfileId: "aux-model",
	}))
	if err != nil {
		t.Fatalf("generate title on model error should not fail RPC: %v", err)
	}
	if genFail.Msg.Updated || genFail.Msg.Summary.Title != "修复登录鉴权异常" {
		t.Fatalf("expected old title preserved on failure, got %+v", genFail.Msg)
	}

	// 3. Manual rename sets manual_title=true and blocks subsequent auto-title overwrites!
	renamed, err := cat.UpdateSession(ctx, connect.NewRequest(&v1.UpdateSessionRequest{
		SessionId: sid,
		Title:     "手工指定标题",
	}))
	if err != nil || !renamed.Msg.Summary.ManualTitle || renamed.Msg.Summary.Title != "手工指定标题" {
		t.Fatalf("manual rename failed: %v %+v", err, renamed)
	}
	callsBefore := callNum.Load()
	genLocked, err := cat.GenerateSessionTitle(ctx, connect.NewRequest(&v1.GenerateSessionTitleRequest{
		SessionId:               sid,
		AuxiliaryModelProfileId: "aux-model",
	}))
	if err != nil || genLocked.Msg.Updated || genLocked.Msg.Summary.Title != "手工指定标题" {
		t.Fatalf("manual title should not be overwritten: %v %+v", err, genLocked)
	}
	if callNum.Load() != callsBefore {
		t.Fatalf("expected no LLM call when manual_title is already set")
	}

	// 4. Start an active run on source session, then DuplicateSession:
	// must preserve messages, archive, git patch, artifact ref, checkpoints — while EXCLUDING active run & grants!
	_, err = exec.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		ProjectId: "default",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "in flight"}}}},
	}))
	if err != nil {
		t.Fatalf("start active run before duplicate: %v", err)
	}
	<-conn.SendCh

	dupResp, err := cat.DuplicateSession(ctx, connect.NewRequest(&v1.DuplicateSessionRequest{SessionId: sid}))
	if err != nil {
		t.Fatalf("duplicate session: %v", err)
	}
	dup := dupResp.Msg.Session
	if dup.Summary.Id == sid || dup.Summary.Title != "手工指定标题 副本" {
		t.Fatalf("unexpected duplicate summary: %+v", dup.Summary)
	}
	if dup.Summary.ActiveRunId != "" || len(dup.PendingInterrupts) != 0 || len(dup.SessionGrants) != 0 {
		t.Fatalf("duplicate must exclude active run, interrupts, and grants: active=%q int=%d grants=%d",
			dup.Summary.ActiveRunId, len(dup.PendingInterrupts), len(dup.SessionGrants))
	}
	if len(dup.Messages) != 3 || dup.LatestDiffPatch != "HarnessGroup-Git-V1-patch" {
		t.Fatalf("duplicate must preserve messages and git snapshot: msgs=%d patch=%q", len(dup.Messages), dup.LatestDiffPatch)
	}
	dupArts, err := st.ListArtifacts(ctx, dup.Summary.Id, "")
	if err != nil || len(dupArts) != 1 || dupArts[0].Id != "art-s12-1" {
		t.Fatalf("duplicate must preserve usable artifact refs, got %+v err=%v", dupArts, err)
	}
	dupCPs, err := st.ListCheckpoints(ctx, dup.Summary.Id)
	if err != nil || len(dupCPs) != 1 {
		t.Fatalf("duplicate must preserve checkpoints, got %d err=%v", len(dupCPs), err)
	}
	if hasGit, _ := st.HasGitCapture(ctx, dup.Summary.Id); !hasGit {
		t.Fatalf("duplicate must preserve git capture marker")
	}
}

func TestS13UsagePreservedAcrossCompactionAndDeduplicated(t *testing.T) {
	st, _, _, cat, _ := newTestServices(t)
	ctx := context.Background()

	cs, _ := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "usage"}))
	sid := cs.Msg.Session.Summary.Id

	// Run 1: main + evaluator usage + activity logs.
	_, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r1", SessionId: sid, ProjectId: "default", WorkerId: "w1"}, &v1.SubmitTurnRequest{
		ProjectId: "default", SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "task"}}}},
	}, "")
	if err != nil {
		t.Fatalf("enqueue r1: %v", err)
	}
	_, err = st.CommitWorkerRun(ctx, "w1", &v1.TaskCommitBundle{
		RunId:         "r1",
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: []*v1.ChatMessage{
			{Id: "u1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "task"}}}},
			{Id: "a1", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "done"}}}},
		},
		UsageRecords: []*v1.UsageRecord{
			{Id: "rec-main-1", Category: v1.UsageCategory_USAGE_CATEGORY_MAIN, Usage: &v1.TokenUsage{InputTokens: 1000, OutputTokens: 200}},
			{Id: "rec-eval-1", Category: v1.UsageCategory_USAGE_CATEGORY_EVALUATOR, Usage: &v1.TokenUsage{InputTokens: 500, OutputTokens: 50}},
			// Duplicate ID within same commit should be deduplicated.
			{Id: "rec-eval-1", Category: v1.UsageCategory_USAGE_CATEGORY_EVALUATOR, Usage: &v1.TokenUsage{InputTokens: 500, OutputTokens: 50}},
		},
		ActivityLogs: []*v1.ActivityEntry{
			{Id: "act-1", Category: v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, Source: "目标", Summary: "目标已达成"},
			{Id: "act-1", Category: v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, Source: "目标", Summary: "目标已达成"},
		},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit r1: %v", err)
	}

	// Run 2: manual compaction replaces messages, must keep pre-compaction usage + append compaction usage without duplication.
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r2", SessionId: sid, ProjectId: "default", WorkerId: "w1"}, &v1.SubmitTurnRequest{
		ProjectId: "default", SessionId: sid, CompactContext: true,
	}, "")
	if err != nil {
		t.Fatalf("enqueue r2: %v", err)
	}
	_, err = st.CommitWorkerRun(ctx, "w1", &v1.TaskCommitBundle{
		RunId:         "r2",
		SessionId:     sid,
		CommitVersion: 1,
		FinalMessages: []*v1.ChatMessage{
			{Id: "c1", Role: "user", Synthetic: true, CompactedRequest: "task", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "[Manual compact]\nSummary"}}}},
		},
		UsageRecords: []*v1.UsageRecord{
			{Id: "rec-comp-1", Category: v1.UsageCategory_USAGE_CATEGORY_COMPACTION, Usage: &v1.TokenUsage{InputTokens: 800, OutputTokens: 120}},
		},
		ActivityLogs: []*v1.ActivityEntry{
			{Id: "act-2", Category: v1.ActivityCategory_ACTIVITY_CATEGORY_COMPACTION, Source: "压缩", Summary: "上下文压缩完成"},
		},
	}, 60_000, nil)
	if err != nil {
		t.Fatalf("commit r2: %v", err)
	}

	detail, err := st.GetSession(ctx, sid)
	if err != nil {
		t.Fatalf("get session: %v", err)
	}
	if len(detail.UsageRecords) != 3 {
		t.Fatalf("expected 3 deduplicated usage records preserved across compaction, got %d: %+v", len(detail.UsageRecords), detail.UsageRecords)
	}
	for _, u := range detail.UsageRecords {
		if u.SessionId != sid || u.RunId == "" {
			t.Fatalf("expected run_id and session_id populated on every usage record, got %+v", u)
		}
	}
	if len(detail.ActivityLogs) != 2 {
		t.Fatalf("expected 2 deduplicated activity logs, got %d", len(detail.ActivityLogs))
	}
	if !strings.Contains(detail.ActivityLogs[1].Summary, "压缩") {
		t.Fatalf("unexpected activity log: %+v", detail.ActivityLogs[1])
	}
}
