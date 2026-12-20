package rpc

import (
	"context"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func newTestServices(t *testing.T) (*store.SQLiteStore, *crypto.Vault, *scheduler.Hub, *CatalogService, *ExecutionService) {
	t.Helper()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatalf("sqlite: %v", err)
	}
	t.Cleanup(func() { _ = st.Close() })
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatalf("vault: %v", err)
	}
	eb := bus.NewEventBus()
	hub := scheduler.NewHub("cp-test", st, eb)
	cat := NewCatalogService(st, vault, hub, nil)
	exec := NewExecutionService(st, vault, eb, hub, "http://localhost:8080", nil)
	return st, vault, hub, cat, exec
}

func TestS07WorkerSandboxCapabilitiesAndSessionSandboxStatus(t *testing.T) {
	st, _, hub, cat, _ := newTestServices(t)
	ctx := context.Background()

	conn := hub.Register(&v1.WorkerHello{
		WorkerId: "linux-bare-1",
		Hostname: "build-01",
		Os:       "linux",
		Arch:     "amd64",
		SandboxCapabilities: &v1.SandboxCapabilities{
			Backend:             "bwrap",
			FilesystemIsolation: true,
			NetworkIsolation:    true,
			InContainer:         false,
			Detail:              "Linux Bubblewrap (bwrap) 可用",
			BwrapAvailable:      true,
		},
	})
	defer hub.Unregister(conn, time.Second)

	workers := hub.ListWorkers()
	if len(workers) != 1 || workers[0].SandboxCapabilities == nil {
		t.Fatalf("expected worker with sandbox capabilities, got %+v", workers)
	}
	if workers[0].SandboxCapabilities.Backend != "bwrap" || !workers[0].SandboxCapabilities.NetworkIsolation {
		t.Fatalf("unexpected sandbox capabilities: %+v", workers[0].SandboxCapabilities)
	}

	sessResp, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "sb"}))
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	sid := sessResp.Msg.Session.Summary.Id
	runID := "run-sb-1"
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: runID, SessionId: sid, ProjectId: "default", WorkerId: "linux-bare-1"}, &v1.SubmitTurnRequest{
		ProjectId: "default",
		SessionId: sid,
		UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hi"}}}},
	}, "")
	if err != nil {
		t.Fatalf("enqueue: %v", err)
	}
	sbEv := &v1.RunEvent{
		RunId:     runID,
		SessionId: sid,
		Seq:       1,
		Payload: &v1.RunEvent_SandboxStatus{
			SandboxStatus: &v1.SandboxStatus{
				Backend:              "landlock",
				Enabled:              true,
				FilesystemRestricted: true,
				NetworkRestricted:    false,
				InContainer:          false,
				Detail:               "Landlock ABI v3: 仅文件写白名单生效，网络未限制",
			},
		},
	}
	if _, err := st.AppendWorkerEvents(ctx, "linux-bare-1", []*v1.RunEvent{sbEv}); err != nil {
		t.Fatalf("append sandbox event: %v", err)
	}
	detail, err := st.GetSession(ctx, sid)
	if err != nil {
		t.Fatalf("get session: %v", err)
	}
	if detail.SandboxStatus == nil || detail.SandboxStatus.Backend != "landlock" || !detail.SandboxStatus.FilesystemRestricted || detail.SandboxStatus.NetworkRestricted {
		t.Fatalf("unexpected persisted sandbox status: %+v", detail.SandboxStatus)
	}
}

func TestS08SessionGrantsRevokeAndCrossSessionInterrupts(t *testing.T) {
	st, _, hub, cat, exec := newTestServices(t)
	ctx := context.Background()

	conn := hub.Register(&v1.WorkerHello{WorkerId: "w1", Os: "darwin", Arch: "arm64"})
	defer hub.Unregister(conn, time.Second)

	s1Resp, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "s1"}))
	if err != nil {
		t.Fatalf("create s1: %v", err)
	}
	s2Resp, err := cat.CreateSession(ctx, connect.NewRequest(&v1.CreateSessionRequest{ProjectId: "default", Title: "s2"}))
	if err != nil {
		t.Fatalf("create s2: %v", err)
	}
	s1, s2 := s1Resp.Msg.Session.Summary.Id, s2Resp.Msg.Session.Summary.Id

	// Start active runs on both sessions and raise pending interrupts
	for idx, pair := range [][2]string{{s1, "run-1"}, {s2, "run-2"}} {
		sid, rid := pair[0], pair[1]
		_, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: rid, SessionId: sid, ProjectId: "default", WorkerId: "w1"}, &v1.SubmitTurnRequest{
			ProjectId: "default",
			SessionId: sid,
			UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "go"}}}},
		}, "")
		if err != nil {
			t.Fatalf("enqueue %s: %v", rid, err)
		}
		_, _ = st.UpdateRunStatus(ctx, rid, v1.RunStatus_RUN_STATUS_RUNNING, "w1", "", 0)
		req := &v1.InterruptRequest{
			InterruptId:     "int-" + rid,
			RunId:           rid,
			SessionId:       sid,
			Kind:            v1.InterruptKind_INTERRUPT_KIND_TOOL_APPROVAL,
			AgentName:       "main",
			ToolName:        "mcp__alpha__probe",
			Reason:          "首次调用",
			SuggestedPrefix: "git status",
		}
		if idx == 1 {
			req.ToolName = "bash"
			req.SuggestedPrefix = "cargo test"
		}
		ev := &v1.RunEvent{
			RunId:     rid,
			SessionId: sid,
			Seq:       1,
			Payload:   &v1.RunEvent_InterruptRaised{InterruptRaised: req},
		}
		if _, err := st.AppendWorkerEvents(ctx, "w1", []*v1.RunEvent{ev}); err != nil {
			t.Fatalf("append interrupt %s: %v", rid, err)
		}
	}

	// Cross-session pending interrupts list & session summary counts
	pendingResp, err := exec.ListPendingInterrupts(ctx, connect.NewRequest(&v1.ListPendingInterruptsRequest{}))
	if err != nil {
		t.Fatalf("ListPendingInterrupts: %v", err)
	}
	if len(pendingResp.Msg.Interrupts) != 2 {
		t.Fatalf("expected 2 pending interrupts across sessions, got %d", len(pendingResp.Msg.Interrupts))
	}
	listSess, err := cat.ListSessions(ctx, connect.NewRequest(&v1.ListSessionsRequest{ProjectId: "default"}))
	if err != nil {
		t.Fatalf("ListSessions: %v", err)
	}
	for _, sm := range listSess.Msg.Sessions {
		if (sm.Id == s1 || sm.Id == s2) && sm.PendingInterruptCount != 1 {
			t.Fatalf("expected pending_interrupt_count=1 for %s, got %d", sm.Id, sm.PendingInterruptCount)
		}
	}

	// Resolve s1 with ALLOW_FOR_SESSION -> persisted in session_grants
	_, err = exec.ResolveInterrupt(ctx, connect.NewRequest(&v1.ResolveInterruptRequest{
		Resolution: &v1.InterruptResolution{
			InterruptId: "int-run-1",
			RunId:       "run-1",
			Decision:    v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_FOR_SESSION,
		},
	}))
	if err != nil {
		t.Fatalf("resolve s1: %v", err)
	}

	// Resolve s2 with ALLOW_PREFIX_RULE -> persisted to project default_policy.allowed_command_prefixes
	_, err = exec.ResolveInterrupt(ctx, connect.NewRequest(&v1.ResolveInterruptRequest{
		Resolution: &v1.InterruptResolution{
			InterruptId:   "int-run-2",
			RunId:         "run-2",
			Decision:      v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_PREFIX_RULE,
			AllowedPrefix: "cargo   test",
		},
	}))
	if err != nil {
		t.Fatalf("resolve s2: %v", err)
	}

	// Verify s1 session grant persisted
	d1, err := st.GetSession(ctx, s1)
	if err != nil {
		t.Fatalf("get s1: %v", err)
	}
	if len(d1.SessionGrants) != 1 || d1.SessionGrants[0].Kind != v1.GrantKind_GRANT_KIND_TOOL || d1.SessionGrants[0].Value != "mcp__alpha__probe" {
		t.Fatalf("unexpected s1 grants: %+v", d1.SessionGrants)
	}

	// Verify project rule saved with normalized whitespace
	proj, err := st.GetProject(ctx, "default")
	if err != nil {
		t.Fatalf("get project: %v", err)
	}
	foundRule := false
	for _, p := range proj.Project.GetDefaultPolicy().GetAllowedCommandPrefixes() {
		if p == "cargo test" {
			foundRule = true
		}
	}
	if !foundRule {
		t.Fatalf("expected 'cargo test' in project allowed_command_prefixes, got %+v", proj.Project.GetDefaultPolicy().GetAllowedCommandPrefixes())
	}

	// Revoke s1 grant and verify tunnel receives RevokeGrant frame
	revResp, err := exec.RevokeSessionGrant(ctx, connect.NewRequest(&v1.RevokeSessionGrantRequest{
		SessionId: s1,
		GrantId:   d1.SessionGrants[0].Id,
	}))
	if err != nil {
		t.Fatalf("revoke grant: %v", err)
	}
	if len(revResp.Msg.Grants) != 0 {
		t.Fatalf("expected 0 grants after revoke, got %+v", revResp.Msg.Grants)
	}
	sawRevokeFrame := false
	for len(conn.SendCh) > 0 {
		frame := <-conn.SendCh
		if rg := frame.GetRevokeGrant(); rg != nil && rg.SessionId == s1 && rg.Value == "mcp__alpha__probe" {
			sawRevokeFrame = true
		}
	}
	if !sawRevokeFrame {
		t.Fatalf("expected RevokeGrant frame sent over worker tunnel")
	}

	// K07 RetryMcpServer routes RetryMcp frame over tunnel
	if _, err := exec.RetryMcpServer(ctx, connect.NewRequest(&v1.RetryMcpServerRequest{RunId: "run-1", ServerId: "srv-a"})); err != nil {
		t.Fatalf("RetryMcpServer: %v", err)
	}
	frame := <-conn.SendCh
	if rm := frame.GetRetryMcp(); rm == nil || rm.RunId != "run-1" || rm.ServerId != "srv-a" {
		t.Fatalf("expected RetryMcp frame, got %+v", frame)
	}
}

func TestS09GranularPolicyValidationAndRoundTrip(t *testing.T) {
	_, _, _, cat, _ := newTestServices(t)
	ctx := context.Background()

	// Invalid allowed prefix with shell metacharacters rejected
	_, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-bad",
			Name: "bad",
			DefaultPolicy: &v1.ExecutionPolicy{
				AllowedCommandPrefixes: []string{"git status; rm -rf /"},
			},
		},
	}))
	if err == nil {
		t.Fatalf("expected invalid allowed_command_prefixes to fail")
	}

	// Root "/" as extra writable path rejected
	_, err = cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-bad2",
			Name: "bad2",
			DefaultPolicy: &v1.ExecutionPolicy{
				Sandbox: &v1.SandboxPolicy{Enabled: true, ExtraWritablePaths: []string{"/"}},
			},
		},
	}))
	if err == nil {
		t.Fatalf("expected '/' extra_writable_paths to fail")
	}

	// Valid granular policy normalized, saved, and read back
	saved, err := cat.UpsertProject(ctx, connect.NewRequest(&v1.UpsertProjectRequest{
		Project: &v1.Project{
			Id:   "p-good",
			Name: "good",
			DefaultPolicy: &v1.ExecutionPolicy{
				PermissionMode:         v1.PermissionMode_PERMISSION_MODE_ASK,
				AllowedCommandPrefixes: []string{"  cargo   test ", "cargo test", "npm run"},
				DeniedCommandPrefixes:  []string{"git   push"},
				Sandbox: &v1.SandboxPolicy{
					Enabled:             true,
					AllowNetwork:        false,
					ExtraWritablePaths:  []string{" /opt/cache ", "/opt/cache"},
					ProtectedWritePaths: []string{" .env ", "secrets/"},
				},
			},
		},
	}))
	if err != nil {
		t.Fatalf("valid upsert failed: %v", err)
	}
	pol := saved.Msg.Project.DefaultPolicy
	if len(pol.AllowedCommandPrefixes) != 2 || pol.AllowedCommandPrefixes[0] != "cargo test" || pol.AllowedCommandPrefixes[1] != "npm run" {
		t.Fatalf("unexpected allowed prefixes: %+v", pol.AllowedCommandPrefixes)
	}
	if len(pol.DeniedCommandPrefixes) != 1 || pol.DeniedCommandPrefixes[0] != "git push" {
		t.Fatalf("unexpected denied prefixes: %+v", pol.DeniedCommandPrefixes)
	}
	if len(pol.Sandbox.ExtraWritablePaths) != 1 || pol.Sandbox.ExtraWritablePaths[0] != "/opt/cache" {
		t.Fatalf("unexpected extra writable paths: %+v", pol.Sandbox.ExtraWritablePaths)
	}
	if len(pol.Sandbox.ProtectedWritePaths) != 2 || pol.Sandbox.ProtectedWritePaths[0] != ".env" {
		t.Fatalf("unexpected protected paths: %+v", pol.Sandbox.ProtectedWritePaths)
	}
}

func TestK08McpSecretMaskingPreserveOriginGuardAndCollision(t *testing.T) {
	st, vault, _, cat, _ := newTestServices(t)
	ctx := context.Background()

	// 1. Create HTTP MCP with sensitive header + non-sensitive header
	created, err := cat.UpsertMcpServer(ctx, connect.NewRequest(&v1.UpsertMcpServerRequest{
		McpServer: &v1.McpServerSpec{
			Id:   "mcp-1",
			Name: "My Server",
			Transport: &v1.McpServerSpec_Http{
				Http: &v1.HttpMcp{
					Url: "https://api.example.com/mcp",
					Headers: map[string]string{
						"Authorization": "Bearer super-secret-9999",
						"X-Tenant":      "acme",
					},
				},
			},
		},
	}))
	if err != nil {
		t.Fatalf("create mcp: %v", err)
	}
	// Response MUST mask Authorization and keep X-Tenant readable
	if strings.Contains(created.Msg.McpServer.GetHttp().Headers["Authorization"], "super-secret") {
		t.Fatalf("secret leaked in UpsertMcpServerResponse: %+v", created.Msg.McpServer.GetHttp().Headers)
	}
	if created.Msg.McpServer.GetHttp().Headers["X-Tenant"] != "acme" {
		t.Fatalf("non-secret header mismatch: %+v", created.Msg.McpServer.GetHttp().Headers)
	}

	// ListMcpServers MUST also mask secret
	listed, err := cat.ListMcpServers(ctx, connect.NewRequest(&v1.ListMcpServersRequest{}))
	if err != nil || len(listed.Msg.McpServers) != 1 {
		t.Fatalf("list mcp: %v %+v", err, listed)
	}
	if strings.Contains(listed.Msg.McpServers[0].GetHttp().Headers["Authorization"], "super-secret") {
		t.Fatalf("secret leaked in ListMcpServers")
	}

	// Dispatch decryption MUST recover real plaintext secret in-memory
	stored, err := st.GetStoredMcpServer(ctx, "mcp-1")
	if err != nil {
		t.Fatalf("get stored: %v", err)
	}
	dispatched, err := decryptMcpForDispatch(vault, stored)
	if err != nil {
		t.Fatalf("decrypt: %v", err)
	}
	if dispatched.GetHttp().Headers["Authorization"] != "Bearer super-secret-9999" {
		t.Fatalf("expected decrypted secret, got %q", dispatched.GetHttp().Headers["Authorization"])
	}

	// 2. Editing without resending secret via preserve_secret_keys keeps secret intact
	_, err = cat.UpsertMcpServer(ctx, connect.NewRequest(&v1.UpsertMcpServerRequest{
		McpServer: &v1.McpServerSpec{
			Id:   "mcp-1",
			Name: "My Server",
			Transport: &v1.McpServerSpec_Http{
				Http: &v1.HttpMcp{
					Url:     "https://api.example.com/mcp/v2", // same origin!
					Headers: map[string]string{"X-Tenant": "acme-2"},
				},
			},
		},
		PreserveSecretKeys: []string{"Authorization"},
	}))
	if err != nil {
		t.Fatalf("update preserving secret failed: %v", err)
	}
	stored, _ = st.GetStoredMcpServer(ctx, "mcp-1")
	dispatched, _ = decryptMcpForDispatch(vault, stored)
	if dispatched.GetHttp().Headers["Authorization"] != "Bearer super-secret-9999" || dispatched.GetHttp().Headers["X-Tenant"] != "acme-2" {
		t.Fatalf("unexpected headers after preserve update: %+v", dispatched.GetHttp().Headers)
	}

	// 3. Changing HTTP origin while attempting to preserve secret MUST fail
	_, err = cat.UpsertMcpServer(ctx, connect.NewRequest(&v1.UpsertMcpServerRequest{
		McpServer: &v1.McpServerSpec{
			Id:   "mcp-1",
			Name: "My Server",
			Transport: &v1.McpServerSpec_Http{
				Http: &v1.HttpMcp{
					Url: "https://evil.example.org/mcp",
				},
			},
		},
		PreserveSecretKeys: []string{"Authorization"},
	}))
	if err == nil {
		t.Fatalf("expected origin change with preserved secret to be rejected")
	}

	// 4. Normalized prefix collision MUST be rejected (no silent overwrite)
	_, err = cat.UpsertMcpServer(ctx, connect.NewRequest(&v1.UpsertMcpServerRequest{
		McpServer: &v1.McpServerSpec{
			Id:   "mcp-2",
			Name: "my_server", // normalizes to same canonical prefix as "My Server"!
			Transport: &v1.McpServerSpec_Stdio{
				Stdio: &v1.StdioMcp{Command: "echo"},
			},
		},
	}))
	if err == nil || !strings.Contains(err.Error(), "冲突") {
		t.Fatalf("expected normalized prefix collision error, got: %v", err)
	}
}
