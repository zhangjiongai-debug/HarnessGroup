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
}
