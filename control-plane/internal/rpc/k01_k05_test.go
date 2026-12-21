package rpc

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestK04HookValidationInPolicy(t *testing.T) {
	ctx := context.Background()
	_, _, _, cat, _ := newTestServices(t)

	// Invalid stage
	_, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-hook",
			Name: "Hook Test",
			DefaultPolicy: &v1.ExecutionPolicy{
				Hooks: []*v1.ShellHookSpec{{Command: "echo hi"}},
			},
		},
	}))
	if err == nil {
		t.Fatalf("expected error for unspecified hook stage")
	}

	// Empty command
	_, err = cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-hook",
			Name: "Hook Test",
			DefaultPolicy: &v1.ExecutionPolicy{
				Hooks: []*v1.ShellHookSpec{{Stage: v1.HookStage_HOOK_STAGE_PRE_TOOL_USE, Command: "   "}},
			},
		},
	}))
	if err == nil {
		t.Fatalf("expected error for empty hook command")
	}

	// Invalid regex matcher
	_, err = cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-hook",
			Name: "Hook Test",
			DefaultPolicy: &v1.ExecutionPolicy{
				Hooks: []*v1.ShellHookSpec{{Stage: v1.HookStage_HOOK_STAGE_PRE_TOOL_USE, Matcher: "[invalid", Command: "echo ok"}},
			},
		},
	}))
	if err == nil {
		t.Fatalf("expected error for invalid hook regex")
	}

	// Valid hook: timeout 0 -> 30, timeout 9999 -> 600
	resp, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-hook",
			Name: "Hook Test",
			DefaultPolicy: &v1.ExecutionPolicy{
				Hooks: []*v1.ShellHookSpec{
					{Stage: v1.HookStage_HOOK_STAGE_PRE_TOOL_USE, Matcher: "bash|write_file", Command: "echo ok", TimeoutSec: 0},
					{Stage: v1.HookStage_HOOK_STAGE_STOP, Command: "echo stop", TimeoutSec: 9999, Disabled: true, Name: "stop-check"},
				},
			},
		},
	}))
	if err != nil {
		t.Fatalf("valid hooks should save: %v", err)
	}
	hooks := resp.Msg.Project.DefaultPolicy.Hooks
	if len(hooks) != 2 || hooks[0].TimeoutSec != 30 || hooks[1].TimeoutSec != 600 || !hooks[1].Disabled || hooks[1].Name != "stop-check" {
		t.Fatalf("unexpected normalized hooks: %+v", hooks)
	}
}

func TestK02MemoryValidationAndConflictPreservation(t *testing.T) {
	ctx := context.Background()
	st, _, _, cat, _ := newTestServices(t)

	// Invalid type rejected
	_, err := cat.UpsertMemory(ctx, connect.NewRequest(&v1.UpsertMemoryRequest{
		ProjectId: "p-mem",
		Memory:    &v1.MemoryItem{Name: "Bad", MemoryType: "ephemeral", Body: "hello"},
	}))
	if err == nil {
		t.Fatalf("expected error for invalid memory type")
	}

	// Frontmatter stripped and slug normalized
	up, err := cat.UpsertMemory(ctx, connect.NewRequest(&v1.UpsertMemoryRequest{
		ProjectId: "p-mem",
		Memory: &v1.MemoryItem{
			Name:       "Use Bun Package Manager",
			MemoryType: "project",
			Body:       "---\nname: dup\n---\nAlways use bun instead of npm.",
		},
	}))
	if err != nil {
		t.Fatalf("upsert memory: %v", err)
	}
	if up.Msg.Memory.Slug != "use-bun-package-manager" || up.Msg.Memory.Version != 1 {
		t.Fatalf("unexpected slug/version: %+v", up.Msg.Memory)
	}
	if strings.Contains(up.Msg.Memory.Body, "---") {
		t.Fatalf("frontmatter should be stripped: %q", up.Msg.Memory.Body)
	}

	// Concurrent commit with stale expected_version preserves both via conflict fork
	sess, err := st.CreateSession(ctx, "p-mem", "mem-conflict", false)
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r-conf-1", SessionId: sess.Summary.Id, Status: v1.RunStatus_RUN_STATUS_RUNNING}, &v1.SubmitTurnRequest{SessionId: sess.Summary.Id, UserInput: &v1.ChatMessage{Id: "u1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hi"}}}}}, "")
	if err != nil {
		t.Fatalf("enqueue: %v", err)
	}
	// Bump memory to v2 concurrently
	if _, err := st.UpsertMemory(ctx, "p-mem", &v1.MemoryItem{
		Slug: "use-bun-package-manager", Name: "Use Bun Package Manager", MemoryType: "project", Description: "v2", Body: "v2 body",
	}); err != nil {
		t.Fatalf("bump v2: %v", err)
	}
	// Worker commits with expected_version=1 (stale!)
	if _, err := st.CommitRunBundle(ctx, "w1", &v1.TaskCommitBundle{
		RunId:     "r-conf-1",
		SessionId: sess.Summary.Id,
		MemoryMutations: []*v1.MemoryMutation{{
			Op:              v1.MemoryMutationOp_MEMORY_MUTATION_OP_UPSERT,
			ExpectedVersion: 1,
			Item: &v1.MemoryItem{
				Slug: "use-bun-package-manager", Name: "Use Bun Package Manager", MemoryType: "project", Description: "worker", Body: "worker body",
			},
		}},
	}, 0); err != nil {
		t.Fatalf("commit run bundle: %v", err)
	}
	all, err := st.ListMemories(ctx, "p-mem")
	if err != nil {
		t.Fatalf("list memories: %v", err)
	}
	if len(all) != 2 {
		t.Fatalf("expected 2 memories (original + conflict fork), got %d: %+v", len(all), all)
	}
}

func TestK02K03ExtractConsolidateAndRollback(t *testing.T) {
	ctx := context.Background()
	st, _, _, cat, _ := newTestServices(t)

	var llmResponse atomic.Value
	llmResponse.Store(`[]`)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		resp := map[string]any{
			"choices": []any{map[string]any{
				"message": map[string]any{"role": "assistant", "content": llmResponse.Load().(string)},
			}},
			"usage": map[string]any{"prompt_tokens": 50, "completion_tokens": 25},
		}
		_ = json.NewEncoder(w).Encode(resp)
	}))
	defer srv.Close()

	apiKey := "sk-test"
	prof, err := cat.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{
			Id:      "aux-mock",
			Name:    "Aux Mock",
			Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
			BaseUrl: srv.URL + "/v1",
			Model:   "mock-aux",
		},
		ApiKey: &apiKey,
	}))
	if err != nil {
		t.Fatalf("upsert profile: %v", err)
	}

	// Create session with messages for manual extraction
	sess, err := st.CreateSession(ctx, "p-k03", "Extract Test", false)
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r-ext", SessionId: sess.Summary.Id, Status: v1.RunStatus_RUN_STATUS_RUNNING}, &v1.SubmitTurnRequest{SessionId: sess.Summary.Id, UserInput: &v1.ChatMessage{Id: "u-ext", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "Please always write Go tests"}}}}}, "")
	if err != nil {
		t.Fatalf("enqueue: %v", err)
	}
	if _, err := st.CommitRunBundle(ctx, "w1", &v1.TaskCommitBundle{
		RunId:     "r-ext",
		SessionId: sess.Summary.Id,
		FinalMessages: []*v1.ChatMessage{
			{Id: "m1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "Remember: our CI runs go test -race."}}}},
			{Id: "m2", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "Got it, I will remember that."}}}},
		},
	}, 0); err != nil {
		t.Fatalf("commit: %v", err)
	}

	// 1. Manual extraction: 1 valid persistent, 1 current_task (skipped), 1 temporary marker (skipped), 1 duplicate (skipped)
	llmResponse.Store(`[
		{"name":"CI Race Flag","type":"project","scope":"persistent","description":"CI runs go test -race","body":"Always verify with go test -race before merging."},
		{"name":"One-off Task","type":"project","scope":"current_task","description":"Temp task","body":"Fix current bug."},
		{"name":"Temp Note","type":"user","scope":"persistent","description":"For now skip lint","body":"Just this time skip linting in this session."},
		{"name":"CI Race Flag","type":"project","scope":"persistent","description":"Dup slug","body":"Duplicate entry."}
	]`)
	extResp, err := cat.ExtractMemoriesFromSession(ctx, connect.NewRequest(&v1.ExtractMemoriesFromSessionRequest{
		ProjectId:      "p-k03",
		SessionId:      sess.Summary.Id,
		ModelProfileId: prof.Msg.Profile.Id,
	}))
	if err != nil {
		t.Fatalf("extract memories: %v", err)
	}
	if len(extResp.Msg.Added) != 1 || extResp.Msg.Skipped != 3 {
		t.Fatalf("expected 1 added and 3 skipped, got added=%d skipped=%d", len(extResp.Msg.Added), extResp.Msg.Skipped)
	}

	// 2. Auto-consolidation guard: < 10 records skips without calling LLM
	llmResponse.Store(`INVALID JSON`)
	skipResp, err := cat.ConsolidateMemories(ctx, connect.NewRequest(&v1.ConsolidateMemoriesRequest{
		ProjectId:      "p-k03",
		ModelProfileId: prof.Msg.Profile.Id,
		Force:          false,
	}))
	if err != nil {
		t.Fatalf("non-forced below threshold should not error: %v", err)
	}
	if !strings.Contains(skipResp.Msg.Note, "不足") && !strings.Contains(skipResp.Msg.Note, "未达到") {
		t.Fatalf("expected skip note, got %q", skipResp.Msg.Note)
	}

	// Seed 9 more memories (total 10, writes >= 5)
	for i := 0; i < 9; i++ {
		if _, err := st.UpsertMemory(ctx, "p-k03", &v1.MemoryItem{
			Slug:        fmt.Sprintf("fact-%d", i),
			Name:        fmt.Sprintf("Fact %d", i),
			MemoryType:  "project",
			Description: fmt.Sprintf("Fact %d desc", i),
			Body:        fmt.Sprintf("Fact %d body", i),
		}); err != nil {
			t.Fatalf("seed memory %d: %v", i, err)
		}
	}

	// 3. Invalid LLM consolidation output must NOT touch existing 10 memories
	llmResponse.Store(`[{"name":"Dup","type":"project","description":"d1","body":"b1"},{"name":"Dup","type":"project","description":"d2","body":"b2"}]`)
	if _, err := cat.ConsolidateMemories(ctx, connect.NewRequest(&v1.ConsolidateMemoriesRequest{
		ProjectId:      "p-k03",
		ModelProfileId: prof.Msg.Profile.Id,
		Force:          false,
	})); err == nil {
		t.Fatalf("expected error on duplicate slugs in consolidation output")
	}
	afterBad, _ := st.ListMemories(ctx, "p-k03")
	if len(afterBad) != 10 {
		t.Fatalf("failed consolidation must preserve all 10 records, got %d", len(afterBad))
	}

	// 4. Valid auto-consolidation succeeds, creates backup, resets writes_since_last_consolidation
	llmResponse.Store(`[
		{"name":"Merged CI Rule","type":"project","description":"CI race tests","body":"Run go test -race."},
		{"name":"Merged Facts","type":"reference","description":"Combined project facts","body":"Facts 0 through 8 combined."}
	]`)
	consResp, err := cat.ConsolidateMemories(ctx, connect.NewRequest(&v1.ConsolidateMemoriesRequest{
		ProjectId:      "p-k03",
		ModelProfileId: prof.Msg.Profile.Id,
		Force:          false,
	}))
	if err != nil {
		t.Fatalf("valid consolidation failed: %v", err)
	}
	if consResp.Msg.BeforeCount != 10 || consResp.Msg.AfterCount != 2 || !consResp.Msg.ConsolidationState.HasBackup || consResp.Msg.ConsolidationState.WritesSinceLastConsolidation != 0 {
		t.Fatalf("unexpected consolidation result: before=%d after=%d state=%+v", consResp.Msg.BeforeCount, consResp.Msg.AfterCount, consResp.Msg.ConsolidationState)
	}

	// 5. Rollback restores all 10 pre-consolidation memories!
	rbResp, err := cat.RollbackMemoryConsolidation(ctx, connect.NewRequest(&v1.RollbackMemoryConsolidationRequest{
		ProjectId: "p-k03",
	}))
	if err != nil {
		t.Fatalf("rollback failed: %v", err)
	}
	if len(rbResp.Msg.Memories) != 10 || rbResp.Msg.ConsolidationState.HasBackup {
		t.Fatalf("expected 10 restored memories and hasBackup=false, got len=%d state=%+v", len(rbResp.Msg.Memories), rbResp.Msg.ConsolidationState)
	}

	// 6. Concurrent write conflict during consolidation aborts safely
	expected := map[string]uint64{}
	for _, m := range rbResp.Msg.Memories {
		expected[m.Slug] = m.Version
	}
	if _, err := st.UpsertMemory(ctx, "p-k03", &v1.MemoryItem{
		Slug: "concurrent-new", Name: "Concurrent", MemoryType: "user", Description: "c", Body: "c",
	}); err != nil {
		t.Fatalf("concurrent insert: %v", err)
	}
	if _, _, err := st.ConsolidateReplaceMemories(ctx, "p-k03", expected, []*v1.MemoryItem{{
		Slug: "merged", Name: "Merged", MemoryType: "project", Description: "m", Body: "m",
	}}, time.Now().UnixMilli()); err == nil {
		t.Fatalf("expected ErrMemoryConflict when concurrent write occurred")
	}
}
