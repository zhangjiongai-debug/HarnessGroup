package rpc

import (
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

func TestPolicyOverridesAndExplicitZero(t *testing.T) {
	p := &v1.ExecutionPolicy{
		PermissionMode:     v1.PermissionMode_PERMISSION_MODE_READ_ONLY,
		CustomSystemPrompt: "project marker", DeniedCommandPrefixes: []string{"git push"}, AllowedCommandPrefixes: []string{"git status"},
		Sandbox:   &v1.SandboxPolicy{Enabled: true, AllowNetwork: true, ProtectedWritePaths: []string{"private"}, ExtraWritablePaths: []string{"shared"}},
		MaxRounds: 14, MaxArtifactBytes: 42, InterruptTimeoutSec: 90, AutoWake: proto.Bool(true), PlanMode: true,
		Hooks: []*v1.ShellHookSpec{{Command: "echo hi"}}, LimitTurns: proto.Bool(true), ContextSoftCapTokens: proto.Int32(80000),
	}
	proj := &store.StoredProject{Project: &v1.Project{DefaultPolicy: p}}
	ask := &v1.ExecutionPolicy{PermissionMode: v1.PermissionMode_PERMISSION_MODE_ASK}
	expected := proto.Clone(p).(*v1.ExecutionPolicy)
	expected.PermissionMode = ask.PermissionMode
	if got := resolvePolicy(ask, proj); !proto.Equal(expected, got) {
		t.Fatalf("ask dropped fields: %v", got)
	}
	patch := &v1.ExecutionPolicy{AutoWake: proto.Bool(false), AllowedCommandPrefixes: []string{"ls"}, ContextSoftCapTokens: proto.Int32(0)}
	paths := []string{"custom_system_prompt", "denied_command_prefixes", "sandbox.allow_network", "sandbox.extra_writable_paths", "plan_mode", "max_rounds", "hooks", "limit_turns"}
	if err := validatePolicyFields(paths); err != nil {
		t.Fatal(err)
	}
	got := resolvePolicy(patch, proj, paths...)
	if got.CustomSystemPrompt != "" || len(got.DeniedCommandPrefixes) != 0 || got.Sandbox.AllowNetwork || !got.Sandbox.Enabled || len(got.Sandbox.ExtraWritablePaths) != 0 ||
		got.Sandbox.ProtectedWritePaths[0] != "private" || got.PlanMode || got.MaxRounds != 0 || got.MaxArtifactBytes != 42 || len(got.Hooks) != 0 ||
		got.LimitTurns == nil || got.GetLimitTurns() || got.GetAutoWake() || got.GetContextSoftCapTokens() != 0 || len(got.AllowedCommandPrefixes) != 1 || got.AllowedCommandPrefixes[0] != "ls" {
		t.Fatalf("bad zero/list semantics: %v", got)
	}
	got.Sandbox.ProtectedWritePaths[0] = "changed"
	got.AllowedCommandPrefixes[0] = "changed"
	if !p.PlanMode || p.Sandbox.ProtectedWritePaths[0] != "private" || patch.AllowedCommandPrefixes[0] != "ls" {
		t.Fatal("mutated source")
	}
	for _, path := range []string{"sandbox", "sandbox.unknown", "max_rounds.foo", ""} {
		if validatePolicyFields([]string{path}) == nil {
			t.Errorf("accepted invalid field %q", path)
		}
	}
}

func TestProjectPatchAndQueuedPolicy(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	secret := "secret"
	p := &v1.Project{Id: "default", Name: "old", DefaultModelProfileId: "", DefaultSkillIds: []string{"s"},
		DefaultMcpIds: []string{"a"}, DefaultPolicy: &v1.ExecutionPolicy{PlanMode: true, CustomSystemPrompt: "old", MaxArtifactBytes: 456, DeniedCommandPrefixes: []string{"rm"}}}
	if _, err := svc.store.UpsertProject(ctx, p, &secret); err != nil {
		t.Fatal(err)
	}
	first := submitText(t, svc, "", "first")
	b := dispatched(t, worker, first.RunId)
	queued, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{SessionId: first.SessionId, UserInput: &v1.ChatMessage{Id: "next"}, PolicyOverrideFields: []string{"plan_mode"}}))
	if err != nil {
		t.Fatal(err)
	}
	p.DefaultPolicy.CustomSystemPrompt = "updated"
	if _, err := svc.store.UpsertProject(ctx, p, nil, "default_policy"); err != nil {
		t.Fatal(err)
	}
	cat := NewCatalogService(svc.store, svc.vault, svc.hub, nil)
	saved, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{Project: &v1.Project{Id: "default", Name: "new"}, UpdateFields: []string{"name"}}))
	if err != nil {
		t.Fatal(err)
	}
	got := saved.Msg.Project
	if got.Name != "new" || !got.HasGitSecret || !proto.Equal(got.DefaultPolicy, p.DefaultPolicy) || got.DefaultSkillIds[0] != "s" || got.DefaultMcpIds[0] != "a" {
		t.Fatal(got)
	}
	legacy, err := svc.store.UpsertProject(ctx, &v1.Project{Id: "default", Name: "old client"}, nil)
	if err != nil || !proto.Equal(legacy.GetDefaultPolicy(), p.DefaultPolicy) || len(legacy.GetDefaultMcpIds()) != 1 {
		t.Fatalf("legacy editor lost policy or services: %v %v", legacy, err)
	}
	next, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{RunId: first.RunId, SessionId: first.SessionId, FinalMessages: []*v1.ChatMessage{b.UserInput}}, 0)
	if err != nil {
		t.Fatal(err)
	}
	svc.hub.CompleteRun(worker.WorkerID, first.RunId, next)
	policy := dispatched(t, worker, queued.Msg.RunId).Policy
	if policy.PlanMode || policy.CustomSystemPrompt != "updated" || policy.MaxArtifactBytes != 456 {
		t.Fatal(policy)
	}
}

func TestMcpProjectSelectionAndDiscovery(t *testing.T) {
	svc, w := newQueueService(t)
	ctx := t.Context()
	for _, id := range []string{"a", "b"} {
		if _, err := svc.store.UpsertStoredMcpServer(ctx, &v1.McpServerSpec{Id: id, Name: id, EnabledByDefault: id == "a"}, ""); err != nil {
			t.Fatal(err)
		}
	}
	for _, p := range []*v1.Project{{Id: "legacy", DefaultMcpIds: []string{"b"}}, {Id: "off", UseDefaultMcpIds: true}} {
		if _, err := svc.store.UpsertProject(ctx, p, nil); err != nil {
			t.Fatal(err)
		}
	}
	for _, tc := range []struct {
		pid      string
		override bool
		ids      []string
		want     string
	}{
		{"default", false, nil, "a"}, {"legacy", false, nil, "b"}, {"off", false, nil, ""},
		{"legacy", true, []string{"a", "b"}, "b"}, {"default", true, nil, ""}, {"off", true, []string{"a"}, ""},
	} {
		res, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{ProjectId: tc.pid, UserInput: &v1.ChatMessage{Id: "question"}, UseMcpIdsOverride: tc.override, McpIdsOverride: tc.ids}))
		if err != nil {
			t.Fatal(err)
		}
		b := dispatched(t, w, res.Msg.RunId)
		if (tc.want == "" && len(b.McpServers) != 0) || (tc.want != "" && (len(b.McpServers) != 1 || b.McpServers[0].Id != tc.want)) {
			t.Fatalf("%v: %v", tc, b.McpServers)
		}
		discovery := &v1.McpDiscovery{Servers: []*v1.McpServerStatus{{ServerId: tc.want, Tools: []string{"probe"}}}}
		if err := svc.store.AppendRunEvents(ctx, []*v1.RunEvent{{RunId: b.RunId, SessionId: b.SessionId, Seq: 1, Payload: &v1.RunEvent_McpDiscovery{McpDiscovery: discovery}}}); err != nil {
			t.Fatal(err)
		}
		detail, err := svc.store.GetSession(ctx, b.SessionId)
		if err != nil || !proto.Equal(discovery, detail.GetMcpDiscovery()) {
			t.Fatalf("%v %v", detail, err)
		}
	}
	inline, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{ProjectId: "off", McpServers: []*v1.McpServerSpec{{Id: "a"}}}}))
	if err != nil {
		t.Fatal(err)
	}
	if len(dispatched(t, w, inline.Msg.RunId).McpServers) != 0 {
		t.Fatal("inline bypassed disabled project")
	}
}

func TestSandboxDefaultFullOnAndManualNetworkOff(t *testing.T) {
	got := resolvePolicy(nil, nil)
	if got.GetSandbox() == nil || !got.Sandbox.Enabled || !got.Sandbox.AllowNetwork {
		t.Fatalf("expected default sandbox enabled with network allowed, got %+v", got.GetSandbox())
	}

	// Touching another sandbox field when project has no Sandbox submessage preserves AllowNetwork=true.
	withWritable := resolvePolicy(
		&v1.ExecutionPolicy{Sandbox: &v1.SandboxPolicy{Enabled: true, ExtraWritablePaths: []string{"/opt/cache"}}},
		&store.StoredProject{Project: &v1.Project{Id: "p1", DefaultPolicy: &v1.ExecutionPolicy{}}},
	)
	if !withWritable.GetSandbox().GetEnabled() || !withWritable.GetSandbox().GetAllowNetwork() {
		t.Fatalf("expected sandbox allow_network default true preserved, got %+v", withWritable.GetSandbox())
	}

	// Manually turning off allow_network via explicit zero field disables sandbox network.
	manualOff := resolvePolicy(
		&v1.ExecutionPolicy{Sandbox: &v1.SandboxPolicy{Enabled: true, AllowNetwork: false}},
		nil,
		"sandbox.allow_network",
	)
	if !manualOff.GetSandbox().GetEnabled() || manualOff.GetSandbox().GetAllowNetwork() {
		t.Fatalf("expected manual sandbox.allow_network=false to apply, got %+v", manualOff.GetSandbox())
	}
}
