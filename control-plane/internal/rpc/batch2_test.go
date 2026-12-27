package rpc

import (
	"errors"
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestBatch2MemoryMonotonicRevisionSequence(t *testing.T) {
	ctx := t.Context()
	s, _ := newQueueService(t)
	if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: "p-rev", Name: "Rev"}, nil); err != nil {
		t.Fatal(err)
	}

	m1, err := s.store.UpsertMemory(ctx, "p-rev", &v1.MemoryItem{Slug: "alpha", Name: "Alpha", MemoryType: "project", Body: "v1"})
	if err != nil {
		t.Fatal(err)
	}
	if m1.Version == 0 {
		t.Fatalf("expected non-zero version, got %d", m1.Version)
	}

	m2, err := s.store.UpsertMemory(ctx, "p-rev", &v1.MemoryItem{Slug: "alpha", Name: "Alpha", MemoryType: "project", Body: "v2"})
	if err != nil {
		t.Fatal(err)
	}
	if m2.Version <= m1.Version {
		t.Fatalf("expected monotonic increase on update: %d -> %d", m1.Version, m2.Version)
	}

	// Delete + recreate must NOT reset version to 1.
	if err := s.store.DeleteMemory(ctx, "p-rev", "alpha"); err != nil {
		t.Fatal(err)
	}
	m3, err := s.store.UpsertMemory(ctx, "p-rev", &v1.MemoryItem{Slug: "alpha", Name: "Alpha", MemoryType: "project", Body: "recreated"})
	if err != nil {
		t.Fatal(err)
	}
	if m3.Version <= m2.Version {
		t.Fatalf("delete+recreate reset version: prev=%d recreated=%d", m2.Version, m3.Version)
	}

	// Consolidate + rollback must keep strictly increasing versions.
	consolidated, _, err := s.store.ConsolidateReplaceMemories(ctx, "p-rev", map[string]uint64{"alpha": m3.Version}, []*v1.MemoryItem{
		{Slug: "merged", Name: "Merged", MemoryType: "project", Body: "consolidated"},
	}, 1000)
	if err != nil {
		t.Fatal(err)
	}
	if len(consolidated) != 1 || consolidated[0].Version <= m3.Version {
		t.Fatalf("expected monotonic version after consolidation: prev=%d got=%+v", m3.Version, consolidated)
	}

	restored, _, err := s.store.RollbackMemoryConsolidation(ctx, "p-rev")
	if err != nil {
		t.Fatal(err)
	}
	if len(restored) != 1 || restored[0].Slug != "alpha" || restored[0].Version <= consolidated[0].Version {
		t.Fatalf("expected monotonic version after rollback: prev=%d got=%+v", consolidated[0].Version, restored)
	}
}

func TestBatch2InsertMemoryIfAbsentNoOverwrite(t *testing.T) {
	ctx := t.Context()
	s, _ := newQueueService(t)
	if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: "p-ins", Name: "Ins"}, nil); err != nil {
		t.Fatal(err)
	}

	userItem, err := s.store.UpsertMemory(ctx, "p-ins", &v1.MemoryItem{
		Slug: "build-cmd", Name: "Build", MemoryType: "project", Body: "user-authored body",
	})
	if err != nil {
		t.Fatal(err)
	}

	// Concurrent extraction attempting to write same slug must be skipped without overwriting.
	got, inserted, err := s.store.InsertMemoryIfAbsent(ctx, "p-ins", &v1.MemoryItem{
		Slug: "build-cmd", Name: "Build", MemoryType: "project", Body: "extracted body",
	})
	if err != nil {
		t.Fatal(err)
	}
	if inserted || got == nil {
		t.Fatalf("expected inserted=false and the existing item on existing slug, got inserted=%v item=%+v", inserted, got)
	}
	if got.Body != "user-authored body" || got.Version != userItem.Version {
		t.Fatalf("existing memory was overwritten: %+v", got)
	}
	listed, err := s.store.ListMemories(ctx, "p-ins")
	if err != nil || len(listed) != 1 || listed[0].Body != "user-authored body" || listed[0].Version != userItem.Version {
		t.Fatalf("existing memory was overwritten: err=%v listed=%+v", err, listed)
	}

	// Brand-new slug should insert cleanly with a higher monotonic version.
	fresh, inserted, err := s.store.InsertMemoryIfAbsent(ctx, "p-ins", &v1.MemoryItem{
		Slug: "deploy-note", Name: "Deploy", MemoryType: "project", Body: "fresh body",
	})
	if err != nil || !inserted || fresh.Version <= userItem.Version {
		t.Fatalf("expected fresh insert with higher version: inserted=%v err=%v item=%+v", inserted, err, fresh)
	}
}

func TestBatch2RollbackPreservesNewMemoriesAndDetectsConflicts(t *testing.T) {
	ctx := t.Context()
	s, _ := newQueueService(t)
	if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: "p-rb", Name: "RB"}, nil); err != nil {
		t.Fatal(err)
	}

	a, err := s.store.UpsertMemory(ctx, "p-rb", &v1.MemoryItem{Slug: "a", Name: "A", MemoryType: "project", Body: "old-a"})
	if err != nil {
		t.Fatal(err)
	}
	consolidated, _, err := s.store.ConsolidateReplaceMemories(ctx, "p-rb", map[string]uint64{"a": a.Version}, []*v1.MemoryItem{
		{Slug: "merged", Name: "Merged", MemoryType: "project", Body: "m1"},
	}, 2000)
	if err != nil {
		t.Fatal(err)
	}

	// Adding a brand-new post-consolidation memory with a distinct slug must be preserved on rollback.
	if _, err := s.store.UpsertMemory(ctx, "p-rb", &v1.MemoryItem{Slug: "post-new", Name: "PostNew", MemoryType: "project", Body: "keep-me"}); err != nil {
		t.Fatal(err)
	}
	restored, _, err := s.store.RollbackMemoryConsolidation(ctx, "p-rb")
	if err != nil {
		t.Fatalf("rollback with non-conflicting new memory failed: %v", err)
	}
	slugs := map[string]string{}
	for _, it := range restored {
		slugs[it.Slug] = it.Body
	}
	if slugs["a"] != "old-a" || slugs["post-new"] != "keep-me" || slugs["merged"] != "" {
		t.Fatalf("unexpected restored set: %+v", slugs)
	}

	// Re-consolidate and mutate a post-consolidation key: rollback must fail with ErrMemoryConflict.
	expected := map[string]uint64{}
	for _, it := range restored {
		expected[it.Slug] = it.Version
	}
	consolidated2, _, err := s.store.ConsolidateReplaceMemories(ctx, "p-rb", expected, []*v1.MemoryItem{
		{Slug: "merged2", Name: "Merged2", MemoryType: "project", Body: "m2"},
	}, 3000)
	if err != nil || len(consolidated2) != 1 || consolidated2[0].Version <= consolidated[0].Version {
		t.Fatalf("re-consolidate failed: err=%v items=%+v", err, consolidated2)
	}
	if _, err := s.store.UpsertMemory(ctx, "p-rb", &v1.MemoryItem{Slug: "merged2", Name: "Merged2", MemoryType: "project", Body: "user-edited"}); err != nil {
		t.Fatal(err)
	}
	if _, _, err := s.store.RollbackMemoryConsolidation(ctx, "p-rb"); !errors.Is(err, store.ErrMemoryConflict) {
		t.Fatalf("expected ErrMemoryConflict when post-consolidation key was edited, got %v", err)
	}
}

func TestBatch2UsageExtractionAndStrictTruncation(t *testing.T) {
	// Nested OpenAI Chat Completions cached_tokens -> cacheReported=true.
	rawOpenAI := []byte(`{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1200,"completion_tokens":30,"prompt_tokens_details":{"cached_tokens":900}}}`)
	txt, u, reported, err := parseCompletionTextAndUsageWithMeta(rawOpenAI)
	if err != nil || txt != "ok" || !reported || u.InputTokens != 1200 || u.CacheReadTokens != 900 {
		t.Fatalf("openai nested cache parse failed: txt=%q u=%+v reported=%v err=%v", txt, u, reported, err)
	}

	// Missing cache fields -> cacheReported=false.
	rawNoCache := []byte(`{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":500,"completion_tokens":10}}`)
	_, u2, reported2, err := parseCompletionTextAndUsageWithMeta(rawNoCache)
	if err != nil || reported2 || u2.InputTokens != 500 || u2.CacheReadTokens != 0 {
		t.Fatalf("no-cache parse failed: u=%+v reported=%v err=%v", u2, reported2, err)
	}

	// Anthropic cache_read_input_tokens + cache_creation_input_tokens -> cacheReported=true.
	rawAnth := []byte(`{"content":[{"type":"text","text":"done"}],"stop_reason":"end_turn","usage":{"input_tokens":400,"output_tokens":20,"cache_read_input_tokens":300,"cache_creation_input_tokens":50}}`)
	_, u3, reported3, err := parseCompletionTextAndUsageWithMeta(rawAnth)
	if err != nil || !reported3 || u3.CacheReadTokens != 300 || u3.CacheWriteTokens != 50 {
		t.Fatalf("anthropic cache parse failed: u=%+v reported=%v err=%v", u3, reported3, err)
	}

	// Truncated completion (case-insensitive) must fail checkCompletionEnd.
	for _, payload := range []string{
		`{"choices":[{"message":{"content":"partial"},"finish_reason":"LENGTH"}]}`,
		`{"content":[{"type":"text","text":"partial"}],"stop_reason":"max_tokens"}`,
		`{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}`,
	} {
		if err := checkCompletionEnd([]byte(payload)); err == nil {
			t.Fatalf("expected checkCompletionEnd error for truncated payload: %s", payload)
		}
	}
}

func TestBatch2SubmitTurnIdempotency(t *testing.T) {
	ctx := t.Context()
	s, _ := newQueueService(t)
	if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: "p-idem", Name: "Idem"}, nil); err != nil {
		t.Fatal(err)
	}
	sess, err := s.store.CreateSession(ctx, "p-idem", "idem")
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Summary.Id

	req := &v1.SubmitTurnRequest{
		ProjectId:       "p-idem",
		SessionId:       sid,
		ClientRequestId: "req-idem-001",
		UserInput: &v1.ChatMessage{
			Role:   "user",
			Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hello"}}},
		},
	}
	r1, err := s.SubmitTurn(ctx, connect.NewRequest(req))
	if err != nil {
		t.Fatal(err)
	}
	r2, err := s.SubmitTurn(ctx, connect.NewRequest(req))
	if err != nil {
		t.Fatal(err)
	}
	if r1.Msg.RunId != r2.Msg.RunId {
		t.Fatalf("duplicate client_request_id created new run: %s vs %s", r1.Msg.RunId, r2.Msg.RunId)
	}

	// Explicit resend with a new client_request_id creates a distinct run.
	req2 := &v1.SubmitTurnRequest{
		ProjectId:       "p-idem",
		SessionId:       sid,
		ClientRequestId: "req-idem-002",
		UserInput: &v1.ChatMessage{
			Role:   "user",
			Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hello again"}}},
		},
	}
	r3, err := s.SubmitTurn(ctx, connect.NewRequest(req2))
	if err != nil {
		t.Fatal(err)
	}
	if r3.Msg.RunId == r1.Msg.RunId {
		t.Fatalf("new client_request_id unexpectedly reused run %s", r1.Msg.RunId)
	}
}
