package rpc

import (
	"context"
	"path/filepath"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/encoding/protojson"
)

func TestResolveModelRoutingCompactionOverrides(t *testing.T) {
	ctx := context.Background()
	tmpDir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(tmpDir, "control.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	vault, err := crypto.LoadOrInitVault(tmpDir)
	if err != nil {
		t.Fatalf("vault: %v", err)
	}
	encKey, err := vault.Encrypt("sk-test")
	if err != nil {
		t.Fatalf("encrypt: %v", err)
	}
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:              "task-high",
		Name:            "Task High",
		Kind:            v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:         "https://api.openai.com/v1",
		Model:           "gpt-5.4",
		Stream:          true,
		ReasoningEffort: v1.ReasoningEffort_REASONING_EFFORT_HIGH,
		IsDefault:       true,
	}, &encKey); err != nil {
		t.Fatalf("upsert task-high: %v", err)
	}
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:              "compact-high",
		Name:            "Compact High",
		Kind:            v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:         "https://api.openai.com/v1",
		Model:           "gpt-5.4-mini",
		Stream:          true,
		ReasoningEffort: v1.ReasoningEffort_REASONING_EFFORT_HIGH,
	}, &encKey); err != nil {
		t.Fatalf("upsert compact-high: %v", err)
	}

	svc := &ExecutionService{store: st, vault: vault}

	// A ChatGPT-only session option cannot enable Priority on an API-key provider.
	api, err := svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{MainModelProfileId: "task-high", MainPriority: true}, nil)
	if err != nil || api.Main.Priority {
		t.Fatalf("unexpected API-key Priority routing: %v", err)
	}

	// 1. No override: lightweight stays nil.
	r, err := svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId: "task-high",
		CompactContext:     true,
	}, nil)
	if err != nil {
		t.Fatalf("case 1: %v", err)
	}
	if r.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH || r.Lightweight != nil {
		t.Fatalf("case 1 unexpected routing: main=%v lw=%v", r.Main.ReasoningEffort, r.Lightweight)
	}

	// 2. Follow task model + explicit MINIMAL override: clones main so main stays HIGH.
	minimal := v1.ReasoningEffort_REASONING_EFFORT_MINIMAL
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId:         "task-high",
		LightweightReasoningEffort: &minimal,
		CompactContext:             true,
	}, nil)
	if err != nil {
		t.Fatalf("case 2: %v", err)
	}
	if r.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH {
		t.Fatalf("case 2 mutated main reasoning effort: %v", r.Main.ReasoningEffort)
	}
	if r.Lightweight == nil || r.Lightweight.ProfileId != "task-high" || r.Lightweight.ReasoningEffort != minimal {
		t.Fatalf("case 2 unexpected lightweight: %+v", r.Lightweight)
	}

	// 3. Dedicated compaction profile + explicit LOW override.
	low := v1.ReasoningEffort_REASONING_EFFORT_LOW
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId:         "task-high",
		LightweightModelProfileId:  "compact-high",
		LightweightReasoningEffort: &low,
		CompactContext:             true,
	}, nil)
	if err != nil {
		t.Fatalf("case 3: %v", err)
	}
	if r.Main.ProfileId != "task-high" || r.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH {
		t.Fatalf("case 3 unexpected main: %+v", r.Main)
	}
	if r.Lightweight == nil || r.Lightweight.ProfileId != "compact-high" || r.Lightweight.ReasoningEffort != low {
		t.Fatalf("case 3 unexpected lightweight: %+v", r.Lightweight)
	}

	// 4. ProtoJSON explicit UNSPECIFIED preserves presence on optional enum.
	var decoded v1.SubmitTurnRequest
	if err := protojson.Unmarshal([]byte(`{
		"mainModelProfileId": "task-high",
		"lightweightModelProfileId": "compact-high",
		"lightweightReasoningEffort": "REASONING_EFFORT_UNSPECIFIED",
		"compactContext": true
	}`), &decoded); err != nil {
		t.Fatalf("unmarshal: %v", err)
	}
	if decoded.LightweightReasoningEffort == nil {
		t.Fatalf("expected LightweightReasoningEffort to be present when explicitly UNSPECIFIED")
	}
	r, err = svc.resolveModelRouting(ctx, &decoded, nil)
	if err != nil {
		t.Fatalf("case 4: %v", err)
	}
	if r.Lightweight == nil || r.Lightweight.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_UNSPECIFIED {
		t.Fatalf("case 4 expected UNSPECIFIED override, got %+v", r.Lightweight)
	}

	// 5. Same-provider compaction model + compaction reasoning effort configured on ModelProfile.
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:                        "same-provider-both",
		Name:                      "OpenAI",
		Kind:                      v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:                   "https://api.openai.com/v1",
		Model:                     "gpt-5.4",
		Stream:                    true,
		ReasoningEffort:           v1.ReasoningEffort_REASONING_EFFORT_HIGH,
		CompactionModel:           "gpt-5.4-mini",
		CompactionReasoningEffort: &low,
	}, &encKey); err != nil {
		t.Fatalf("upsert same-provider-both: %v", err)
	}
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId: "same-provider-both",
		CompactContext:     true,
	}, nil)
	if err != nil {
		t.Fatalf("case 5: %v", err)
	}
	if r.Main.Model != "gpt-5.4" || r.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH {
		t.Fatalf("case 5 unexpected main: %+v", r.Main)
	}
	if r.Lightweight == nil || r.Lightweight.Model != "gpt-5.4-mini" || r.Lightweight.ReasoningEffort != low || r.Lightweight.ApiKey != "sk-test" || r.Lightweight.BaseUrl != "https://api.openai.com/v1" {
		t.Fatalf("case 5 unexpected lightweight: %+v", r.Lightweight)
	}

	// 6. Same-provider compaction model only (empty CompactionReasoningEffort -> follows main reasoning effort).
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:              "same-provider-model-only",
		Name:            "OpenAI",
		Kind:            v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:         "https://api.openai.com/v1",
		Model:           "gpt-5.4",
		Stream:          true,
		ReasoningEffort: v1.ReasoningEffort_REASONING_EFFORT_HIGH,
		CompactionModel: "gpt-5.4-nano",
	}, &encKey); err != nil {
		t.Fatalf("upsert same-provider-model-only: %v", err)
	}
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId: "same-provider-model-only",
		CompactContext:     true,
	}, nil)
	if err != nil {
		t.Fatalf("case 6: %v", err)
	}
	if r.Lightweight == nil || r.Lightweight.Model != "gpt-5.4-nano" || r.Lightweight.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH {
		t.Fatalf("case 6 unexpected lightweight: %+v", r.Lightweight)
	}

	// 7. Same-provider compaction reasoning effort = explicit UNSPECIFIED (overrides main HIGH, keeps main model).
	unspec := v1.ReasoningEffort_REASONING_EFFORT_UNSPECIFIED
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:                        "same-provider-unspec-effort",
		Name:                      "OpenAI",
		Kind:                      v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:                   "https://api.openai.com/v1",
		Model:                     "gpt-5.4",
		Stream:                    true,
		ReasoningEffort:           v1.ReasoningEffort_REASONING_EFFORT_HIGH,
		CompactionReasoningEffort: &unspec,
	}, &encKey); err != nil {
		t.Fatalf("upsert same-provider-unspec-effort: %v", err)
	}
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId: "same-provider-unspec-effort",
		CompactContext:     true,
	}, nil)
	if err != nil {
		t.Fatalf("case 7: %v", err)
	}
	if r.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_HIGH {
		t.Fatalf("case 7 mutated main: %+v", r.Main)
	}
	if r.Lightweight == nil || r.Lightweight.Model != "gpt-5.4" || r.Lightweight.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_UNSPECIFIED {
		t.Fatalf("case 7 unexpected lightweight: %+v", r.Lightweight)
	}
	if r.SubagentLight != nil {
		t.Fatalf("case 7 expected nil subagent_light when unset, got %+v", r.SubagentLight)
	}

	// 8. Same-provider subagent lower-tier model configured on main profile.
	if _, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:                 "same-provider-subagent",
		Name:               "OpenAI",
		Kind:               v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
		BaseUrl:            "https://api.openai.com/v1",
		Model:              "gpt-5.4",
		Stream:             true,
		ReasoningEffort:    v1.ReasoningEffort_REASONING_EFFORT_HIGH,
		SubagentLightModel: "gpt-5.4-mini",
	}, &encKey); err != nil {
		t.Fatalf("upsert same-provider-subagent: %v", err)
	}
	r, err = svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
		MainModelProfileId:      "same-provider-subagent",
		AuxiliaryModelProfileId: "compact-high",
	}, nil)
	if err != nil {
		t.Fatalf("case 8: %v", err)
	}
	if r.SubagentLight == nil || r.SubagentLight.Model != "gpt-5.4-mini" || r.SubagentLight.Kind != r.Main.Kind || r.SubagentLight.BaseUrl != r.Main.BaseUrl || r.SubagentLight.ApiKey != "sk-test" {
		t.Fatalf("case 8 unexpected subagent_light: %+v", r.SubagentLight)
	}
}
