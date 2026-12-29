package rpc

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"regexp"
	"sort"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	acpPath                          = "/api/v1/acp"
	acpProbeSessionID                = "__acp_probe__"
	acpMetaDefaultMode               = "__HARNESS_ACP_DEFAULT_MODE__"
	acpMetaAuthMethodID              = "__HARNESS_ACP_AUTH_METHOD_ID__"
	acpMetaPassMcpServers            = "__HARNESS_ACP_PASS_MCP__"
	acpMetaMainModel                 = "__HARNESS_ACP_MAIN_MODEL__"
	acpMetaMainReasoningEffort       = "__HARNESS_ACP_MAIN_REASONING_EFFORT__"
	acpMetaSubagentModel             = "__HARNESS_ACP_SUBAGENT_MODEL__"
	acpMetaSubagentReasoningEffort   = "__HARNESS_ACP_SUBAGENT_REASONING_EFFORT__"
	acpMetaCompactionModel           = "__HARNESS_ACP_COMPACTION_MODEL__"
	acpMetaCompactionReasoningEffort = "__HARNESS_ACP_COMPACTION_REASONING_EFFORT__"
	acpAuditActivityPrefix           = "__HARNESS_ACP_AUDIT__:"
)

var validAcpNameRe = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$`)

type acpAgentDTO struct {
	ID                        string            `json:"id"`
	Name                      string            `json:"name"`
	Command                   string            `json:"command"`
	Args                      []string          `json:"args"`
	Env                       map[string]string `json:"env,omitempty"`
	SecretEnvKeys             []string          `json:"secret_env_keys,omitempty"`
	PreserveSecretKey         []string          `json:"preserve_secret_keys,omitempty"`
	DefaultMode               string            `json:"default_mode,omitempty"`
	AuthMethodID              string            `json:"auth_method_id,omitempty"`
	PassMcpServers            bool              `json:"pass_mcp_servers"`
	Enabled                   bool              `json:"enabled"`
	MainModel                 string            `json:"main_model,omitempty"`
	MainReasoningEffort       string            `json:"main_reasoning_effort,omitempty"`
	SubagentModel             string            `json:"subagent_model,omitempty"`
	SubagentReasoningEffort   string            `json:"subagent_reasoning_effort,omitempty"`
	CompactionModel           string            `json:"compaction_model,omitempty"`
	CompactionReasoningEffort string            `json:"compaction_reasoning_effort,omitempty"`
	UpdatedAtMs               int64             `json:"updated_at_ms,omitempty"`
}

type acpRequest struct {
	Operation     string       `json:"operation"`
	ID            string       `json:"id,omitempty"`
	ProjectID     string       `json:"project_id,omitempty"`
	SessionID     string       `json:"session_id,omitempty"`
	WorkerID      string       `json:"worker_id,omitempty"`
	LabelSelector string       `json:"label_selector,omitempty"`
	Save          bool         `json:"save,omitempty"`
	Limit         int          `json:"limit,omitempty"`
	Agent         *acpAgentDTO `json:"agent,omitempty"`
}

type acpProbePayload struct {
	Op    string       `json:"op"`
	Agent *acpAgentDTO `json:"agent,omitempty"`
}

type acpDetectResult struct {
	Agents []acpAgentDTO `json:"agents"`
	Saved  int           `json:"saved"`
	Detail string        `json:"detail,omitempty"`
}

type acpTestResult struct {
	Ok                        bool                `json:"ok"`
	Message                   string              `json:"message"`
	SessionWarning            string              `json:"session_warning,omitempty"`
	AgentInfo                 string              `json:"agent_info,omitempty"`
	ProtocolVersion           int                 `json:"protocol_version,omitempty"`
	SupportsLoadSession       bool                `json:"supports_load_session,omitempty"`
	AuthMethods               []acpAuthMethodInfo `json:"auth_methods,omitempty"`
	AvailableModels           []acpOptionInfo     `json:"available_models,omitempty"`
	AvailableReasoningEfforts []acpOptionInfo     `json:"available_reasoning_efforts,omitempty"`
	DefaultModelID            string              `json:"default_model_id,omitempty"`
	Stderr                    string              `json:"stderr,omitempty"`
}

type acpAuthMethodInfo struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

type acpOptionInfo struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

func (s *ExecutionService) acpHandler(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	enc := json.NewEncoder(w)
	var req acpRequest
	if r.Method != http.MethodPost || !strings.HasPrefix(r.Header.Get("Content-Type"), "application/json") ||
		json.NewDecoder(http.MaxBytesReader(w, r.Body, 1<<20)).Decode(&req) != nil {
		w.WriteHeader(http.StatusBadRequest)
		_ = enc.Encode(map[string]string{"message": "请求格式错误"})
		return
	}
	res, status, err := s.handleAcpOp(r.Context(), req)
	if err != nil {
		if status == 0 {
			status = http.StatusBadRequest
		}
		w.WriteHeader(status)
		_ = enc.Encode(map[string]string{"message": err.Error()})
		return
	}
	_ = enc.Encode(res)
}

func (s *ExecutionService) handleAcpOp(ctx context.Context, req acpRequest) (any, int, error) {
	switch strings.TrimSpace(req.Operation) {
	case "list_agents":
		items, err := s.store.ListAcpAgents(ctx)
		if err != nil {
			return nil, http.StatusInternalServerError, err
		}
		out := make([]acpAgentDTO, 0, len(items))
		for _, item := range items {
			out = append(out, s.redactAcpAgent(item))
		}
		return map[string]any{"agents": out}, http.StatusOK, nil

	case "upsert_agent":
		if req.Agent == nil {
			return nil, http.StatusBadRequest, errors.New("agent is required")
		}
		saved, status, err := s.upsertAcpAgent(ctx, *req.Agent)
		if err != nil {
			return nil, status, err
		}
		return map[string]any{"agent": s.redactAcpAgent(saved)}, http.StatusOK, nil

	case "delete_agent":
		id := strings.TrimSpace(req.ID)
		if id == "" {
			return nil, http.StatusBadRequest, errors.New("id is required")
		}
		if err := s.store.DeleteAcpAgent(ctx, id); err != nil {
			return nil, http.StatusInternalServerError, err
		}
		return map[string]any{"deleted": true}, http.StatusOK, nil

	case "detect_agents":
		res, status, err := s.detectAcpAgentsOnWorker(ctx, req)
		if err != nil {
			return nil, status, err
		}
		return res, http.StatusOK, nil

	case "test_agent":
		if req.Agent == nil && strings.TrimSpace(req.ID) == "" {
			return nil, http.StatusBadRequest, errors.New("agent or id is required")
		}
		res, status, err := s.testAcpAgentOnWorker(ctx, req)
		if err != nil {
			return nil, status, err
		}
		return res, http.StatusOK, nil

	case "list_audit":
		records, err := s.store.ListAcpAudit(ctx, req.ProjectID, req.SessionID, req.Limit)
		if err != nil {
			return nil, http.StatusInternalServerError, err
		}
		if records == nil {
			records = []*store.AcpAuditRecord{}
		}
		return map[string]any{"records": records}, http.StatusOK, nil

	default:
		return nil, http.StatusBadRequest, fmt.Errorf("未知的 ACP 操作: %s", req.Operation)
	}
}

func (s *ExecutionService) redactAcpAgent(item *store.StoredAcpAgent) acpAgentDTO {
	args := append([]string(nil), item.Args...)
	if args == nil {
		args = []string{}
	}
	env := make(map[string]string)
	secretSet := make(map[string]bool)
	for _, k := range item.SecretEnvKeys {
		secretSet[k] = true
	}
	for k, v := range item.Env {
		if secretSet[k] || isSensitiveMcpKey(k) {
			secretSet[k] = true
			continue
		}
		env[k] = v
	}
	secretKeys := make([]string, 0, len(secretSet))
	for k := range secretSet {
		secretKeys = append(secretKeys, k)
	}
	sort.Strings(secretKeys)
	return acpAgentDTO{
		ID:                        item.ID,
		Name:                      item.Name,
		Command:                   item.Command,
		Args:                      args,
		Env:                       env,
		SecretEnvKeys:             secretKeys,
		DefaultMode:               item.DefaultMode,
		AuthMethodID:              item.AuthMethodID,
		PassMcpServers:            item.PassMcpServers,
		Enabled:                   item.Enabled,
		MainModel:                 item.MainModel,
		MainReasoningEffort:       item.MainReasoningEffort,
		SubagentModel:             item.SubagentModel,
		SubagentReasoningEffort:   item.SubagentReasoningEffort,
		CompactionModel:           item.CompactionModel,
		CompactionReasoningEffort: item.CompactionReasoningEffort,
		UpdatedAtMs:               item.UpdatedAtMs,
	}
}

func (s *ExecutionService) decryptAcpEnv(item *store.StoredAcpAgent) (map[string]string, error) {
	merged := make(map[string]string, len(item.Env))
	for k, v := range item.Env {
		merged[k] = v
	}
	if strings.TrimSpace(item.EncryptedEnv) != "" {
		raw, err := s.vault.Decrypt(item.EncryptedEnv)
		if err != nil {
			return nil, err
		}
		if strings.TrimSpace(raw) != "" {
			var secrets map[string]string
			if err := json.Unmarshal([]byte(raw), &secrets); err != nil {
				return nil, err
			}
			for k, v := range secrets {
				merged[k] = v
			}
		}
	}
	return merged, nil
}

func (s *ExecutionService) upsertAcpAgent(ctx context.Context, dto acpAgentDTO) (*store.StoredAcpAgent, int, error) {
	name := strings.TrimSpace(dto.Name)
	if !validAcpNameRe.MatchString(name) {
		return nil, http.StatusBadRequest, errors.New("名称只能包含字母、数字、点、下划线和连字符，且须以字母或数字开头")
	}
	cmd := strings.TrimSpace(dto.Command)
	if cmd == "" {
		return nil, http.StatusBadRequest, errors.New("命令不能为空")
	}
	id := strings.TrimSpace(dto.ID)
	if id == "" {
		id = "acp_" + uuid.NewString()[:8]
	}

	existingList, err := s.store.ListAcpAgents(ctx)
	if err != nil {
		return nil, http.StatusInternalServerError, err
	}
	var existing *store.StoredAcpAgent
	for _, item := range existingList {
		if item.ID == id {
			existing = item
			continue
		}
		if strings.EqualFold(item.Name, name) {
			return nil, http.StatusConflict, fmt.Errorf("已存在同名的外部智能体 '%s'", item.Name)
		}
	}

	var prevSecrets map[string]string
	if existing != nil {
		prevSecrets, err = s.decryptAcpEnv(existing)
		if err != nil {
			return nil, http.StatusInternalServerError, fmt.Errorf("解密已有外部智能体环境变量失败: %w", err)
		}
	}

	plainEnv := make(map[string]string)
	secretEnv := make(map[string]string)
	secretKeySet := make(map[string]bool)

	for k, v := range dto.Env {
		key := strings.TrimSpace(k)
		if key == "" || strings.HasPrefix(key, "__HARNESS_ACP_") {
			continue
		}
		if isSensitiveMcpKey(key) {
			secretEnv[key] = v
			secretKeySet[key] = true
		} else {
			plainEnv[key] = v
		}
	}
	for _, k := range dto.PreserveSecretKey {
		key := strings.TrimSpace(k)
		if key == "" {
			continue
		}
		if _, alreadySet := secretEnv[key]; alreadySet {
			continue
		}
		if val, ok := prevSecrets[key]; ok {
			secretEnv[key] = val
			secretKeySet[key] = true
		}
	}

	var encEnv string
	if len(secretEnv) > 0 {
		raw, err := json.Marshal(secretEnv)
		if err != nil {
			return nil, http.StatusInternalServerError, err
		}
		encEnv, err = s.vault.Encrypt(string(raw))
		if err != nil {
			return nil, http.StatusInternalServerError, err
		}
	}
	secretKeys := make([]string, 0, len(secretKeySet))
	for k := range secretKeySet {
		secretKeys = append(secretKeys, k)
	}
	sort.Strings(secretKeys)

	args := make([]string, 0, len(dto.Args))
	for _, a := range dto.Args {
		a = strings.TrimSpace(a)
		if a != "" {
			args = append(args, a)
		}
	}

	mainEffort, err := normalizeAcpReasoningEffort(dto.MainReasoningEffort)
	if err != nil {
		return nil, http.StatusBadRequest, fmt.Errorf("主模型%w", err)
	}
	subEffort, err := normalizeAcpReasoningEffort(dto.SubagentReasoningEffort)
	if err != nil {
		return nil, http.StatusBadRequest, fmt.Errorf("Subagent 模型%w", err)
	}
	compactEffort, err := normalizeAcpReasoningEffort(dto.CompactionReasoningEffort)
	if err != nil {
		return nil, http.StatusBadRequest, fmt.Errorf("压缩上下文模型%w", err)
	}

	stored := &store.StoredAcpAgent{
		ID:                        id,
		Name:                      name,
		Command:                   cmd,
		Args:                      args,
		Env:                       plainEnv,
		SecretEnvKeys:             secretKeys,
		DefaultMode:               strings.TrimSpace(dto.DefaultMode),
		AuthMethodID:              strings.TrimSpace(dto.AuthMethodID),
		PassMcpServers:            dto.PassMcpServers,
		Enabled:                   dto.Enabled,
		MainModel:                 strings.TrimSpace(dto.MainModel),
		MainReasoningEffort:       mainEffort,
		SubagentModel:             strings.TrimSpace(dto.SubagentModel),
		SubagentReasoningEffort:   subEffort,
		CompactionModel:           strings.TrimSpace(dto.CompactionModel),
		CompactionReasoningEffort: compactEffort,
		EncryptedEnv:              encEnv,
	}
	saved, err := s.store.UpsertAcpAgent(ctx, stored)
	if err != nil {
		return nil, http.StatusInternalServerError, err
	}
	return saved, http.StatusOK, nil
}

func buildAcpTarget(workerID, labelSelector string) *v1.ComputeTarget {
	if wid := strings.TrimSpace(workerID); wid != "" {
		return &v1.ComputeTarget{Kind: &v1.ComputeTarget_WorkerId{WorkerId: wid}}
	}
	if sel := strings.TrimSpace(labelSelector); sel != "" {
		return &v1.ComputeTarget{Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: sel}}
	}
	return nil
}

func (s *ExecutionService) runAcpProbe(ctx context.Context, payload acpProbePayload, target *v1.ComputeTarget) (string, int, error) {
	raw, err := json.Marshal(payload)
	if err != nil {
		return "", http.StatusInternalServerError, err
	}
	probeCtx, cancel := context.WithTimeout(ctx, 60*time.Second)
	defer cancel()
	resp, err := s.hub.ExecuteWorkspaceAction(probeCtx, &v1.WorkspaceActionRequest{
		ActionId:        "acp_" + uuid.NewString()[:12],
		SessionId:       acpProbeSessionID,
		Kind:            v1.WorkspaceActionKind_WORKSPACE_ACTION_KIND_UNSPECIFIED,
		CheckpointTitle: string(raw),
	}, target, "")
	if err != nil {
		return "", http.StatusServiceUnavailable, fmt.Errorf("无法连接目标工作节点：%w", err)
	}
	if !resp.Ok {
		msg := strings.TrimSpace(resp.ErrorMessage)
		if strings.Contains(msg, "unspecified workspace action kind") {
			return "", http.StatusNotImplemented, errors.New("目标工作节点版本过旧，请升级工作端后再执行 ACP 检测或测试")
		}
		if msg == "" {
			msg = "工作节点执行 ACP 操作失败"
		}
		return "", http.StatusBadGateway, errors.New(msg)
	}
	return resp.GitMessage, http.StatusOK, nil
}

func (s *ExecutionService) detectAcpAgentsOnWorker(ctx context.Context, req acpRequest) (*acpDetectResult, int, error) {
	raw, status, err := s.runAcpProbe(ctx, acpProbePayload{Op: "detect"}, buildAcpTarget(req.WorkerID, req.LabelSelector))
	if err != nil {
		return nil, status, err
	}
	var res acpDetectResult
	if err := json.Unmarshal([]byte(raw), &res); err != nil {
		return nil, http.StatusBadGateway, fmt.Errorf("解析工作节点探测结果失败: %w", err)
	}
	if res.Agents == nil {
		res.Agents = []acpAgentDTO{}
	}
	if req.Save && len(res.Agents) > 0 {
		existing, err := s.store.ListAcpAgents(ctx)
		if err != nil {
			return nil, http.StatusInternalServerError, err
		}
		names := make(map[string]bool, len(existing))
		for _, item := range existing {
			names[strings.ToLower(item.Name)] = true
		}
		for _, cand := range res.Agents {
			if names[strings.ToLower(cand.Name)] {
				continue
			}
			cand.PassMcpServers = true
			cand.Enabled = true
			if _, _, err := s.upsertAcpAgent(ctx, cand); err == nil {
				res.Saved++
				names[strings.ToLower(cand.Name)] = true
			}
		}
	}
	return &res, http.StatusOK, nil
}

func (s *ExecutionService) testAcpAgentOnWorker(ctx context.Context, req acpRequest) (*acpTestResult, int, error) {
	var agent acpAgentDTO
	if req.Agent != nil {
		agent = *req.Agent
	}
	id := strings.TrimSpace(req.ID)
	if id == "" {
		id = strings.TrimSpace(agent.ID)
	}
	if id != "" {
		if existing, err := s.store.GetAcpAgent(ctx, id); err == nil {
			if req.Agent == nil {
				agent = acpAgentDTO{
					ID:             existing.ID,
					Name:           existing.Name,
					Command:        existing.Command,
					Args:           existing.Args,
					DefaultMode:    existing.DefaultMode,
					AuthMethodID:   existing.AuthMethodID,
					PassMcpServers: existing.PassMcpServers,
					Enabled:        existing.Enabled,
				}
			}
			decrypted, err := s.decryptAcpEnv(existing)
			if err != nil {
				return nil, http.StatusInternalServerError, fmt.Errorf("解密外部智能体环境变量失败: %w", err)
			}
			merged := make(map[string]string, len(decrypted)+len(agent.Env))
			if req.Agent == nil {
				for k, v := range decrypted {
					merged[k] = v
				}
			} else {
				for _, k := range agent.PreserveSecretKey {
					if val, ok := decrypted[k]; ok {
						merged[k] = val
					}
				}
				for k, v := range agent.Env {
					merged[k] = v
				}
			}
			agent.Env = merged
		}
	}
	if strings.TrimSpace(agent.Command) == "" {
		return nil, http.StatusBadRequest, errors.New("命令不能为空")
	}
	if strings.TrimSpace(agent.Name) == "" {
		agent.Name = "agent"
	}
	raw, status, err := s.runAcpProbe(ctx, acpProbePayload{Op: "test", Agent: &agent}, buildAcpTarget(req.WorkerID, req.LabelSelector))
	if err != nil {
		return nil, status, err
	}
	var res acpTestResult
	if err := json.Unmarshal([]byte(raw), &res); err != nil {
		return nil, http.StatusBadGateway, fmt.Errorf("解析工作节点测试结果失败: %w", err)
	}
	return &res, http.StatusOK, nil
}

func normalizeAcpReasoningEffort(raw string) (string, error) {
	v := strings.ToLower(strings.TrimSpace(raw))
	switch v {
	case "", "none", "minimal", "low", "medium", "high", "xhigh", "max":
		return v, nil
	default:
		return "", fmt.Errorf("不支持的思考强度: %s（可选 none / minimal / low / medium / high / xhigh / max，或留空）", raw)
	}
}

func (s *ExecutionService) resolveAcpAgents(ctx context.Context) ([]*v1.AcpAgentSpec, error) {
	items, err := s.store.ListAcpAgents(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]*v1.AcpAgentSpec, 0, len(items))
	for _, item := range items {
		if !item.Enabled || strings.TrimSpace(item.Command) == "" {
			continue
		}
		env, err := s.decryptAcpEnv(item)
		if err != nil {
			return nil, err
		}
		if item.DefaultMode != "" {
			env[acpMetaDefaultMode] = item.DefaultMode
		}
		if item.AuthMethodID != "" {
			env[acpMetaAuthMethodID] = item.AuthMethodID
		}
		if item.PassMcpServers {
			env[acpMetaPassMcpServers] = "true"
		} else {
			env[acpMetaPassMcpServers] = "false"
		}
		if item.MainModel != "" {
			env[acpMetaMainModel] = item.MainModel
		}
		if item.MainReasoningEffort != "" {
			env[acpMetaMainReasoningEffort] = item.MainReasoningEffort
		}
		if item.SubagentModel != "" {
			env[acpMetaSubagentModel] = item.SubagentModel
		}
		if item.SubagentReasoningEffort != "" {
			env[acpMetaSubagentReasoningEffort] = item.SubagentReasoningEffort
		}
		if item.CompactionModel != "" {
			env[acpMetaCompactionModel] = item.CompactionModel
		}
		if item.CompactionReasoningEffort != "" {
			env[acpMetaCompactionReasoningEffort] = item.CompactionReasoningEffort
		}
		out = append(out, &v1.AcpAgentSpec{
			Id:      item.ID,
			Name:    item.Name,
			Command: item.Command,
			Args:    append([]string(nil), item.Args...),
			Env:     env,
		})
	}
	return out, nil
}

// extractAcpAuditsFromCommit persists structured ACP audit records carried in ActivityEntry logs.
func persistAcpAuditsFromCommit(ctx context.Context, st store.Store, projectID string, commit *v1.TaskCommitBundle) {
	if commit == nil || len(commit.ActivityLogs) == 0 {
		return
	}
	for _, entry := range commit.ActivityLogs {
		if entry == nil || !strings.HasPrefix(entry.Detail, acpAuditActivityPrefix) {
			continue
		}
		raw := strings.TrimPrefix(entry.Detail, acpAuditActivityPrefix)
		var rec store.AcpAuditRecord
		if err := json.Unmarshal([]byte(raw), &rec); err != nil {
			continue
		}
		if rec.ID == "" {
			rec.ID = entry.Id
		}
		if rec.ID == "" {
			rec.ID = "acpaud_" + uuid.NewString()[:12]
		}
		if rec.ProjectID == "" {
			rec.ProjectID = projectID
		}
		if rec.SessionID == "" {
			rec.SessionID = commit.SessionId
		}
		if rec.RunID == "" {
			rec.RunID = commit.RunId
		}
		_ = st.AppendAcpAudit(ctx, &rec)
		// Replace internal JSON prefix with human-readable detail for the Activity tab.
		entry.Detail = formatAcpAuditDetail(&rec)
	}
}

func formatAcpAuditDetail(rec *store.AcpAuditRecord) string {
	parts := []string{
		fmt.Sprintf("会话 %s", rec.AcpSessionID),
		fmt.Sprintf("停止原因 %s", rec.StopReason),
		fmt.Sprintf("用时 %d 秒", rec.DurationMs/1000),
		fmt.Sprintf("工具调用 %d 次", rec.ToolCalls),
		fmt.Sprintf("改动文件 %d 个", len(rec.FilesChanged)),
	}
	if rec.Worktree != "" {
		parts = append(parts, fmt.Sprintf("工作树 %s", rec.Worktree))
	}
	if rec.Error != "" {
		parts = append(parts, fmt.Sprintf("错误：%s", rec.Error))
	}
	return strings.Join(parts, " · ")
}
