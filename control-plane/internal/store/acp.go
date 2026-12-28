package store

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"strings"
	"time"
)

type StoredAcpAgent struct {
	ID             string            `json:"id"`
	Name           string            `json:"name"`
	Command        string            `json:"command"`
	Args           []string          `json:"args"`
	Env            map[string]string `json:"env,omitempty"`
	SecretEnvKeys  []string          `json:"secret_env_keys,omitempty"`
	DefaultMode    string            `json:"default_mode,omitempty"`
	AuthMethodID   string            `json:"auth_method_id,omitempty"`
	PassMcpServers bool              `json:"pass_mcp_servers"`
	Enabled        bool              `json:"enabled"`
	EncryptedEnv   string            `json:"-"`
	UpdatedAtMs    int64             `json:"updated_at_ms"`
}

type AcpGlobalConfig struct {
	MainModel                 string `json:"main_model"`
	MainReasoningEffort       string `json:"main_reasoning_effort"`
	SubagentModel             string `json:"subagent_model"`
	SubagentReasoningEffort   string `json:"subagent_reasoning_effort"`
	CompactionModel           string `json:"compaction_model"`
	CompactionReasoningEffort string `json:"compaction_reasoning_effort"`
	UpdatedAtMs               int64  `json:"updated_at_ms,omitempty"`
}

const acpGlobalConfigMetaKey = "acp_global_config"

type AcpAuditRecord struct {
	ID           string   `json:"id"`
	ProjectID    string   `json:"project_id"`
	SessionID    string   `json:"session_id"`
	RunID        string   `json:"run_id"`
	Agent        string   `json:"agent"`
	AcpSessionID string   `json:"acp_session_id"`
	StartedAtMs  int64    `json:"started_at_ms"`
	DurationMs   int64    `json:"duration_ms"`
	ToolCalls    int      `json:"tool_calls"`
	FilesChanged []string `json:"files_changed"`
	StopReason   string   `json:"stop_reason"`
	Error        string   `json:"error,omitempty"`
	Worktree     string   `json:"worktree,omitempty"`
}

func (s *SQLiteStore) ListAcpAgents(ctx context.Context) ([]*StoredAcpAgent, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT id, config_json, encrypted_env, updated_at_ms FROM acp_agents ORDER BY lower(name), id`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*StoredAcpAgent
	for rows.Next() {
		var id, cfgJSON, encEnv string
		var updated int64
		if err := rows.Scan(&id, &cfgJSON, &encEnv, &updated); err != nil {
			return nil, err
		}
		var item StoredAcpAgent
		if err := json.Unmarshal([]byte(cfgJSON), &item); err != nil {
			return nil, err
		}
		item.ID = id
		item.EncryptedEnv = encEnv
		item.UpdatedAtMs = updated
		if item.Args == nil {
			item.Args = []string{}
		}
		out = append(out, &item)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) GetAcpAgent(ctx context.Context, id string) (*StoredAcpAgent, error) {
	var cfgJSON, encEnv string
	var updated int64
	err := s.db.QueryRowContext(ctx, `SELECT config_json, encrypted_env, updated_at_ms FROM acp_agents WHERE id=?`, id).
		Scan(&cfgJSON, &encEnv, &updated)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var item StoredAcpAgent
	if err := json.Unmarshal([]byte(cfgJSON), &item); err != nil {
		return nil, err
	}
	item.ID = id
	item.EncryptedEnv = encEnv
	item.UpdatedAtMs = updated
	if item.Args == nil {
		item.Args = []string{}
	}
	return &item, nil
}

func (s *SQLiteStore) UpsertAcpAgent(ctx context.Context, item *StoredAcpAgent) (*StoredAcpAgent, error) {
	if item == nil {
		return nil, errors.New("acp agent is required")
	}
	now := time.Now().UnixMilli()
	cp := *item
	cp.UpdatedAtMs = now
	if cp.Args == nil {
		cp.Args = []string{}
	}
	raw, err := json.Marshal(cp)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx, `
INSERT INTO acp_agents (id, name, config_json, encrypted_env, updated_at_ms)
VALUES (?, ?, ?, ?, ?)
ON CONFLICT(id) DO UPDATE SET
  name=excluded.name,
  config_json=excluded.config_json,
  encrypted_env=excluded.encrypted_env,
  updated_at_ms=excluded.updated_at_ms`,
		cp.ID, cp.Name, string(raw), cp.EncryptedEnv, now)
	if err != nil {
		return nil, err
	}
	return &cp, nil
}

func (s *SQLiteStore) DeleteAcpAgent(ctx context.Context, id string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM acp_agents WHERE id=?`, id)
	return err
}

func (s *SQLiteStore) GetAcpGlobalConfig(ctx context.Context) (*AcpGlobalConfig, error) {
	raw, err := s.GetMeta(ctx, acpGlobalConfigMetaKey)
	if errors.Is(err, ErrNotFound) || strings.TrimSpace(raw) == "" {
		return &AcpGlobalConfig{}, nil
	}
	if err != nil {
		return nil, err
	}
	var cfg AcpGlobalConfig
	if err := json.Unmarshal([]byte(raw), &cfg); err != nil {
		return nil, err
	}
	return &cfg, nil
}

func (s *SQLiteStore) SaveAcpGlobalConfig(ctx context.Context, cfg *AcpGlobalConfig) (*AcpGlobalConfig, error) {
	var cp AcpGlobalConfig
	if cfg != nil {
		cp = *cfg
	}
	cp.MainModel = strings.TrimSpace(cp.MainModel)
	cp.MainReasoningEffort = strings.TrimSpace(cp.MainReasoningEffort)
	cp.SubagentModel = strings.TrimSpace(cp.SubagentModel)
	cp.SubagentReasoningEffort = strings.TrimSpace(cp.SubagentReasoningEffort)
	cp.CompactionModel = strings.TrimSpace(cp.CompactionModel)
	cp.CompactionReasoningEffort = strings.TrimSpace(cp.CompactionReasoningEffort)
	cp.UpdatedAtMs = time.Now().UnixMilli()
	raw, err := json.Marshal(cp)
	if err != nil {
		return nil, err
	}
	if err := s.SetMeta(ctx, acpGlobalConfigMetaKey, string(raw)); err != nil {
		return nil, err
	}
	return &cp, nil
}

func (s *SQLiteStore) AppendAcpAudit(ctx context.Context, rec *AcpAuditRecord) error {
	if rec == nil || strings.TrimSpace(rec.ID) == "" {
		return nil
	}
	files := rec.FilesChanged
	if files == nil {
		files = []string{}
	}
	filesJSON, err := json.Marshal(files)
	if err != nil {
		return err
	}
	now := time.Now().UnixMilli()
	_, err = s.db.ExecContext(ctx, `
INSERT OR REPLACE INTO acp_audit
  (id, project_id, session_id, run_id, agent, acp_session_id, started_at_ms, duration_ms, tool_calls, files_changed_json, stop_reason, error, worktree, created_at_ms)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		rec.ID, rec.ProjectID, rec.SessionID, rec.RunID, rec.Agent, rec.AcpSessionID,
		rec.StartedAtMs, rec.DurationMs, rec.ToolCalls, string(filesJSON),
		rec.StopReason, rec.Error, rec.Worktree, now)
	return err
}

func (s *SQLiteStore) ListAcpAudit(ctx context.Context, projectID, sessionID string, limit int) ([]*AcpAuditRecord, error) {
	if limit <= 0 || limit > 200 {
		limit = 200
	}
	var (
		rows *sql.Rows
		err  error
	)
	switch {
	case strings.TrimSpace(sessionID) != "":
		rows, err = s.db.QueryContext(ctx, `
SELECT id, project_id, session_id, run_id, agent, acp_session_id, started_at_ms, duration_ms, tool_calls, files_changed_json, stop_reason, error, worktree
FROM acp_audit WHERE session_id=? ORDER BY started_at_ms DESC, created_at_ms DESC LIMIT ?`, sessionID, limit)
	case strings.TrimSpace(projectID) != "":
		rows, err = s.db.QueryContext(ctx, `
SELECT id, project_id, session_id, run_id, agent, acp_session_id, started_at_ms, duration_ms, tool_calls, files_changed_json, stop_reason, error, worktree
FROM acp_audit WHERE project_id=? ORDER BY started_at_ms DESC, created_at_ms DESC LIMIT ?`, projectID, limit)
	default:
		rows, err = s.db.QueryContext(ctx, `
SELECT id, project_id, session_id, run_id, agent, acp_session_id, started_at_ms, duration_ms, tool_calls, files_changed_json, stop_reason, error, worktree
FROM acp_audit ORDER BY started_at_ms DESC, created_at_ms DESC LIMIT ?`, limit)
	}
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*AcpAuditRecord
	for rows.Next() {
		var rec AcpAuditRecord
		var filesJSON string
		if err := rows.Scan(
			&rec.ID, &rec.ProjectID, &rec.SessionID, &rec.RunID, &rec.Agent, &rec.AcpSessionID,
			&rec.StartedAtMs, &rec.DurationMs, &rec.ToolCalls, &filesJSON,
			&rec.StopReason, &rec.Error, &rec.Worktree,
		); err != nil {
			return nil, err
		}
		_ = json.Unmarshal([]byte(filesJSON), &rec.FilesChanged)
		if rec.FilesChanged == nil {
			rec.FilesChanged = []string{}
		}
		out = append(out, &rec)
	}
	return out, rows.Err()
}
