package rpc

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func newTestExecForAcp(t *testing.T) (*ExecutionService, store.Store) {
	t.Helper()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "acp.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	t.Cleanup(func() { _ = st.Close() })
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatalf("vault: %v", err)
	}
	eb := bus.NewEventBus()
	hub := scheduler.NewHub("cp-test", st, eb)
	oauth := NewChatGPTOAuthManager(st, vault)
	gh := NewGitHubAppManager(st, vault)
	return NewExecutionService(st, vault, eb, hub, "http://127.0.0.1:0", oauth, gh), st
}

func postAcp(t *testing.T, svc *ExecutionService, body any) (int, map[string]any) {
	t.Helper()
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatal(err)
	}
	req := httptest.NewRequest(http.MethodPost, acpPath, strings.NewReader(string(raw)))
	req.Header.Set("Content-Type", "application/json")
	rec := httptest.NewRecorder()
	svc.acpHandler(rec, req)
	var out map[string]any
	_ = json.Unmarshal(rec.Body.Bytes(), &out)
	return rec.Code, out
}

func TestAcpAgentCrudSecretsAndResolution(t *testing.T) {
	svc, _ := newTestExecForAcp(t)
	ctx := context.Background()

	// Invalid name rejected
	code, _ := postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			Name:    "bad name!",
			Command: "gemini",
			Enabled: true,
		},
	})
	if code != http.StatusBadRequest {
		t.Fatalf("expected 400 for invalid name, got %d", code)
	}

	// Valid upsert with plain + secret env
	code, res := postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			Name:           "gemini",
			Command:        "/usr/local/bin/gemini",
			Args:           []string{"--experimental-acp"},
			Env:            map[string]string{"FOO": "bar", "GEMINI_API_KEY": "sk-secret-123"},
			DefaultMode:    "plan",
			AuthMethodID:   "oauth",
			PassMcpServers: true,
			Enabled:        true,
		},
	})
	if code != http.StatusOK {
		t.Fatalf("expected 200 upsert, got %d: %v", code, res)
	}
	agentObj := res["agent"].(map[string]any)
	id := agentObj["id"].(string)
	envMap := agentObj["env"].(map[string]any)
	if envMap["FOO"] != "bar" {
		t.Fatalf("expected plain env FOO=bar, got %v", envMap)
	}
	if _, leaked := envMap["GEMINI_API_KEY"]; leaked {
		t.Fatalf("secret env key must be redacted from response")
	}
	secrets := agentObj["secret_env_keys"].([]any)
	if len(secrets) != 1 || secrets[0] != "GEMINI_API_KEY" {
		t.Fatalf("expected GEMINI_API_KEY in secret_env_keys, got %v", secrets)
	}

	// Duplicate name (case-insensitive) rejected
	code, _ = postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			Name:    "GEMINI",
			Command: "other",
			Enabled: true,
		},
	})
	if code != http.StatusConflict {
		t.Fatalf("expected 409 for duplicate name, got %d", code)
	}

	// Update preserving secret key
	code, _ = postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			ID:                id,
			Name:              "gemini",
			Command:           "/usr/local/bin/gemini",
			Args:              []string{"--experimental-acp"},
			Env:               map[string]string{"FOO": "baz"},
			PreserveSecretKey: []string{"GEMINI_API_KEY"},
			DefaultMode:       "code",
			PassMcpServers:    false,
			Enabled:           true,
		},
	})
	if code != http.StatusOK {
		t.Fatalf("expected 200 update, got %d", code)
	}

	// Resolve for dispatch must decrypt secret and attach metadata keys
	specs, err := svc.resolveAcpAgents(ctx)
	if err != nil {
		t.Fatalf("resolveAcpAgents: %v", err)
	}
	if len(specs) != 1 {
		t.Fatalf("expected 1 enabled spec, got %d", len(specs))
	}
	if specs[0].Env["GEMINI_API_KEY"] != "sk-secret-123" {
		t.Fatalf("expected preserved secret, got %q", specs[0].Env["GEMINI_API_KEY"])
	}
	if specs[0].Env[acpMetaDefaultMode] != "code" || specs[0].Env[acpMetaPassMcpServers] != "false" {
		t.Fatalf("unexpected meta keys: %v", specs[0].Env)
	}

	// Disabled agent excluded from dispatch
	code, _ = postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			ID:      id,
			Name:    "gemini",
			Command: "/usr/local/bin/gemini",
			Enabled: false,
		},
	})
	if code != http.StatusOK {
		t.Fatalf("expected 200 disable, got %d", code)
	}
	specs, err = svc.resolveAcpAgents(ctx)
	if err != nil || len(specs) != 0 {
		t.Fatalf("expected 0 enabled specs, got %d (err=%v)", len(specs), err)
	}

	// Delete agent
	code, _ = postAcp(t, svc, acpRequest{Operation: "delete_agent", ID: id})
	if code != http.StatusOK {
		t.Fatalf("expected 200 delete, got %d", code)
	}
	code, res = postAcp(t, svc, acpRequest{Operation: "list_agents"})
	if code != http.StatusOK || len(res["agents"].([]any)) != 0 {
		t.Fatalf("expected empty list after delete, got %d %v", code, res)
	}
}

func TestAcpAuditPersistenceFromCommit(t *testing.T) {
	svc, st := newTestExecForAcp(t)
	ctx := context.Background()

	payload := `{"id":"acpaud_1","agent":"mock","acp_session_id":"sess_42","started_at_ms":1000,"duration_ms":2500,"tool_calls":3,"files_changed":["a.txt"],"stop_reason":"end_turn","worktree":"wt-1"}`
	entry := &v1.ActivityEntry{
		Id:       "act_1",
		Category: v1.ActivityCategory_ACTIVITY_CATEGORY_SUBAGENT,
		Source:   "acp:mock",
		Summary:  "ACP 委派完成：mock",
		Detail:   acpAuditActivityPrefix + payload,
	}
	commit := &v1.TaskCommitBundle{
		RunId:        "run_1",
		SessionId:    "session_1",
		ActivityLogs: []*v1.ActivityEntry{entry},
	}
	persistAcpAuditsFromCommit(ctx, st, "proj_1", commit)

	if strings.HasPrefix(entry.Detail, acpAuditActivityPrefix) {
		t.Fatalf("expected internal audit prefix to be formatted for UI, got %q", entry.Detail)
	}
	if !strings.Contains(entry.Detail, "sess_42") || !strings.Contains(entry.Detail, "end_turn") {
		t.Fatalf("unexpected formatted detail: %q", entry.Detail)
	}

	code, res := postAcp(t, svc, acpRequest{
		Operation: "list_audit",
		ProjectID: "proj_1",
		SessionID: "session_1",
	})
	if code != http.StatusOK {
		t.Fatalf("list_audit failed: %d", code)
	}
	records := res["records"].([]any)
	if len(records) != 1 {
		t.Fatalf("expected 1 audit record, got %d", len(records))
	}
	rec := records[0].(map[string]any)
	if rec["agent"] != "mock" || rec["acp_session_id"] != "sess_42" || rec["worktree"] != "wt-1" {
		t.Fatalf("unexpected audit record: %v", rec)
	}
}

func TestAcpGlobalConfigPersistenceAndResolution(t *testing.T) {
	svc, _ := newTestExecForAcp(t)
	ctx := context.Background()

	// Default empty global config
	code, res := postAcp(t, svc, acpRequest{Operation: "get_global_config"})
	if code != http.StatusOK {
		t.Fatalf("expected 200 get_global_config, got %d: %v", code, res)
	}
	cfg := res["global_config"].(map[string]any)
	if cfg["main_model"] != "" || cfg["main_reasoning_effort"] != "" {
		t.Fatalf("expected empty default global config, got %v", cfg)
	}

	// Invalid reasoning effort rejected
	code, _ = postAcp(t, svc, acpRequest{
		Operation: "save_global_config",
		GlobalConfig: &store.AcpGlobalConfig{
			MainModel:           "gemini-3-pro",
			MainReasoningEffort: "ultra",
		},
	})
	if code != http.StatusBadRequest {
		t.Fatalf("expected 400 for invalid reasoning effort, got %d", code)
	}

	// Valid save
	code, res = postAcp(t, svc, acpRequest{
		Operation: "save_global_config",
		GlobalConfig: &store.AcpGlobalConfig{
			MainModel:                 " gemini-3-pro ",
			MainReasoningEffort:       "HIGH",
			SubagentModel:             "gemini-3-flash",
			SubagentReasoningEffort:   "low",
			CompactionModel:           "gemini-2.5-flash",
			CompactionReasoningEffort: "minimal",
		},
	})
	if code != http.StatusOK {
		t.Fatalf("expected 200 save_global_config, got %d: %v", code, res)
	}
	saved := res["global_config"].(map[string]any)
	if saved["main_model"] != "gemini-3-pro" || saved["main_reasoning_effort"] != "high" ||
		saved["subagent_model"] != "gemini-3-flash" || saved["subagent_reasoning_effort"] != "low" ||
		saved["compaction_model"] != "gemini-2.5-flash" || saved["compaction_reasoning_effort"] != "minimal" {
		t.Fatalf("unexpected saved global config: %v", saved)
	}

	// Create an ACP agent and verify resolveAcpAgents injects the global config metadata
	code, _ = postAcp(t, svc, acpRequest{
		Operation: "upsert_agent",
		Agent: &acpAgentDTO{
			Name:           "antigravity",
			Command:        "agy",
			Args:           []string{"acp"},
			PassMcpServers: true,
			Enabled:        true,
		},
	})
	if code != http.StatusOK {
		t.Fatalf("expected 200 upsert_agent, got %d", code)
	}
	specs, err := svc.resolveAcpAgents(ctx)
	if err != nil {
		t.Fatalf("resolveAcpAgents failed: %v", err)
	}
	if len(specs) != 1 {
		t.Fatalf("expected 1 resolved agent, got %d", len(specs))
	}
	env := specs[0].Env
	if env[acpMetaMainModel] != "gemini-3-pro" ||
		env[acpMetaMainReasoningEffort] != "high" ||
		env[acpMetaSubagentModel] != "gemini-3-flash" ||
		env[acpMetaSubagentReasoningEffort] != "low" ||
		env[acpMetaCompactionModel] != "gemini-2.5-flash" ||
		env[acpMetaCompactionReasoningEffort] != "minimal" {
		t.Fatalf("expected global model config in resolved ACP env, got %v", env)
	}
}
