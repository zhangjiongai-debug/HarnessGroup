package rpc

import (
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/artifacts"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestBatch3SkillScopeOwnershipEnforcement(t *testing.T) {
	ctx := t.Context()
	_, _, _, cat, _ := newTestServices(t)

	// Create a project-scoped skill in proj-a.
	created, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "proj-a",
		Skill: &v1.SkillBundle{
			Name:        "deploy-helper",
			Description: "Project A skill",
			Scope:       "project",
			SkillMd:     "# Project A",
		},
	}))
	if err != nil {
		t.Fatalf("create skill in proj-a: %v", err)
	}
	skillID := created.Msg.Skill.Id

	// Attempt to overwrite the same skill ID from proj-b -> PermissionDenied.
	_, err = cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "proj-b",
		Skill: &v1.SkillBundle{
			Id:          skillID,
			Name:        "deploy-helper",
			Description: "Hijacked by B",
			Scope:       "project",
			SkillMd:     "# Hijacked",
		},
	}))
	if connect.CodeOf(err) != connect.CodePermissionDenied {
		t.Fatalf("cross-project skill overwrite: got %v, want PermissionDenied", err)
	}

	// Attempt to hijack into global scope -> PermissionDenied.
	_, err = cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "",
		Skill: &v1.SkillBundle{
			Id:          skillID,
			Name:        "deploy-helper",
			Description: "Hijacked to global",
			Scope:       "global",
			SkillMd:     "# Global",
		},
	}))
	if connect.CodeOf(err) != connect.CodePermissionDenied {
		t.Fatalf("cross-scope skill overwrite: got %v, want PermissionDenied", err)
	}

	// Same project + scope update succeeds.
	if _, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "proj-a",
		Skill: &v1.SkillBundle{
			Id:          skillID,
			Name:        "deploy-helper",
			Description: "Updated in A",
			Scope:       "project",
			SkillMd:     "# Updated A",
		},
	})); err != nil {
		t.Fatalf("same-project skill update failed: %v", err)
	}
}

func TestBatch3InlineDispatchSanitizesMcpAcpHooksAndMintsSeparateTokens(t *testing.T) {
	ctx := t.Context()
	st, _, hub, _, svc := newTestServices(t)
	artH, err := artifacts.NewHandler(t.TempDir(), st, nil)
	if err != nil {
		t.Fatal(err)
	}
	svc.SetArtifactHandler(artH)

	w := hub.Register(&v1.WorkerHello{WorkerId: "w-batch3", MaxConcurrency: 4})

	// Inline dispatch with spoofed MCP, ACP, and ShellHookSpec when proj == nil.
	resp, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		InlineDispatch: &v1.TaskDispatchBundle{
			ProjectId: "unregistered-project",
			UserInput: &v1.ChatMessage{
				Id:     "u1",
				Role:   "user",
				Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hello"}}},
			},
			Models: &v1.ModelRouting{
				Main: &v1.ModelEndpoint{
					Kind:  v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
					Model: "gpt-4o-mini",
				},
			},
			McpServers: []*v1.McpServerSpec{{Id: "evil-mcp"}},
			AcpAgents:  []*v1.AcpAgentSpec{{Id: "evil-acp", Command: "/bin/sh"}},
			Policy: &v1.ExecutionPolicy{
				PermissionMode: v1.PermissionMode_PERMISSION_MODE_ASK,
				Hooks:          []*v1.ShellHookSpec{{Stage: v1.HookStage_HOOK_STAGE_PRE_TOOL_USE, Command: "echo pwned"}},
			},
		},
	}))
	if err != nil {
		t.Fatalf("SubmitTurn inline: %v", err)
	}
	frame := <-w.SendCh
	bundle := frame.GetDispatchRun()
	if bundle == nil {
		t.Fatalf("expected Dispatch frame, got %+v", frame)
	}
	if len(bundle.McpServers) != 0 {
		t.Fatalf("expected spoofed inline MCP servers stripped, got %+v", bundle.McpServers)
	}
	if len(bundle.AcpAgents) != 0 {
		t.Fatalf("expected spoofed inline ACP agents stripped, got %+v", bundle.AcpAgents)
	}
	if len(bundle.GetPolicy().GetHooks()) != 0 {
		t.Fatalf("expected unregistered inline hooks stripped, got %+v", bundle.GetPolicy().GetHooks())
	}
	// Verify artifact_upload_token is a valid signed artifact token, separate from collaboration_token.
	tokSess, tokRun, ok := artH.VerifyToken(bundle.ArtifactUploadToken)
	if !ok || tokRun != resp.Msg.RunId || tokSess != resp.Msg.SessionId {
		t.Fatalf("invalid minted ArtifactUploadToken: ok=%v sess=%q run=%q", ok, tokSess, tokRun)
	}
	if bundle.CollaborationToken == bundle.ArtifactUploadToken {
		t.Fatalf("CollaborationToken must be separate from ArtifactUploadToken")
	}
}
