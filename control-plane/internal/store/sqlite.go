package store

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/encoding/protojson"
	"google.golang.org/protobuf/proto"
	_ "modernc.org/sqlite"
)

var (
	ErrArtifactExists     = errors.New("artifact id already in use")
	ErrInvalidArtifact    = errors.New("产物未上传、已过期或元数据不匹配")
	ErrNotFound           = errors.New("record not found")
	ErrMemoryConflict     = errors.New("memory version conflict")
	ErrSkillScopeConflict = errors.New("skill belongs to another project or scope")

	pjsonMarshal   = protojson.MarshalOptions{UseProtoNames: true}
	pjsonUnmarshal = protojson.UnmarshalOptions{DiscardUnknown: true}
)

type SQLiteStore struct {
	db     *sql.DB
	readDB *sql.DB
	dbPath string
}

func OpenSQLite(dbPath string) (*SQLiteStore, error) {
	if err := os.MkdirAll(filepath.Dir(dbPath), 0o700); err != nil {
		return nil, fmt.Errorf("create sqlite dir: %w", err)
	}
	dsn := fmt.Sprintf("file:%s?_txlock=immediate&_pragma=busy_timeout(5000)&_pragma=journal_mode(WAL)&_pragma=foreign_keys(ON)", dbPath)
	db, err := sql.Open("sqlite", dsn)
	if err != nil {
		return nil, fmt.Errorf("open sqlite: %w", err)
	}
	db.SetMaxOpenConns(1) // Serializes writers cleanly under WAL without SQLITE_BUSY

	readDB := db
	if dbPath != "" && !strings.HasPrefix(dbPath, ":memory:") {
		readDSN := fmt.Sprintf("file:%s?_pragma=busy_timeout(5000)&_pragma=query_only(ON)&_pragma=foreign_keys(ON)", dbPath)
		rdb, err := sql.Open("sqlite", readDSN)
		if err == nil {
			rdb.SetMaxOpenConns(4)
			readDB = rdb
		}
	}

	s := &SQLiteStore{
		db:     db,
		readDB: readDB,
		dbPath: dbPath,
	}
	if err := s.migrate(context.Background()); err != nil {
		_ = s.Close()
		return nil, err
	}
	if err := s.seedDefaults(context.Background()); err != nil {
		_ = s.Close()
		return nil, err
	}
	return s, nil
}

func (s *SQLiteStore) Close() error {
	var rerr error
	if s.readDB != nil && s.readDB != s.db {
		rerr = s.readDB.Close()
	}
	werr := s.db.Close()
	if werr != nil {
		return werr
	}
	return rerr
}

func (s *SQLiteStore) migrate(ctx context.Context) error {
	schema := `
CREATE TABLE IF NOT EXISTS projects (
	id TEXT PRIMARY KEY,
	proto_json TEXT NOT NULL,
	encrypted_git_secret TEXT NOT NULL DEFAULT '',
	updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workflows (
 project TEXT NOT NULL, kind TEXT NOT NULL, id TEXT NOT NULL, data TEXT NOT NULL,
 PRIMARY KEY(project,kind,id)
);
CREATE TRIGGER IF NOT EXISTS delete_project_workflows AFTER DELETE ON projects
BEGIN DELETE FROM workflows WHERE project=OLD.id; END;
UPDATE workflows SET data=json_set(data,'$.status','failed','$.error','控制端重启，运行中断')
 WHERE kind='run' AND json_extract(data,'$.status')='running';

CREATE TABLE IF NOT EXISTS project_schedules (
 project_id TEXT PRIMARY KEY, data BLOB NOT NULL, active INTEGER NOT NULL DEFAULT 0
);
CREATE TRIGGER IF NOT EXISTS delete_project_schedule AFTER DELETE ON projects
BEGIN DELETE FROM project_schedules WHERE project_id=OLD.id; END;

CREATE TABLE IF NOT EXISTS project_boards (
 project_id TEXT PRIMARY KEY,
 data BLOB NOT NULL,
 active INTEGER NOT NULL DEFAULT 0
);
CREATE TRIGGER IF NOT EXISTS delete_project_board AFTER DELETE ON projects
BEGIN DELETE FROM project_boards WHERE project_id=OLD.id; END;

CREATE TABLE IF NOT EXISTS acp_agents (
	id TEXT PRIMARY KEY,
	name TEXT NOT NULL UNIQUE,
	config_json TEXT NOT NULL,
	encrypted_env TEXT NOT NULL DEFAULT '',
	updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS acp_audit (
	id TEXT PRIMARY KEY,
	project_id TEXT NOT NULL,
	session_id TEXT NOT NULL,
	run_id TEXT NOT NULL,
	agent TEXT NOT NULL,
	acp_session_id TEXT NOT NULL,
	started_at_ms INTEGER NOT NULL,
	duration_ms INTEGER NOT NULL,
	tool_calls INTEGER NOT NULL,
	files_changed_json TEXT NOT NULL DEFAULT '[]',
	stop_reason TEXT NOT NULL,
	error TEXT NOT NULL DEFAULT '',
	worktree TEXT NOT NULL DEFAULT '',
	created_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_acp_audit_project ON acp_audit(project_id, started_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_acp_audit_session ON acp_audit(session_id, started_at_ms DESC);

CREATE TABLE IF NOT EXISTS sessions (
	id TEXT PRIMARY KEY,
	project_id TEXT NOT NULL,
	detail_json TEXT NOT NULL,
	warm_worker_id TEXT NOT NULL DEFAULT '',
	warm_expires_at_ms INTEGER NOT NULL DEFAULT 0,
	updated_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sessions_project ON sessions(project_id, updated_at_ms DESC);

CREATE TABLE IF NOT EXISTS workspace_generations (
 session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
 generation INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS client_positions (
    user_key TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    opened_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS client_session_preferences (
    user_key TEXT NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    model_profile_id TEXT NOT NULL,
    reasoning_effort TEXT NOT NULL,
    priority INTEGER NOT NULL DEFAULT 0,
    permission_mode TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (session_id, user_key)
);

-- A missing patch alone cannot distinguish an uninitialized session from a
-- confirmed clean capture. Keep that distinction across restarts and compaction.
CREATE TABLE IF NOT EXISTS session_git_captures (
	session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
	run_id TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS model_profiles (
	id TEXT PRIMARY KEY,
	proto_json TEXT NOT NULL,
	encrypted_api_key TEXT NOT NULL DEFAULT '',
	is_default INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS app_meta (
	key TEXT PRIMARY KEY,
	value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chatgpt_oauth (
	profile_id TEXT PRIMARY KEY,
	encrypted_credential TEXT NOT NULL DEFAULT '',
	encrypted_registration TEXT NOT NULL DEFAULT '',
	updated_at_ms INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS github_app_config (
	id TEXT PRIMARY KEY,
	app_id TEXT NOT NULL DEFAULT '',
	app_slug TEXT NOT NULL DEFAULT '',
	encrypted_private_key TEXT NOT NULL DEFAULT '',
	installation_id TEXT NOT NULL DEFAULT '',
	account_login TEXT NOT NULL DEFAULT '',
	repository_selection TEXT NOT NULL DEFAULT '',
	repositories_json TEXT NOT NULL DEFAULT '[]',
	updated_at_ms INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS memories (
	project_id TEXT NOT NULL,
	slug TEXT NOT NULL,
	version INTEGER NOT NULL,
	proto_json TEXT NOT NULL,
	updated_at_ms INTEGER NOT NULL,
	PRIMARY KEY (project_id, slug)
);

CREATE TABLE IF NOT EXISTS memory_consolidation_state (
	project_id TEXT PRIMARY KEY,
	last_consolidated_at_ms INTEGER NOT NULL DEFAULT 0,
	writes_since_last_consolidation INTEGER NOT NULL DEFAULT 0,
	backup_json TEXT NOT NULL DEFAULT '',
	backup_at_ms INTEGER NOT NULL DEFAULT 0,
	next_version INTEGER NOT NULL DEFAULT 0,
	post_consolidation_json TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS skills (
	id TEXT PRIMARY KEY,
	project_id TEXT NOT NULL DEFAULT '',
	scope TEXT NOT NULL DEFAULT 'global',
	proto_blob BLOB NOT NULL
);

CREATE TABLE IF NOT EXISTS mcp_servers (
	id TEXT PRIMARY KEY,
	proto_json TEXT NOT NULL,
	encrypted_secrets TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS session_grants (
	id TEXT PRIMARY KEY,
	session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
	kind INTEGER NOT NULL,
	value TEXT NOT NULL,
	agent_scope TEXT NOT NULL DEFAULT '',
	created_at_ms INTEGER NOT NULL,
	UNIQUE(session_id, kind, value, agent_scope)
);
CREATE INDEX IF NOT EXISTS idx_session_grants_session ON session_grants(session_id, created_at_ms ASC);

CREATE TABLE IF NOT EXISTS runs (
	id TEXT PRIMARY KEY,
	session_id TEXT NOT NULL,
	project_id TEXT NOT NULL,
	worker_id TEXT NOT NULL DEFAULT '',
	status INTEGER NOT NULL,
	error_message TEXT NOT NULL DEFAULT '',
	started_at_ms INTEGER NOT NULL,
	finished_at_ms INTEGER NOT NULL DEFAULT 0,
	latest_seq INTEGER NOT NULL DEFAULT 0,
	webhook_url TEXT NOT NULL DEFAULT '',
	pause_reason INTEGER NOT NULL DEFAULT 0,
	pause_detail TEXT NOT NULL DEFAULT '',
	goal_unverified_reason TEXT NOT NULL DEFAULT '',
	client_request_id TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_runs_session ON runs(session_id, started_at_ms DESC);

CREATE TABLE IF NOT EXISTS run_workspaces (
 run_id TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
 project_id TEXT NOT NULL,
 repository_id TEXT NOT NULL,
 generation INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS run_commits (
    run_id TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    version INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS waiting_turns (
	position INTEGER PRIMARY KEY,
	session_id TEXT NOT NULL REFERENCES sessions(id),
	run_id TEXT NOT NULL UNIQUE REFERENCES runs(id),
	input_json TEXT NOT NULL,
	encrypted_options TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS waiting_turns_fifo ON waiting_turns(session_id, position);

CREATE TABLE IF NOT EXISTS background_tasks (
 session_id TEXT NOT NULL, id TEXT NOT NULL, run_id TEXT NOT NULL, data BLOB NOT NULL,
 PRIMARY KEY(session_id,id)
);
CREATE TABLE IF NOT EXISTS wake_options(run_id TEXT PRIMARY KEY, options TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS run_events (
	run_id TEXT NOT NULL,
	seq INTEGER NOT NULL,
	proto_blob BLOB NOT NULL,
	created_at_ms INTEGER NOT NULL,
	PRIMARY KEY (run_id, seq)
);

CREATE TABLE IF NOT EXISTS pending_interrupts (
	interrupt_id TEXT PRIMARY KEY,
	run_id TEXT NOT NULL,
	session_id TEXT NOT NULL,
	proto_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_interrupts_session ON pending_interrupts(session_id);

CREATE TABLE IF NOT EXISTS interrupt_outbox (
    interrupt_id TEXT PRIMARY KEY REFERENCES pending_interrupts(interrupt_id) ON DELETE CASCADE,
    resolution BLOB NOT NULL
);

CREATE TABLE IF NOT EXISTS artifact_limits (
    run_id TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    max_bytes INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS artifacts (
	id TEXT PRIMARY KEY,
	run_id TEXT NOT NULL,
	proto_json TEXT NOT NULL,
	storage_path TEXT NOT NULL,
	expires_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_artifacts_expires ON artifacts(expires_at_ms);
CREATE TABLE IF NOT EXISTS committed_artifacts (
    artifact_id TEXT PRIMARY KEY REFERENCES artifacts(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_committed_artifacts_run ON committed_artifacts(run_id);
CREATE TABLE IF NOT EXISTS session_artifact_refs (
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    artifact_id TEXT NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
    copied_at_ms INTEGER NOT NULL,
    PRIMARY KEY (session_id, artifact_id)
);
CREATE INDEX IF NOT EXISTS idx_session_artifact_refs_session ON session_artifact_refs(session_id);

CREATE TABLE IF NOT EXISTS ssh_hosts (
	id TEXT PRIMARY KEY,
	proto_json TEXT NOT NULL,
	encrypted_private_key TEXT NOT NULL DEFAULT '',
	encrypted_password TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS k8s_clusters (
	id TEXT PRIMARY KEY,
	proto_json TEXT NOT NULL,
	encrypted_kubeconfig TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS env_templates (
	id TEXT PRIMARY KEY,
	cluster_id TEXT NOT NULL DEFAULT '',
	proto_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS session_checkpoints (
	id TEXT PRIMARY KEY,
	session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
	run_id TEXT NOT NULL DEFAULT '',
	seq INTEGER NOT NULL,
	kind INTEGER NOT NULL,
	created_at_ms INTEGER NOT NULL,
	proto_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_session_checkpoints_session ON session_checkpoints(session_id, seq ASC);

CREATE TABLE IF NOT EXISTS checkpoint_blobs (
	sha256 TEXT PRIMARY KEY,
	content BLOB NOT NULL,
	size_bytes INTEGER NOT NULL,
	created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS checkpoint_blob_refs (
	checkpoint_id TEXT NOT NULL REFERENCES session_checkpoints(id) ON DELETE CASCADE,
	sha256 TEXT NOT NULL,
	PRIMARY KEY (checkpoint_id, sha256)
);
CREATE INDEX IF NOT EXISTS idx_checkpoint_blob_refs_sha256 ON checkpoint_blob_refs(sha256);
`
	if _, err := s.db.ExecContext(ctx, schema); err != nil {
		return err
	}
	for _, alter := range []string{
		`ALTER TABLE model_profiles ADD COLUMN encrypted_billing TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE client_session_preferences ADD COLUMN priority INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE runs ADD COLUMN pause_reason INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE runs ADD COLUMN pause_detail TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE runs ADD COLUMN goal_unverified_reason TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE runs ADD COLUMN client_request_id TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE mcp_servers ADD COLUMN encrypted_secrets TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE memory_consolidation_state ADD COLUMN next_version INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE memory_consolidation_state ADD COLUMN post_consolidation_json TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE sessions ADD COLUMN goal_version INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE runs ADD COLUMN goal_version INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE runs ADD COLUMN encrypted_options TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE runs ADD COLUMN dispatched INTEGER NOT NULL DEFAULT 0`,
		`ALTER TABLE waiting_turns ADD COLUMN policy_sync_json TEXT NOT NULL DEFAULT ''`,
		`ALTER TABLE sessions ADD COLUMN summary_json TEXT NOT NULL DEFAULT ''`,
	} {
		if _, err := s.db.ExecContext(ctx, alter); err != nil && !strings.Contains(err.Error(), "duplicate column name") {
			return fmt.Errorf("migrate runs: %w", err)
		}
	}
	if _, err := s.db.ExecContext(ctx, `CREATE UNIQUE INDEX IF NOT EXISTS idx_runs_session_client_req ON runs(session_id, client_request_id) WHERE client_request_id != ''`); err != nil {
		return fmt.Errorf("migrate runs client_request_id index: %w", err)
	}
	if err := s.purgePersistedStreamDeltas(ctx); err != nil {
		return fmt.Errorf("purge stream deltas: %w", err)
	}
	if err := s.backfillCheckpointBlobRefs(ctx); err != nil {
		return fmt.Errorf("backfill checkpoint blob refs: %w", err)
	}
	if err := s.backfillSessionSummaryJSON(ctx); err != nil {
		return fmt.Errorf("backfill session summary json: %w", err)
	}
	if err := s.migrateSandboxAllowNetworkDefault(ctx); err != nil {
		return fmt.Errorf("migrate sandbox allow_network default: %w", err)
	}
	return nil
}

const (
	checkpointBlobRefsMetaKey         = "migration.checkpoint_blob_refs_v1"
	sessionSummaryJSONMetaKey         = "migration.session_summary_json_v1"
	sandboxAllowNetworkDefaultMetaKey = "migration.sandbox_allow_network_default_v1"
)

func (s *SQLiteStore) migrateSandboxAllowNetworkDefault(ctx context.Context) error {
	var done string
	err := s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, sandboxAllowNetworkDefaultMetaKey).Scan(&done)
	if err == nil {
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	rows, err := tx.QueryContext(ctx, `SELECT id, proto_json FROM projects`)
	if err != nil {
		return err
	}
	type projRow struct {
		id  string
		raw string
	}
	var all []projRow
	for rows.Next() {
		var r projRow
		if err := rows.Scan(&r.id, &r.raw); err != nil {
			rows.Close()
			return err
		}
		all = append(all, r)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return err
	}
	rows.Close()
	for _, r := range all {
		var proj v1.Project
		if err := pjsonUnmarshal.Unmarshal([]byte(r.raw), &proj); err != nil {
			continue
		}
		sb := proj.GetDefaultPolicy().GetSandbox()
		if sb == nil || !sb.Enabled || sb.AllowNetwork {
			continue
		}
		sb.AllowNetwork = true
		updatedJSON, err := marshalJSON(&proj)
		if err != nil {
			return err
		}
		if _, err := tx.ExecContext(ctx, `UPDATE projects SET proto_json = ? WHERE id = ?`, updatedJSON, r.id); err != nil {
			return err
		}
	}
	if _, err := tx.ExecContext(ctx, `INSERT OR REPLACE INTO app_meta(key, value) VALUES(?, '1')`, sandboxAllowNetworkDefaultMetaKey); err != nil {
		return err
	}
	return tx.Commit()
}

func (s *SQLiteStore) backfillCheckpointBlobRefs(ctx context.Context) error {
	var done string
	err := s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, checkpointBlobRefsMetaKey).Scan(&done)
	if err == nil {
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	rows, err := tx.QueryContext(ctx, `SELECT id, proto_json FROM session_checkpoints`)
	if err != nil {
		return err
	}
	type cpRow struct {
		id  string
		raw string
	}
	var all []cpRow
	for rows.Next() {
		var r cpRow
		if err := rows.Scan(&r.id, &r.raw); err != nil {
			rows.Close()
			return err
		}
		all = append(all, r)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return err
	}
	rows.Close()
	for _, r := range all {
		var cp v1.CheckpointRecord
		if err := pjsonUnmarshal.Unmarshal([]byte(r.raw), &cp); err != nil {
			continue
		}
		if cp.Id == "" {
			cp.Id = r.id
		}
		if err := syncCheckpointBlobRefsTx(ctx, tx, &cp); err != nil {
			return err
		}
	}
	if _, err := tx.ExecContext(ctx, `INSERT OR REPLACE INTO app_meta(key, value) VALUES(?, '1')`, checkpointBlobRefsMetaKey); err != nil {
		return err
	}
	return tx.Commit()
}

func (s *SQLiteStore) backfillSessionSummaryJSON(ctx context.Context) error {
	var done string
	err := s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, sessionSummaryJSONMetaKey).Scan(&done)
	if err == nil {
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	rows, err := tx.QueryContext(ctx, `SELECT id, detail_json FROM sessions WHERE summary_json = ''`)
	if err != nil {
		return err
	}
	type sessRow struct {
		id  string
		raw string
	}
	var all []sessRow
	for rows.Next() {
		var r sessRow
		if err := rows.Scan(&r.id, &r.raw); err != nil {
			rows.Close()
			return err
		}
		all = append(all, r)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return err
	}
	rows.Close()
	for _, r := range all {
		var d v1.SessionDetail
		if err := pjsonUnmarshal.Unmarshal([]byte(r.raw), &d); err != nil {
			continue
		}
		sumRaw, err := marshalSessionSummaryJSON(&d)
		if err != nil || sumRaw == "" {
			continue
		}
		if _, err := tx.ExecContext(ctx, `UPDATE sessions SET summary_json = ? WHERE id = ?`, sumRaw, r.id); err != nil {
			return err
		}
	}
	if _, err := tx.ExecContext(ctx, `INSERT OR REPLACE INTO app_meta(key, value) VALUES(?, '1')`, sessionSummaryJSONMetaKey); err != nil {
		return err
	}
	return tx.Commit()
}

func marshalSessionSummaryJSON(detail *v1.SessionDetail) (string, error) {
	if detail == nil || detail.Summary == nil {
		return "", nil
	}
	sum := proto.Clone(detail.Summary).(*v1.SessionSummary)
	sum.MessageCount = int32(len(detail.Messages))
	return marshalJSON(sum)
}

const purgeStreamDeltasMetaKey = "migration.purge_stream_deltas_v1"

// purgePersistedStreamDeltas removes historical ephemeral StreamDelta rows from
// run_events once per database so existing SQLite files reclaim space without
// dropping durable run events.
func (s *SQLiteStore) purgePersistedStreamDeltas(ctx context.Context) error {
	var done string
	err := s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, purgeStreamDeltasMetaKey).Scan(&done)
	if err == nil {
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}

	type eventKey struct {
		runID string
		seq   uint64
	}
	const batchSize = 2000
	var (
		lastRunID    string
		lastSeq      uint64
		hasCursor    bool
		totalDeleted int64
	)
	for {
		var (
			rows *sql.Rows
			qerr error
		)
		if !hasCursor {
			rows, qerr = s.db.QueryContext(ctx,
				`SELECT run_id, seq, proto_blob FROM run_events ORDER BY run_id ASC, seq ASC LIMIT ?`,
				batchSize,
			)
		} else {
			rows, qerr = s.db.QueryContext(ctx,
				`SELECT run_id, seq, proto_blob FROM run_events WHERE (run_id > ?) OR (run_id = ? AND seq > ?) ORDER BY run_id ASC, seq ASC LIMIT ?`,
				lastRunID, lastRunID, lastSeq, batchSize,
			)
		}
		if qerr != nil {
			return qerr
		}
		var (
			scanned  int
			toDelete []eventKey
		)
		for rows.Next() {
			var (
				runID string
				seq   uint64
				blob  []byte
			)
			if err := rows.Scan(&runID, &seq, &blob); err != nil {
				rows.Close()
				return err
			}
			scanned++
			lastRunID, lastSeq, hasCursor = runID, seq, true
			var ev v1.RunEvent
			if err := proto.Unmarshal(blob, &ev); err == nil {
				if _, isDelta := ev.Payload.(*v1.RunEvent_StreamDelta); isDelta {
					toDelete = append(toDelete, eventKey{runID: runID, seq: seq})
				}
			}
		}
		if err := rows.Err(); err != nil {
			rows.Close()
			return err
		}
		rows.Close()

		if len(toDelete) > 0 {
			tx, err := s.db.BeginTx(ctx, nil)
			if err != nil {
				return err
			}
			stmt, err := tx.PrepareContext(ctx, `DELETE FROM run_events WHERE run_id = ? AND seq = ?`)
			if err != nil {
				tx.Rollback()
				return err
			}
			for _, k := range toDelete {
				if _, err := stmt.ExecContext(ctx, k.runID, k.seq); err != nil {
					stmt.Close()
					tx.Rollback()
					return err
				}
			}
			stmt.Close()
			if err := tx.Commit(); err != nil {
				return err
			}
			totalDeleted += int64(len(toDelete))
		}
		if scanned < batchSize {
			break
		}
	}

	if _, err := s.db.ExecContext(ctx,
		`INSERT INTO app_meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value`,
		purgeStreamDeltasMetaKey, fmt.Sprintf("deleted=%d at=%d", totalDeleted, time.Now().UnixMilli()),
	); err != nil {
		return err
	}
	if totalDeleted > 0 {
		// Reclaim freed pages on disk; ignore non-fatal errors (e.g. tight disk).
		_, _ = s.db.ExecContext(ctx, `VACUUM`)
		_, _ = s.db.ExecContext(ctx, `PRAGMA wal_checkpoint(TRUNCATE)`)
	}
	return nil
}

func (s *SQLiteStore) seedDefaults(ctx context.Context) error {
	now := time.Now().UnixMilli()
	var count int
	if err := s.db.QueryRowContext(ctx, `SELECT COUNT(*) FROM projects`).Scan(&count); err != nil {
		return err
	}
	if count == 0 {
		defProj := &v1.Project{
			Id:              "default",
			TenantId:        "default",
			Name:            "默认项目",
			CreatedAtUnixMs: now,
			UpdatedAtUnixMs: now,
			DefaultPolicy: &v1.ExecutionPolicy{
				PermissionMode:      v1.PermissionMode_PERMISSION_MODE_ASK,
				MaxRounds:           40,
				InterruptTimeoutSec: 1800,
				MaxArtifactBytes:    DefaultArtifactLimit,
				CheckpointsEnabled:  true,
				Sandbox: &v1.SandboxPolicy{
					Enabled:      true,
					AllowNetwork: true,
				},
			},
		}
		empty := ""
		if _, err := s.UpsertProject(ctx, defProj, &empty); err != nil {
			return err
		}
	}

	var profCount int
	if err := s.db.QueryRowContext(ctx, `SELECT COUNT(*) FROM model_profiles`).Scan(&profCount); err != nil {
		return err
	}
	if profCount == 0 {
		presets := []*v1.ModelProfile{
			{
				Id:        "deepseek-chat",
				Name:      "DeepSeek Chat",
				Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
				BaseUrl:   "https://api.deepseek.com/v1",
				Model:     "deepseek-chat",
				Stream:    true,
				IsDefault: true,
			},
			{
				Id:      "openai-responses",
				Name:    "OpenAI GPT-4.1 (Responses)",
				Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
				BaseUrl: "https://api.openai.com/v1",
				Model:   "gpt-4.1",
				Stream:  true,
			},
			{
				Id:      "claude-sonnet",
				Name:    "Anthropic Claude Sonnet",
				Kind:    v1.ProviderKind_PROVIDER_KIND_ANTHROPIC,
				BaseUrl: "https://api.anthropic.com",
				Model:   "claude-sonnet-4-5",
				Stream:  true,
			},
		}
		for _, p := range presets {
			if _, err := s.UpsertModelProfile(ctx, p, nil); err != nil {
				return err
			}
		}
	}
	return nil
}

func marshalJSON(m proto.Message) (string, error) {
	b, err := pjsonMarshal.Marshal(m)
	return string(b), err
}

// --- Projects ---

var ErrInvalidProjectField = errors.New("invalid project update field")

func (s *SQLiteStore) UpsertProject(ctx context.Context, p *v1.Project, encryptedGitSecret *string, updateFields ...string) (*v1.Project, error) {
	now := time.Now().UnixMilli()
	clone := proto.Clone(p).(*v1.Project)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	if clone.TenantId == "" {
		clone.TenantId = "default"
	}
	if clone.CreatedAtUnixMs == 0 {
		clone.CreatedAtUnixMs = now
	}
	clone.UpdatedAtUnixMs = now

	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	var current v1.Project
	var secret, stored string
	err = tx.QueryRowContext(ctx, "SELECT proto_json, encrypted_git_secret FROM projects WHERE id = ?", clone.Id).Scan(&stored, &secret)
	if err == nil {
		if err := pjsonUnmarshal.Unmarshal([]byte(stored), &current); err != nil {
			return nil, err
		}
		clone.CreatedAtUnixMs = current.CreatedAtUnixMs
		// Older workspace editors omit these fields entirely. Clearing them
		// intentionally requires update_fields or an explicit empty selection.
		if len(updateFields) == 0 {
			if clone.DefaultPolicy == nil {
				clone.DefaultPolicy = current.DefaultPolicy
			}
			if clone.DefaultSkillIds == nil {
				clone.DefaultSkillIds = current.DefaultSkillIds
			}
			if !clone.UseDefaultMcpIds && len(clone.DefaultMcpIds) == 0 {
				clone.UseDefaultMcpIds, clone.DefaultMcpIds = current.UseDefaultMcpIds, current.DefaultMcpIds
			}
		}
	} else if !errors.Is(err, sql.ErrNoRows) {
		return nil, err
	} else if len(updateFields) > 0 && p.Id != "" {
		return nil, ErrNotFound
	}
	previousRepo := current.DefaultRepoUrl
	if len(updateFields) > 0 {
		if p.Id == "" {
			current.Id, current.TenantId, current.CreatedAtUnixMs = clone.Id, clone.TenantId, now
		}
		for _, field := range updateFields {
			switch field {
			case "name":
				current.Name = clone.Name
			case "default_repo_url":
				current.DefaultRepoUrl = clone.DefaultRepoUrl
			case "default_branch":
				current.DefaultBranch = clone.DefaultBranch
			case "git_username":
				current.GitUsername = clone.GitUsername
			case "default_model_profile_id":
				current.DefaultModelProfileId = clone.DefaultModelProfileId
			case "default_policy":
				current.DefaultPolicy = clone.DefaultPolicy
			case "default_skill_ids":
				current.DefaultSkillIds = clone.DefaultSkillIds
			case "default_mcp_ids":
				current.DefaultMcpIds = clone.DefaultMcpIds
			case "use_default_mcp_ids":
				current.UseDefaultMcpIds = clone.UseDefaultMcpIds
			default:
				return nil, fmt.Errorf("%w: %s", ErrInvalidProjectField, field)
			}
		}
		current.UpdatedAtUnixMs = now
		clone = &current
	}
	if encryptedGitSecret != nil {
		secret = *encryptedGitSecret
	}
	if RepositoryID(previousRepo) != RepositoryID(clone.DefaultRepoUrl) {
		if err := resetProjectWorkspaces(ctx, tx, clone.Id); err != nil {
			return nil, err
		}
	}
	clone.HasGitSecret = secret != ""

	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	_, err = tx.ExecContext(ctx,
		`INSERT INTO projects(id, proto_json, encrypted_git_secret, updated_at_ms)
		 VALUES(?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_git_secret=excluded.encrypted_git_secret, updated_at_ms=excluded.updated_at_ms`,
		clone.Id, raw, secret, now,
	)
	if err != nil {
		return nil, err
	}
	return clone, tx.Commit()
}

func (s *SQLiteStore) GetProject(ctx context.Context, projectID string) (*StoredProject, error) {
	var raw, secret string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_git_secret FROM projects WHERE id = ?`, projectID).Scan(&raw, &secret)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var p v1.Project
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
		return nil, err
	}
	p.HasGitSecret = secret != ""
	return &StoredProject{Project: &p, EncryptedGitSecret: secret}, nil
}

func (s *SQLiteStore) ListProjects(ctx context.Context) ([]*v1.Project, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json, encrypted_git_secret FROM projects ORDER BY updated_at_ms DESC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.Project
	for rows.Next() {
		var raw, secret string
		if err := rows.Scan(&raw, &secret); err != nil {
			return nil, err
		}
		var p v1.Project
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
			return nil, err
		}
		p.HasGitSecret = secret != ""
		out = append(out, &p)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) DeleteProject(ctx context.Context, projectID string) error {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()

	// Guard against active work before cascading project deletion (item 13).
	var busy int
	if err := tx.QueryRowContext(ctx, `
		SELECT CASE WHEN
			EXISTS(SELECT 1 FROM runs WHERE project_id = ? AND finished_at_ms = 0)
			OR EXISTS(SELECT 1 FROM waiting_turns wt JOIN sessions s ON s.id = wt.session_id WHERE s.project_id = ?)
			OR EXISTS(SELECT 1 FROM project_boards WHERE project_id = ? AND active = 1)
			OR EXISTS(SELECT 1 FROM project_schedules WHERE project_id = ? AND active = 1)
			OR EXISTS(SELECT 1 FROM workflows WHERE project = ? AND kind = 'run' AND json_extract(data, '$.status') = 'running')
		THEN 1 ELSE 0 END
	`, projectID, projectID, projectID, projectID, projectID).Scan(&busy); err != nil {
		return err
	}
	if busy != 0 {
		return ErrProjectBusy
	}

	if err := resetProjectWorkspaces(ctx, tx, projectID); err != nil {
		return err
	}
	// Cascade-delete all project-owned records atomically in one transaction.
	for _, q := range []string{
		`DELETE FROM background_tasks WHERE session_id IN (SELECT id FROM sessions WHERE project_id = ?)`,
		`DELETE FROM pending_interrupts WHERE session_id IN (SELECT id FROM sessions WHERE project_id = ?)`,
		`DELETE FROM run_events WHERE run_id IN (SELECT id FROM runs WHERE project_id = ?)`,
		`DELETE FROM wake_options WHERE run_id IN (SELECT id FROM runs WHERE project_id = ?)`,
		`DELETE FROM waiting_turns WHERE session_id IN (SELECT id FROM sessions WHERE project_id = ?)`,
		`DELETE FROM runs WHERE project_id = ?`,
		`DELETE FROM sessions WHERE project_id = ?`,
		`DELETE FROM memories WHERE project_id = ?`,
		`DELETE FROM memory_consolidation_state WHERE project_id = ?`,
		`DELETE FROM skills WHERE scope != 'global' AND project_id = ?`,
		`DELETE FROM acp_audit WHERE project_id = ?`,
		`DELETE FROM projects WHERE id = ?`,
	} {
		if _, err := tx.ExecContext(ctx, q, projectID); err != nil {
			return err
		}
	}
	return tx.Commit()
}

// --- Sessions ---

func (s *SQLiteStore) CreateSession(ctx context.Context, projectID, title string, chatOnly ...bool) (*v1.SessionDetail, error) {
	now := time.Now().UnixMilli()
	isChatOnly := len(chatOnly) > 0 && chatOnly[0]
	if projectID == "" {
		projectID = "default"
	}
	if strings.TrimSpace(title) == "" {
		title = "新会话"
	}
	detail := &v1.SessionDetail{
		Summary: &v1.SessionSummary{
			Id:              uuid.NewString(),
			ProjectId:       projectID,
			Title:           title,
			ChatOnly:        isChatOnly,
			CreatedAtUnixMs: now,
			UpdatedAtUnixMs: now,
		},
	}
	raw, err := marshalJSON(detail)
	if err != nil {
		return nil, err
	}
	sumRaw, err := marshalSessionSummaryJSON(detail)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx,
		`INSERT INTO sessions(id, project_id, detail_json, summary_json, updated_at_ms) VALUES(?, ?, ?, ?, ?)`,
		detail.Summary.Id, projectID, raw, sumRaw, now,
	)
	if err != nil {
		return nil, err
	}
	return detail, nil
}

func (s *SQLiteStore) GetSession(ctx context.Context, sessionID string) (*v1.SessionDetail, error) {
	var raw, warmWorker string
	var warmExpires int64
	err := s.db.QueryRowContext(ctx,
		`SELECT detail_json, warm_worker_id, warm_expires_at_ms FROM sessions WHERE id = ?`,
		sessionID,
	).Scan(&raw, &warmWorker, &warmExpires)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var detail v1.SessionDetail
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &detail); err != nil {
		return nil, err
	}
	if detail.Summary != nil {
		if warmExpires > time.Now().UnixMilli() {
			detail.Summary.WarmWorkerId = warmWorker
		} else {
			detail.Summary.WarmWorkerId = ""
		}
	}
	// Load any active pending interrupts for this session.
	intRows, err := s.db.QueryContext(ctx, `SELECT proto_json FROM pending_interrupts WHERE session_id = ?`, sessionID)
	if err != nil {
		return nil, err
	}
	defer intRows.Close()
	detail.PendingInterrupts = nil
	for intRows.Next() {
		var raw string
		if err := intRows.Scan(&raw); err != nil {
			return nil, err
		}
		var req v1.InterruptRequest
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &req); err != nil {
			return nil, err
		}
		detail.PendingInterrupts = append(detail.PendingInterrupts, &req)
	}
	if err := intRows.Err(); err != nil {
		return nil, err
	}
	grants, err := s.ListSessionGrants(ctx, sessionID)
	if err != nil {
		return nil, err
	}
	detail.SessionGrants = grants
	var cpCount int32
	if err := s.db.QueryRowContext(ctx, `SELECT COUNT(*) FROM session_checkpoints WHERE session_id = ?`, sessionID).Scan(&cpCount); err == nil {
		detail.CheckpointCount = cpCount
	}
	if detail.Summary != nil {
		detail.Summary.PendingInterruptCount = int32(len(detail.PendingInterrupts))
	}
	return &detail, nil
}

func (s *SQLiteStore) ListSessions(ctx context.Context, projectID string) ([]*v1.SessionSummary, error) {
	rdb := s.readDB
	if rdb == nil {
		rdb = s.db
	}
	pendingCounts := make(map[string]int32)
	if cRows, err := rdb.QueryContext(ctx, `SELECT session_id, COUNT(*) FROM pending_interrupts GROUP BY session_id`); err == nil {
		defer cRows.Close()
		for cRows.Next() {
			var sid string
			var cnt int32
			if scanErr := cRows.Scan(&sid, &cnt); scanErr == nil {
				pendingCounts[sid] = cnt
			}
		}
	}
	var (
		rows *sql.Rows
		err  error
	)
	if projectID == "" {
		rows, err = rdb.QueryContext(ctx, `SELECT summary_json, CASE WHEN summary_json = '' THEN detail_json ELSE '' END, warm_worker_id, warm_expires_at_ms FROM sessions ORDER BY updated_at_ms DESC`)
	} else {
		rows, err = rdb.QueryContext(ctx, `SELECT summary_json, CASE WHEN summary_json = '' THEN detail_json ELSE '' END, warm_worker_id, warm_expires_at_ms FROM sessions WHERE project_id = ? ORDER BY updated_at_ms DESC`, projectID)
	}
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	now := time.Now().UnixMilli()
	var out []*v1.SessionSummary
	for rows.Next() {
		var sumRaw, raw, warm string
		var exp int64
		if err := rows.Scan(&sumRaw, &raw, &warm, &exp); err != nil {
			return nil, err
		}
		var sum *v1.SessionSummary
		if sumRaw != "" {
			var sObj v1.SessionSummary
			if err := pjsonUnmarshal.Unmarshal([]byte(sumRaw), &sObj); err != nil {
				return nil, err
			}
			sum = &sObj
		} else {
			var d v1.SessionDetail
			if err := pjsonUnmarshal.Unmarshal([]byte(raw), &d); err != nil {
				return nil, err
			}
			if d.Summary != nil {
				d.Summary.MessageCount = int32(len(d.Messages))
				sum = d.Summary
			}
		}
		if sum != nil {
			sum.PendingInterruptCount = pendingCounts[sum.Id]
			if exp > now {
				sum.WarmWorkerId = warm
			} else {
				sum.WarmWorkerId = ""
			}
			out = append(out, sum)
		}
	}
	return out, rows.Err()
}

func (s *SQLiteStore) ListSessionRunIDs(ctx context.Context, sessionID string) ([]string, error) {
	rdb := s.readDB
	if rdb == nil {
		rdb = s.db
	}
	rows, err := rdb.QueryContext(ctx, `SELECT id FROM runs WHERE session_id = ?`, sessionID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			return nil, err
		}
		ids = append(ids, id)
	}
	return ids, rows.Err()
}

func (s *SQLiteStore) GetSessionWarmWorker(ctx context.Context, sessionID string, nowMs int64) (string, error) {
	var warm string
	var exp int64
	err := s.db.QueryRowContext(ctx, `SELECT warm_worker_id, warm_expires_at_ms FROM sessions WHERE id = ?`, sessionID).Scan(&warm, &exp)
	if errors.Is(err, sql.ErrNoRows) {
		return "", nil
	}
	if err != nil {
		return "", err
	}
	if exp > nowMs {
		return warm, nil
	}
	return "", nil
}

func (s *SQLiteStore) HasGitCapture(ctx context.Context, sessionID string) (bool, error) {
	var captured bool
	err := s.db.QueryRowContext(ctx, `SELECT EXISTS(SELECT 1 FROM session_git_captures WHERE session_id = ?)`, sessionID).Scan(&captured)
	return captured, err
}

func (s *SQLiteStore) DeleteSession(ctx context.Context, sessionID string) error {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	detail, err := readSession(ctx, tx, sessionID)
	if errors.Is(err, ErrNotFound) {
		return nil
	}
	if err != nil {
		return err
	}
	if detail.Summary.ActiveRunId != "" {
		return ErrSessionBusy
	}
	// Item 19: cascade-delete session-owned run/event/interrupt/audit records
	// while preserving shared artifacts still referenced by other sessions.
	for _, stmt := range []string{
		`DELETE FROM run_events WHERE run_id IN (SELECT id FROM runs WHERE session_id = ?)`,
		`DELETE FROM pending_interrupts WHERE session_id = ?`,
		`DELETE FROM wake_options WHERE run_id IN (SELECT id FROM runs WHERE session_id = ?)`,
		`DELETE FROM acp_audit WHERE session_id = ?`,
		`DELETE FROM runs WHERE session_id = ?`,
		`DELETE FROM background_tasks WHERE session_id = ?`,
		`DELETE FROM sessions WHERE id = ?`,
	} {
		if _, err := tx.ExecContext(ctx, stmt, sessionID); err != nil {
			return err
		}
	}
	return tx.Commit()
}

// --- Model Profiles ---

func (s *SQLiteStore) UpsertModelProfile(ctx context.Context, p *v1.ModelProfile, encryptedApiKey *string) (*v1.ModelProfile, error) {
	clone := proto.Clone(p).(*v1.ModelProfile)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}

	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	// Perform read-modify-write inside the write transaction (item 67).
	encKey := ""
	var existingRaw, existingEnc string
	if qerr := tx.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key FROM model_profiles WHERE id = ?`, clone.Id).Scan(&existingRaw, &existingEnc); qerr == nil {
		encKey = existingEnc
		var existingProf v1.ModelProfile
		if pjsonUnmarshal.Unmarshal([]byte(existingRaw), &existingProf) == nil {
			if encryptedApiKey == nil {
				clone.MaskedApiKey = existingProf.MaskedApiKey
			}
			// Preserve server-managed OAuth status metadata across normal profile edits.
			clone.OauthConnected = existingProf.OauthConnected
			clone.OauthEmail = existingProf.OauthEmail
			clone.OauthPlanUsageEnabled = existingProf.OauthPlanUsageEnabled
			clone.OauthExpiresAtUnixMs = existingProf.OauthExpiresAtUnixMs
			clone.OauthReauthRequired = existingProf.OauthReauthRequired
		}
	} else if !errors.Is(qerr, sql.ErrNoRows) {
		return nil, qerr
	}
	if encryptedApiKey != nil {
		encKey = *encryptedApiKey
	}
	clone.HasApiKey = encKey != ""

	if clone.IsDefault {
		rows, err := tx.QueryContext(ctx, `SELECT id, proto_json FROM model_profiles WHERE is_default = 1 AND id != ?`, clone.Id)
		if err == nil {
			type upd struct{ id, raw string }
			var updates []upd
			for rows.Next() {
				var oid, oraw string
				if rows.Scan(&oid, &oraw) == nil {
					var op v1.ModelProfile
					if pjsonUnmarshal.Unmarshal([]byte(oraw), &op) == nil {
						op.IsDefault = false
						if nraw, e := marshalJSON(&op); e == nil {
							updates = append(updates, upd{oid, nraw})
						}
					}
				}
			}
			rows.Close()
			for _, u := range updates {
				_, _ = tx.ExecContext(ctx, `UPDATE model_profiles SET proto_json = ?, is_default = 0 WHERE id = ?`, u.raw, u.id)
			}
		}
	}

	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	defInt := 0
	if clone.IsDefault {
		defInt = 1
	}
	if _, err := tx.ExecContext(ctx,
		`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, is_default)
		 VALUES(?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_api_key=excluded.encrypted_api_key, is_default=excluded.is_default,
           encrypted_billing=CASE WHEN json_extract(model_profiles.proto_json,'$.base_url') = json_extract(excluded.proto_json,'$.base_url')
           AND json_extract(model_profiles.proto_json,'$.kind') IS json_extract(excluded.proto_json,'$.kind')
           THEN model_profiles.encrypted_billing ELSE '' END`,
		clone.Id, raw, encKey, defInt,
	); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return clone, nil
}

func (s *SQLiteStore) SetProfileBilling(ctx context.Context, profileID, baseURL, encrypted string) error {
	result, err := s.db.ExecContext(ctx, `UPDATE model_profiles SET encrypted_billing = ? WHERE id = ? AND json_extract(proto_json,'$.base_url') = ?`, encrypted, profileID, baseURL)
	if err != nil {
		return err
	}
	count, err := result.RowsAffected()
	if err != nil {
		return err
	}
	if count != 1 {
		return ErrNotFound
	}
	return nil
}

func (s *SQLiteStore) GetModelProfile(ctx context.Context, profileID string) (*StoredModelProfile, error) {
	var raw, enc, billing string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key, encrypted_billing FROM model_profiles WHERE id = ?`, profileID).Scan(&raw, &enc, &billing)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var p v1.ModelProfile
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
		return nil, err
	}
	p.HasApiKey = enc != ""
	return &StoredModelProfile{Profile: &p, EncryptedApiKey: enc, EncryptedBilling: billing}, nil
}

func (s *SQLiteStore) GetDefaultModelProfile(ctx context.Context) (*StoredModelProfile, error) {
	var raw, enc string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key FROM model_profiles ORDER BY is_default DESC, id ASC LIMIT 1`).Scan(&raw, &enc)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var p v1.ModelProfile
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
		return nil, err
	}
	p.HasApiKey = enc != ""
	return &StoredModelProfile{Profile: &p, EncryptedApiKey: enc}, nil
}

func (s *SQLiteStore) ListModelProfiles(ctx context.Context) ([]*v1.ModelProfile, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json, encrypted_api_key FROM model_profiles ORDER BY is_default DESC, id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.ModelProfile
	for rows.Next() {
		var raw, enc string
		if err := rows.Scan(&raw, &enc); err != nil {
			return nil, err
		}
		var p v1.ModelProfile
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
			return nil, err
		}
		p.HasApiKey = enc != ""
		out = append(out, &p)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) UpdateModelProfileOAuthStatus(
	ctx context.Context,
	profileID string,
	connected bool,
	email string,
	planUsageEnabled bool,
	expiresAtUnixMs int64,
	reauthRequired bool,
) (*v1.ModelProfile, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	var rawExisting, enc string
	err = tx.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key FROM model_profiles WHERE id = ?`, profileID).Scan(&rawExisting, &enc)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var clone v1.ModelProfile
	if err := pjsonUnmarshal.Unmarshal([]byte(rawExisting), &clone); err != nil {
		return nil, err
	}
	clone.HasApiKey = enc != ""
	clone.OauthConnected = connected
	clone.OauthEmail = email
	clone.OauthPlanUsageEnabled = planUsageEnabled
	clone.OauthExpiresAtUnixMs = expiresAtUnixMs
	clone.OauthReauthRequired = reauthRequired
	raw, err := marshalJSON(&clone)
	if err != nil {
		return nil, err
	}
	if _, err := tx.ExecContext(ctx, `UPDATE model_profiles SET proto_json = ? WHERE id = ?`, raw, profileID); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return &clone, nil
}

func (s *SQLiteStore) DeleteModelProfile(ctx context.Context, profileID string) error {
	_, _ = s.db.ExecContext(ctx, `DELETE FROM chatgpt_oauth WHERE profile_id = ?`, profileID)
	_, err := s.db.ExecContext(ctx, `DELETE FROM model_profiles WHERE id = ?`, profileID)
	return err
}

// --- App Metadata & ChatGPT OAuth ---

func (s *SQLiteStore) GetMeta(ctx context.Context, key string) (string, error) {
	var val string
	err := s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, key).Scan(&val)
	if errors.Is(err, sql.ErrNoRows) {
		return "", ErrNotFound
	}
	return val, err
}

func (s *SQLiteStore) SetMeta(ctx context.Context, key, value string) error {
	_, err := s.db.ExecContext(ctx, `INSERT INTO app_meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value`, key, value)
	return err
}

func (s *SQLiteStore) GetChatGPTOAuth(ctx context.Context, profileID string) (*StoredChatGPTOAuth, error) {
	var encCred, encReg string
	err := s.db.QueryRowContext(ctx, `SELECT encrypted_credential, encrypted_registration FROM chatgpt_oauth WHERE profile_id = ?`, profileID).Scan(&encCred, &encReg)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	return &StoredChatGPTOAuth{ProfileID: profileID, EncryptedCredential: encCred, EncryptedRegistration: encReg}, nil
}

func (s *SQLiteStore) SaveChatGPTOAuthCredential(ctx context.Context, profileID, encryptedCredential string) error {
	now := time.Now().UnixMilli()
	_, err := s.db.ExecContext(ctx, `INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms) VALUES(?, ?, '', ?) ON CONFLICT(profile_id) DO UPDATE SET encrypted_credential=excluded.encrypted_credential, updated_at_ms=excluded.updated_at_ms`, profileID, encryptedCredential, now)
	return err
}

func (s *SQLiteStore) DeleteChatGPTOAuthCredential(ctx context.Context, profileID string) error {
	now := time.Now().UnixMilli()
	_, err := s.db.ExecContext(ctx, `UPDATE chatgpt_oauth SET encrypted_credential = '', updated_at_ms = ? WHERE profile_id = ?`, now, profileID)
	return err
}

func (s *SQLiteStore) SaveChatGPTOAuthRegistration(ctx context.Context, profileID, encryptedRegistration string) error {
	now := time.Now().UnixMilli()
	_, err := s.db.ExecContext(ctx, `INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms) VALUES(?, '', ?, ?) ON CONFLICT(profile_id) DO UPDATE SET encrypted_registration=excluded.encrypted_registration, updated_at_ms=excluded.updated_at_ms`, profileID, encryptedRegistration, now)
	return err
}

func (s *SQLiteStore) DeleteChatGPTOAuthAll(ctx context.Context, profileID string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM chatgpt_oauth WHERE profile_id = ?`, profileID)
	return err
}

// --- GitHub App Config ---

func (s *SQLiteStore) GetGitHubAppConfig(ctx context.Context) (*StoredGitHubAppConfig, error) {
	var cfg StoredGitHubAppConfig
	err := s.db.QueryRowContext(ctx, `
		SELECT app_id, app_slug, encrypted_private_key, installation_id,
		       account_login, repository_selection, repositories_json, updated_at_ms
		FROM github_app_config WHERE id = 'default'
	`).Scan(
		&cfg.AppID, &cfg.AppSlug, &cfg.EncryptedPrivateKey, &cfg.InstallationID,
		&cfg.AccountLogin, &cfg.RepositorySelection, &cfg.RepositoriesJSON, &cfg.UpdatedAtMs,
	)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	return &cfg, nil
}

func (s *SQLiteStore) SaveGitHubAppConfig(ctx context.Context, cfg *StoredGitHubAppConfig) error {
	now := time.Now().UnixMilli()
	if cfg.UpdatedAtMs == 0 {
		cfg.UpdatedAtMs = now
	}
	reposJSON := cfg.RepositoriesJSON
	if reposJSON == "" {
		reposJSON = "[]"
	}
	_, err := s.db.ExecContext(ctx, `
		INSERT INTO github_app_config (
			id, app_id, app_slug, encrypted_private_key, installation_id,
			account_login, repository_selection, repositories_json, updated_at_ms
		) VALUES ('default', ?, ?, ?, ?, ?, ?, ?, ?)
		ON CONFLICT(id) DO UPDATE SET
			app_id = excluded.app_id,
			app_slug = excluded.app_slug,
			encrypted_private_key = excluded.encrypted_private_key,
			installation_id = excluded.installation_id,
			account_login = excluded.account_login,
			repository_selection = excluded.repository_selection,
			repositories_json = excluded.repositories_json,
			updated_at_ms = excluded.updated_at_ms
	`, cfg.AppID, cfg.AppSlug, cfg.EncryptedPrivateKey, cfg.InstallationID,
		cfg.AccountLogin, cfg.RepositorySelection, reposJSON, cfg.UpdatedAtMs)
	return err
}

func (s *SQLiteStore) DeleteGitHubAppConfig(ctx context.Context) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM github_app_config WHERE id = 'default'`)
	return err
}

// --- Memories ---

func (s *SQLiteStore) ListMemories(ctx context.Context, projectID string) ([]*v1.MemoryItem, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json FROM memories WHERE project_id = ? ORDER BY updated_at_ms DESC, slug ASC`, projectID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.MemoryItem
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var m v1.MemoryItem
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
			return nil, err
		}
		out = append(out, &m)
	}
	return out, rows.Err()
}

// bumpMemoryNextVersionTx ensures the project-level monotonic memory revision
// watermark is at least minVer (used before deletes and during migrations).
func bumpMemoryNextVersionTx(ctx context.Context, tx *sql.Tx, projectID string, minVer uint64) error {
	if minVer == 0 {
		return nil
	}
	_, err := tx.ExecContext(ctx,
		`INSERT INTO memory_consolidation_state(project_id, last_consolidated_at_ms, writes_since_last_consolidation, backup_json, backup_at_ms, next_version, post_consolidation_json)
		 VALUES(?, 0, 0, '', 0, ?, '')
		 ON CONFLICT(project_id) DO UPDATE SET next_version = MAX(next_version, excluded.next_version)`,
		projectID, minVer,
	)
	return err
}

// allocNextMemoryVersionTx allocates a strictly increasing project-level memory revision
// so consolidation, rollback, and delete+recreate never reuse a stale version number.
func allocNextMemoryVersionTx(ctx context.Context, tx *sql.Tx, projectID string) (uint64, error) {
	var stateVer uint64
	err := tx.QueryRowContext(ctx,
		`SELECT next_version FROM memory_consolidation_state WHERE project_id = ?`,
		projectID,
	).Scan(&stateVer)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return 0, err
	}
	var maxMemVer uint64
	if err := tx.QueryRowContext(ctx,
		`SELECT COALESCE(MAX(version), 0) FROM memories WHERE project_id = ?`,
		projectID,
	).Scan(&maxMemVer); err != nil {
		return 0, err
	}
	next := stateVer
	if maxMemVer > next {
		next = maxMemVer
	}
	next++
	if err := bumpMemoryNextVersionTx(ctx, tx, projectID, next); err != nil {
		return 0, err
	}
	return next, nil
}

func (s *SQLiteStore) UpsertMemory(ctx context.Context, projectID string, item *v1.MemoryItem) (*v1.MemoryItem, error) {
	now := time.Now().UnixMilli()
	clone := proto.Clone(item).(*v1.MemoryItem)
	if clone.Slug == "" {
		clone.Slug = uuid.NewString()[:8]
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	ver, err := allocNextMemoryVersionTx(ctx, tx, projectID)
	if err != nil {
		return nil, err
	}
	clone.Version = ver
	clone.UpdatedAtUnixMs = now

	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	if _, err := tx.ExecContext(ctx,
		`INSERT INTO memories(project_id, slug, version, proto_json, updated_at_ms)
		 VALUES(?, ?, ?, ?, ?)
		 ON CONFLICT(project_id, slug) DO UPDATE SET version=excluded.version, proto_json=excluded.proto_json, updated_at_ms=excluded.updated_at_ms`,
		projectID, clone.Slug, clone.Version, raw, now,
	); err != nil {
		return nil, err
	}
	if err := incrementMemoryWritesTx(ctx, tx, projectID, 1); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return clone, nil
}

// InsertMemoryIfAbsent atomically inserts a memory only when (project_id, slug) does not exist.
// Returns (item, true, nil) on insert or (existing item, false, nil) if the slug already exists.
func (s *SQLiteStore) InsertMemoryIfAbsent(ctx context.Context, projectID string, item *v1.MemoryItem) (*v1.MemoryItem, bool, error) {
	now := time.Now().UnixMilli()
	clone := proto.Clone(item).(*v1.MemoryItem)
	if clone.Slug == "" {
		clone.Slug = uuid.NewString()[:8]
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, false, err
	}
	defer tx.Rollback()

	var existingRaw string
	err = tx.QueryRowContext(ctx, `SELECT proto_json FROM memories WHERE project_id = ? AND slug = ?`, projectID, clone.Slug).Scan(&existingRaw)
	if err == nil {
		var existing v1.MemoryItem
		if uerr := pjsonUnmarshal.Unmarshal([]byte(existingRaw), &existing); uerr != nil {
			return nil, false, uerr
		}
		return &existing, false, nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return nil, false, err
	}

	ver, err := allocNextMemoryVersionTx(ctx, tx, projectID)
	if err != nil {
		return nil, false, err
	}
	clone.Version = ver
	clone.UpdatedAtUnixMs = now

	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, false, err
	}
	res, err := tx.ExecContext(ctx,
		`INSERT INTO memories(project_id, slug, version, proto_json, updated_at_ms)
		 VALUES(?, ?, ?, ?, ?)
		 ON CONFLICT(project_id, slug) DO NOTHING`,
		projectID, clone.Slug, clone.Version, raw, now,
	)
	if err != nil {
		return nil, false, err
	}
	n, err := res.RowsAffected()
	if err != nil {
		return nil, false, err
	}
	if n == 0 {
		var racedRaw string
		if rerr := tx.QueryRowContext(ctx, `SELECT proto_json FROM memories WHERE project_id = ? AND slug = ?`, projectID, clone.Slug).Scan(&racedRaw); rerr != nil {
			return nil, false, rerr
		}
		var raced v1.MemoryItem
		if uerr := pjsonUnmarshal.Unmarshal([]byte(racedRaw), &raced); uerr != nil {
			return nil, false, uerr
		}
		return &raced, false, nil
	}
	if err := incrementMemoryWritesTx(ctx, tx, projectID, 1); err != nil {
		return nil, false, err
	}
	if err := tx.Commit(); err != nil {
		return nil, false, err
	}
	return clone, true, nil
}

func incrementMemoryWritesTx(ctx context.Context, tx *sql.Tx, projectID string, delta uint32) error {
	if delta == 0 {
		return nil
	}
	_, err := tx.ExecContext(ctx,
		`INSERT INTO memory_consolidation_state(project_id, last_consolidated_at_ms, writes_since_last_consolidation, backup_json, backup_at_ms, next_version, post_consolidation_json)
		 VALUES(?, 0, ?, '', 0, 0, '')
		 ON CONFLICT(project_id) DO UPDATE SET writes_since_last_consolidation = writes_since_last_consolidation + excluded.writes_since_last_consolidation`,
		projectID, delta,
	)
	return err
}

func (s *SQLiteStore) DeleteMemory(ctx context.Context, projectID, slug string) error {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	var curVer uint64
	if err := tx.QueryRowContext(ctx, `SELECT version FROM memories WHERE project_id = ? AND slug = ?`, projectID, slug).Scan(&curVer); err == nil && curVer > 0 {
		if err := bumpMemoryNextVersionTx(ctx, tx, projectID, curVer); err != nil {
			return err
		}
	}
	if _, err := tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ? AND slug = ?`, projectID, slug); err != nil {
		return err
	}
	return tx.Commit()
}

func (s *SQLiteStore) GetMemoryConsolidationState(ctx context.Context, projectID string) (*v1.MemoryConsolidationState, error) {
	var lastAt, backupAt int64
	var writes uint32
	var backupJSON string
	err := s.db.QueryRowContext(ctx,
		`SELECT last_consolidated_at_ms, writes_since_last_consolidation, backup_json, backup_at_ms
		 FROM memory_consolidation_state WHERE project_id = ?`,
		projectID,
	).Scan(&lastAt, &writes, &backupJSON, &backupAt)
	if errors.Is(err, sql.ErrNoRows) {
		return &v1.MemoryConsolidationState{}, nil
	}
	if err != nil {
		return nil, err
	}
	return &v1.MemoryConsolidationState{
		LastConsolidatedAtUnixMs:     lastAt,
		WritesSinceLastConsolidation: writes,
		HasBackup:                    strings.TrimSpace(backupJSON) != "",
		LastBackupAtUnixMs:           backupAt,
	}, nil
}

func (s *SQLiteStore) ConsolidateReplaceMemories(
	ctx context.Context,
	projectID string,
	expectedVersions map[string]uint64,
	newItems []*v1.MemoryItem,
	nowMs int64,
) ([]*v1.MemoryItem, *v1.MemoryConsolidationState, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, nil, err
	}
	defer tx.Rollback()

	rows, err := tx.QueryContext(ctx, `SELECT slug, version, proto_json FROM memories WHERE project_id = ? ORDER BY slug ASC`, projectID)
	if err != nil {
		return nil, nil, err
	}
	type currentRow struct {
		slug    string
		version uint64
		raw     string
	}
	var current []currentRow
	for rows.Next() {
		var r currentRow
		if err := rows.Scan(&r.slug, &r.version, &r.raw); err != nil {
			rows.Close()
			return nil, nil, err
		}
		current = append(current, r)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return nil, nil, err
	}
	rows.Close()

	// Verify optimistic snapshot versions match; reject on any concurrent write.
	if len(current) != len(expectedVersions) {
		return nil, nil, ErrMemoryConflict
	}
	backupRawItems := make([]string, 0, len(current))
	var maxPreVer uint64
	for _, r := range current {
		exp, ok := expectedVersions[r.slug]
		if !ok || exp != r.version {
			return nil, nil, ErrMemoryConflict
		}
		if r.version > maxPreVer {
			maxPreVer = r.version
		}
		backupRawItems = append(backupRawItems, r.raw)
	}
	if err := bumpMemoryNextVersionTx(ctx, tx, projectID, maxPreVer); err != nil {
		return nil, nil, err
	}
	backupJSONBytes, err := json.Marshal(backupRawItems)
	if err != nil {
		return nil, nil, err
	}

	if _, err := tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ?`, projectID); err != nil {
		return nil, nil, err
	}

	saved := make([]*v1.MemoryItem, 0, len(newItems))
	postBaseline := make(map[string]uint64, len(newItems))
	for _, item := range newItems {
		clone := proto.Clone(item).(*v1.MemoryItem)
		if clone.Slug == "" {
			clone.Slug = uuid.NewString()[:8]
		}
		ver, err := allocNextMemoryVersionTx(ctx, tx, projectID)
		if err != nil {
			return nil, nil, err
		}
		clone.Version = ver
		clone.UpdatedAtUnixMs = nowMs
		raw, err := marshalJSON(clone)
		if err != nil {
			return nil, nil, err
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT INTO memories(project_id, slug, version, proto_json, updated_at_ms) VALUES(?, ?, ?, ?, ?)`,
			projectID, clone.Slug, clone.Version, raw, nowMs,
		); err != nil {
			return nil, nil, err
		}
		postBaseline[clone.Slug] = clone.Version
		saved = append(saved, clone)
	}
	postBaselineBytes, err := json.Marshal(postBaseline)
	if err != nil {
		return nil, nil, err
	}

	if _, err := tx.ExecContext(ctx,
		`INSERT INTO memory_consolidation_state(project_id, last_consolidated_at_ms, writes_since_last_consolidation, backup_json, backup_at_ms, post_consolidation_json)
		 VALUES(?, ?, 0, ?, ?, ?)
		 ON CONFLICT(project_id) DO UPDATE SET
		   last_consolidated_at_ms = excluded.last_consolidated_at_ms,
		   writes_since_last_consolidation = 0,
		   backup_json = excluded.backup_json,
		   backup_at_ms = excluded.backup_at_ms,
		   post_consolidation_json = excluded.post_consolidation_json`,
		projectID, nowMs, string(backupJSONBytes), nowMs, string(postBaselineBytes),
	); err != nil {
		return nil, nil, err
	}

	if err := tx.Commit(); err != nil {
		return nil, nil, err
	}
	state := &v1.MemoryConsolidationState{
		LastConsolidatedAtUnixMs:     nowMs,
		WritesSinceLastConsolidation: 0,
		HasBackup:                    true,
		LastBackupAtUnixMs:           nowMs,
	}
	return saved, state, nil
}

func (s *SQLiteStore) RollbackMemoryConsolidation(ctx context.Context, projectID string) ([]*v1.MemoryItem, *v1.MemoryConsolidationState, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, nil, err
	}
	defer tx.Rollback()

	var backupJSON, postBaselineJSON string
	err = tx.QueryRowContext(ctx,
		`SELECT backup_json, post_consolidation_json FROM memory_consolidation_state WHERE project_id = ?`,
		projectID,
	).Scan(&backupJSON, &postBaselineJSON)
	if errors.Is(err, sql.ErrNoRows) || strings.TrimSpace(backupJSON) == "" {
		return nil, nil, ErrNotFound
	}
	if err != nil {
		return nil, nil, err
	}

	var backupRawItems []string
	if err := json.Unmarshal([]byte(backupJSON), &backupRawItems); err != nil {
		return nil, nil, err
	}
	backupItems := make([]*v1.MemoryItem, 0, len(backupRawItems))
	for _, raw := range backupRawItems {
		var m v1.MemoryItem
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
			return nil, nil, err
		}
		backupItems = append(backupItems, &m)
	}

	if strings.TrimSpace(postBaselineJSON) != "" {
		var baseline map[string]uint64
		if err := json.Unmarshal([]byte(postBaselineJSON), &baseline); err != nil {
			return nil, nil, err
		}
		rows, err := tx.QueryContext(ctx, `SELECT slug, version FROM memories WHERE project_id = ?`, projectID)
		if err != nil {
			return nil, nil, err
		}
		preservedNew := make(map[string]struct{})
		toDelete := make([]string, 0, len(baseline))
		var maxCurVer uint64
		for rows.Next() {
			var slug string
			var ver uint64
			if err := rows.Scan(&slug, &ver); err != nil {
				rows.Close()
				return nil, nil, err
			}
			if ver > maxCurVer {
				maxCurVer = ver
			}
			if baseVer, ok := baseline[slug]; ok {
				if ver != baseVer {
					rows.Close()
					return nil, nil, ErrMemoryConflict
				}
				toDelete = append(toDelete, slug)
			} else {
				preservedNew[slug] = struct{}{}
			}
		}
		if err := rows.Err(); err != nil {
			rows.Close()
			return nil, nil, err
		}
		rows.Close()

		// Reject rollback if any backup slug collides with a post-consolidation newly added memory.
		for _, b := range backupItems {
			if _, clash := preservedNew[b.Slug]; clash {
				return nil, nil, ErrMemoryConflict
			}
		}
		if err := bumpMemoryNextVersionTx(ctx, tx, projectID, maxCurVer); err != nil {
			return nil, nil, err
		}
		for _, slug := range toDelete {
			if _, err := tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ? AND slug = ?`, projectID, slug); err != nil {
				return nil, nil, err
			}
		}
	} else {
		var maxCurVer uint64
		_ = tx.QueryRowContext(ctx, `SELECT COALESCE(MAX(version), 0) FROM memories WHERE project_id = ?`, projectID).Scan(&maxCurVer)
		if err := bumpMemoryNextVersionTx(ctx, tx, projectID, maxCurVer); err != nil {
			return nil, nil, err
		}
		if _, err := tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ?`, projectID); err != nil {
			return nil, nil, err
		}
	}

	now := time.Now().UnixMilli()
	for _, m := range backupItems {
		ver, err := allocNextMemoryVersionTx(ctx, tx, projectID)
		if err != nil {
			return nil, nil, err
		}
		m.Version = ver
		m.UpdatedAtUnixMs = now
		mraw, err := marshalJSON(m)
		if err != nil {
			return nil, nil, err
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT INTO memories(project_id, slug, version, proto_json, updated_at_ms) VALUES(?, ?, ?, ?, ?)`,
			projectID, m.Slug, m.Version, mraw, now,
		); err != nil {
			return nil, nil, err
		}
	}

	if _, err := tx.ExecContext(ctx,
		`UPDATE memory_consolidation_state
		 SET last_consolidated_at_ms = 0, backup_json = '', backup_at_ms = 0, post_consolidation_json = ''
		 WHERE project_id = ?`,
		projectID,
	); err != nil {
		return nil, nil, err
	}
	var writes uint32
	_ = tx.QueryRowContext(ctx, `SELECT writes_since_last_consolidation FROM memory_consolidation_state WHERE project_id = ?`, projectID).Scan(&writes)

	// Read back all resulting memories (restored backup + preserved post-consolidation additions).
	outRows, err := tx.QueryContext(ctx, `SELECT proto_json FROM memories WHERE project_id = ? ORDER BY updated_at_ms DESC, slug ASC`, projectID)
	if err != nil {
		return nil, nil, err
	}
	var result []*v1.MemoryItem
	for outRows.Next() {
		var raw string
		if err := outRows.Scan(&raw); err != nil {
			outRows.Close()
			return nil, nil, err
		}
		var m v1.MemoryItem
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
			outRows.Close()
			return nil, nil, err
		}
		result = append(result, &m)
	}
	if err := outRows.Err(); err != nil {
		outRows.Close()
		return nil, nil, err
	}
	outRows.Close()

	if err := tx.Commit(); err != nil {
		return nil, nil, err
	}
	return result, &v1.MemoryConsolidationState{
		LastConsolidatedAtUnixMs:     0,
		WritesSinceLastConsolidation: writes,
		HasBackup:                    false,
		LastBackupAtUnixMs:           0,
	}, nil
}

// --- Skills ---

func (s *SQLiteStore) ListSkills(ctx context.Context, projectID string) ([]*v1.SkillBundle, error) {
	rows, err := s.db.QueryContext(ctx,
		`SELECT proto_blob FROM skills WHERE scope = 'global' OR project_id = ? OR ? = '' ORDER BY id ASC`,
		projectID, projectID,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.SkillBundle
	for rows.Next() {
		var blob []byte
		if err := rows.Scan(&blob); err != nil {
			return nil, err
		}
		var sb v1.SkillBundle
		if err := proto.Unmarshal(blob, &sb); err != nil {
			return nil, err
		}
		out = append(out, &sb)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) UpsertSkill(ctx context.Context, projectID string, skill *v1.SkillBundle, replaceBundledFiles ...bool) (*v1.SkillBundle, error) {
	clone := proto.Clone(skill).(*v1.SkillBundle)
	isUpdate := clone.Id != ""
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	if clone.Scope == "" {
		if projectID == "" {
			clone.Scope = "global"
		} else {
			clone.Scope = "project"
		}
	}
	storedProjectID := projectID
	if clone.Scope == "global" {
		storedProjectID = ""
	}
	replaceBundled := len(replaceBundledFiles) > 0 && replaceBundledFiles[0]

	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer func() { _ = tx.Rollback() }()

	if isUpdate {
		var existingProjectID, existingScope string
		var existingBlob []byte
		err := tx.QueryRowContext(ctx, `SELECT project_id, scope, proto_blob FROM skills WHERE id = ?`, clone.Id).Scan(&existingProjectID, &existingScope, &existingBlob)
		if err == nil {
			if existingProjectID != storedProjectID || existingScope != clone.Scope {
				return nil, ErrSkillScopeConflict
			}
			if !replaceBundled && len(clone.BundledFiles) == 0 {
				var existing v1.SkillBundle
				if proto.Unmarshal(existingBlob, &existing) == nil && len(existing.BundledFiles) > 0 {
					clone.BundledFiles = existing.BundledFiles
				}
			}
		} else if !errors.Is(err, sql.ErrNoRows) {
			return nil, err
		}
	}
	blob, err := proto.Marshal(clone)
	if err != nil {
		return nil, err
	}
	if _, err = tx.ExecContext(ctx,
		`INSERT INTO skills(id, project_id, scope, proto_blob) VALUES(?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET project_id=excluded.project_id, scope=excluded.scope, proto_blob=excluded.proto_blob`,
		clone.Id, storedProjectID, clone.Scope, blob,
	); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return clone, nil
}

func (s *SQLiteStore) DeleteSkill(ctx context.Context, skillID string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM skills WHERE id = ?`, skillID)
	return err
}

// --- MCP Servers ---

func (s *SQLiteStore) ListStoredMcpServers(ctx context.Context) ([]*StoredMcpServer, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json, encrypted_secrets FROM mcp_servers ORDER BY id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*StoredMcpServer
	for rows.Next() {
		var raw, enc string
		if err := rows.Scan(&raw, &enc); err != nil {
			return nil, err
		}
		var m v1.McpServerSpec
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
			return nil, err
		}
		out = append(out, &StoredMcpServer{Spec: &m, EncryptedSecrets: enc})
	}
	return out, rows.Err()
}

func (s *SQLiteStore) GetStoredMcpServer(ctx context.Context, mcpID string) (*StoredMcpServer, error) {
	var raw, enc string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_secrets FROM mcp_servers WHERE id = ?`, mcpID).Scan(&raw, &enc)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var m v1.McpServerSpec
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
		return nil, err
	}
	return &StoredMcpServer{Spec: &m, EncryptedSecrets: enc}, nil
}

func (s *SQLiteStore) UpsertStoredMcpServer(ctx context.Context, spec *v1.McpServerSpec, encryptedSecrets string) (*v1.McpServerSpec, error) {
	clone := proto.Clone(spec).(*v1.McpServerSpec)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx,
		`INSERT INTO mcp_servers(id, proto_json, encrypted_secrets) VALUES(?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_secrets=excluded.encrypted_secrets`,
		clone.Id, raw, encryptedSecrets,
	)
	return clone, err
}

func (s *SQLiteStore) DeleteMcpServer(ctx context.Context, mcpID string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM mcp_servers WHERE id = ?`, mcpID)
	return err
}

// --- Session Grants & Cross-session Interrupts (S08) ---

func (s *SQLiteStore) ListSessionGrants(ctx context.Context, sessionID string) ([]*v1.SessionGrant, error) {
	rows, err := s.db.QueryContext(ctx,
		`SELECT id, session_id, kind, value, agent_scope, created_at_ms
		 FROM session_grants WHERE session_id = ? ORDER BY created_at_ms ASC, id ASC`,
		sessionID,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.SessionGrant
	for rows.Next() {
		var g v1.SessionGrant
		var kind int32
		if err := rows.Scan(&g.Id, &g.SessionId, &kind, &g.Value, &g.AgentScope, &g.CreatedAtUnixMs); err != nil {
			return nil, err
		}
		g.Kind = v1.GrantKind(kind)
		out = append(out, &g)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) RevokeSessionGrant(ctx context.Context, sessionID, grantID string, revokeAll bool) ([]*v1.SessionGrant, *v1.SessionGrant, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, nil, err
	}
	defer tx.Rollback()

	var revoked *v1.SessionGrant
	if revokeAll {
		if _, err := tx.ExecContext(ctx, `DELETE FROM session_grants WHERE session_id = ?`, sessionID); err != nil {
			return nil, nil, err
		}
	} else {
		var g v1.SessionGrant
		var kind int32
		err := tx.QueryRowContext(ctx,
			`SELECT id, session_id, kind, value, agent_scope, created_at_ms
			 FROM session_grants WHERE session_id = ? AND id = ?`,
			sessionID, grantID,
		).Scan(&g.Id, &g.SessionId, &kind, &g.Value, &g.AgentScope, &g.CreatedAtUnixMs)
		if errors.Is(err, sql.ErrNoRows) {
			return nil, nil, ErrNotFound
		}
		if err != nil {
			return nil, nil, err
		}
		g.Kind = v1.GrantKind(kind)
		revoked = &g
		if _, err := tx.ExecContext(ctx, `DELETE FROM session_grants WHERE session_id = ? AND id = ?`, sessionID, grantID); err != nil {
			return nil, nil, err
		}
	}
	if err := tx.Commit(); err != nil {
		return nil, nil, err
	}
	remaining, err := s.ListSessionGrants(ctx, sessionID)
	return remaining, revoked, err
}

func (s *SQLiteStore) ListPendingInterrupts(ctx context.Context, projectID string) ([]*v1.InterruptRequest, error) {
	var (
		rows *sql.Rows
		err  error
	)
	if strings.TrimSpace(projectID) == "" {
		rows, err = s.db.QueryContext(ctx, `SELECT proto_json FROM pending_interrupts ORDER BY interrupt_id ASC`)
	} else {
		rows, err = s.db.QueryContext(ctx,
			`SELECT p.proto_json FROM pending_interrupts p
			 JOIN sessions s ON s.id = p.session_id
			 WHERE s.project_id = ?
			 ORDER BY p.interrupt_id ASC`,
			projectID,
		)
	}
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.InterruptRequest
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var req v1.InterruptRequest
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &req); err != nil {
			return nil, err
		}
		out = append(out, &req)
	}
	return out, rows.Err()
}

// --- Runs & Events ---

func insertRun(ctx context.Context, db *sql.Tx, rec *v1.RunRecord, webhookURL, clientRequestID string, goalVersion int64, encryptedOptions string) error {
	_, err := db.ExecContext(ctx,
		`INSERT INTO runs(id, session_id, project_id, worker_id, status, error_message, started_at_ms, finished_at_ms, latest_seq, webhook_url, pause_reason, pause_detail, goal_unverified_reason, client_request_id, goal_version, encrypted_options, dispatched)
		 VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)`,
		rec.RunId, rec.SessionId, rec.ProjectId, rec.WorkerId, int32(rec.Status), rec.ErrorMessage,
		rec.StartedAtUnixMs, rec.FinishedAtUnixMs, rec.LatestSeq, webhookURL,
		int32(rec.PauseReason), rec.PauseDetail, rec.GoalUnverifiedReason, clientRequestID, goalVersion, encryptedOptions,
	)
	return err
}

func (s *SQLiteStore) MarkRunDispatched(ctx context.Context, runID string) error {
	_, err := s.db.ExecContext(ctx, `UPDATE runs SET dispatched = 1 WHERE id = ?`, runID)
	return err
}

func (s *SQLiteStore) ListRecoverableRuns(ctx context.Context) ([]*RecoverableRun, error) {
	rows, err := s.db.QueryContext(ctx, `
		SELECT r.id, r.session_id, r.project_id, r.worker_id, r.status, r.error_message, r.started_at_ms, r.finished_at_ms, r.latest_seq, r.pause_reason, r.pause_detail, r.goal_unverified_reason, r.encrypted_options, r.dispatched
		FROM runs r
		JOIN sessions s ON s.id = r.session_id
		WHERE r.finished_at_ms = 0
		  AND COALESCE(json_extract(s.detail_json, '$.summary.active_run_id'), '') = r.id
		ORDER BY r.started_at_ms ASC
	`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*RecoverableRun
	for rows.Next() {
		var rec v1.RunRecord
		var st, pr int32
		var encOpts string
		var dispatched int
		if err := rows.Scan(&rec.RunId, &rec.SessionId, &rec.ProjectId, &rec.WorkerId, &st, &rec.ErrorMessage,
			&rec.StartedAtUnixMs, &rec.FinishedAtUnixMs, &rec.LatestSeq, &pr, &rec.PauseDetail, &rec.GoalUnverifiedReason, &encOpts, &dispatched); err != nil {
			return nil, err
		}
		rec.Status = v1.RunStatus(st)
		rec.PauseReason = v1.PauseReason(pr)
		out = append(out, &RecoverableRun{
			Record:           &rec,
			EncryptedOptions: encOpts,
			Dispatched:       dispatched != 0,
		})
	}
	return out, rows.Err()
}

func (s *SQLiteStore) UpdateRunStatus(ctx context.Context, runID string, status v1.RunStatus, workerID string, errMsg string, finishedAtMs int64) (*ReadyTurn, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	var sessionID, assignedWorker string
	var previous v1.RunStatus
	var finished int64
	err = tx.QueryRowContext(ctx, `SELECT session_id, status, finished_at_ms, worker_id FROM runs WHERE id = ?`, runID).Scan(&sessionID, &previous, &finished, &assignedWorker)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	if finished != 0 || (assignedWorker != "" && workerID != "" && assignedWorker != workerID) {
		return nil, ErrStaleRun
	}
	// The scheduler's assignment notification can arrive after worker progress.
	if status == v1.RunStatus_RUN_STATUS_MATERIALIZING && previous > status {
		return nil, nil
	}
	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return nil, err
	}
	if detail.Summary.ActiveRunId != runID {
		return nil, ErrStaleRun
	}
	detail.Summary.LastRunStatus = status
	if status == v1.RunStatus_RUN_STATUS_CANCELLED {
		detail.Summary.LastPauseReason = v1.PauseReason_PAUSE_REASON_USER_STOPPED
		detail.Summary.LastPauseDetail = errMsg
	} else if finishedAtMs > 0 && status != v1.RunStatus_RUN_STATUS_PAUSED {
		detail.Summary.LastPauseReason = v1.PauseReason_PAUSE_REASON_UNSPECIFIED
		detail.Summary.LastPauseDetail = ""
	}
	markDispatched := 0
	if workerID != "" || status >= v1.RunStatus_RUN_STATUS_MATERIALIZING {
		markDispatched = 1
	}
	if _, err = tx.ExecContext(ctx, `UPDATE runs SET status = ?, worker_id = CASE WHEN ? != '' THEN ? ELSE worker_id END,
		error_message = CASE WHEN ? != '' THEN ? ELSE error_message END, finished_at_ms = ?, pause_reason = ?, pause_detail = ?,
		dispatched = CASE WHEN ? = 1 THEN 1 ELSE dispatched END,
		encrypted_options = CASE WHEN ? > 0 THEN '' ELSE encrypted_options END
		WHERE id = ?`,
		int32(status), workerID, workerID, errMsg, errMsg, finishedAtMs, detail.Summary.LastPauseReason, detail.Summary.LastPauseDetail, markDispatched, finishedAtMs, runID); err != nil {
		return nil, err
	}

	detail.Summary.UpdatedAtUnixMs = time.Now().UnixMilli()
	var next *ReadyTurn
	if finishedAtMs > 0 {
		settleStoppedTodos(detail.Todos, status)
		if _, err = tx.ExecContext(ctx, "DELETE FROM wake_options WHERE run_id=?", runID); err != nil {
			return nil, err
		}
		next, err = finishTurn(ctx, tx, detail)
		if err != nil {
			return nil, err
		}
	}
	if err := saveSession(ctx, tx, detail); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return next, nil
}

func (s *SQLiteStore) GetRunWebhookURL(ctx context.Context, runID string) (string, error) {
	rdb := s.readDB
	if rdb == nil {
		rdb = s.db
	}
	var urlStr string
	err := rdb.QueryRowContext(ctx, `SELECT webhook_url FROM runs WHERE id = ?`, runID).Scan(&urlStr)
	if errors.Is(err, sql.ErrNoRows) {
		return "", nil
	}
	return urlStr, err
}

func (s *SQLiteStore) GetRun(ctx context.Context, runID string) (*v1.RunRecord, error) {
	var rec v1.RunRecord
	var st, pr int32
	err := s.db.QueryRowContext(ctx,
		`SELECT id, session_id, project_id, worker_id, status, error_message, started_at_ms, finished_at_ms, latest_seq, pause_reason, pause_detail, goal_unverified_reason
		 FROM runs WHERE id = ?`, runID,
	).Scan(&rec.RunId, &rec.SessionId, &rec.ProjectId, &rec.WorkerId, &st, &rec.ErrorMessage,
		&rec.StartedAtUnixMs, &rec.FinishedAtUnixMs, &rec.LatestSeq, &pr, &rec.PauseDetail, &rec.GoalUnverifiedReason)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	rec.Status = v1.RunStatus(st)
	rec.PauseReason = v1.PauseReason(pr)
	return &rec, nil
}

func (s *SQLiteStore) ListRuns(ctx context.Context, sessionID string, limit int32) ([]*v1.RunRecord, error) {
	if limit <= 0 {
		limit = 50
	}
	rows, err := s.db.QueryContext(ctx,
		`SELECT id, session_id, project_id, worker_id, status, error_message, started_at_ms, finished_at_ms, latest_seq, pause_reason, pause_detail, goal_unverified_reason
		 FROM runs WHERE (? = '' OR session_id = ?) ORDER BY started_at_ms DESC LIMIT ?`,
		sessionID, sessionID, limit,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.RunRecord
	for rows.Next() {
		var rec v1.RunRecord
		var st, pr int32
		if err := rows.Scan(&rec.RunId, &rec.SessionId, &rec.ProjectId, &rec.WorkerId, &st, &rec.ErrorMessage,
			&rec.StartedAtUnixMs, &rec.FinishedAtUnixMs, &rec.LatestSeq, &pr, &rec.PauseDetail, &rec.GoalUnverifiedReason); err != nil {
			return nil, err
		}
		rec.Status = v1.RunStatus(st)
		rec.PauseReason = v1.PauseReason(pr)
		out = append(out, &rec)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) AppendRunEvents(ctx context.Context, events []*v1.RunEvent) error {
	_, err := s.AppendWorkerEvents(ctx, "", events)
	return err
}

func (s *SQLiteStore) ListRunEventsAfter(ctx context.Context, runID string, afterSeq uint64) ([]*v1.RunEvent, error) {
	rows, err := s.db.QueryContext(ctx,
		`SELECT proto_blob FROM run_events WHERE run_id = ? AND seq > ? ORDER BY seq ASC`,
		runID, afterSeq,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.RunEvent
	for rows.Next() {
		var blob []byte
		if err := rows.Scan(&blob); err != nil {
			return nil, err
		}
		var ev v1.RunEvent
		if err := proto.Unmarshal(blob, &ev); err != nil {
			return nil, err
		}
		out = append(out, &ev)
	}
	return out, rows.Err()
}

// CommitRunBundle atomically persists the final messages, todos, git diff, usage records,
// warm-worker soft affinity lease, and optimistic memory mutations returned by a stateless worker.
func (s *SQLiteStore) CommitRunBundle(ctx context.Context, workerID string, commit *v1.TaskCommitBundle, warmTTLms int64) (*ReadyTurn, error) {
	return s.CommitWorkerRun(ctx, workerID, commit, warmTTLms, nil)
}

func (s *SQLiteStore) CommitWorkerRun(ctx context.Context, workerID string, commit *v1.TaskCommitBundle, warmTTLms int64, terminal *v1.RunEvent) (*ReadyTurn, error) {
	now := time.Now().UnixMilli()
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	var projectID, sessionID, assignedWorker string
	var finished, runGoalVersion int64
	err = tx.QueryRowContext(ctx, `SELECT project_id, session_id, worker_id, finished_at_ms, goal_version FROM runs WHERE id = ?`, commit.RunId).Scan(&projectID, &sessionID, &assignedWorker, &finished, &runGoalVersion)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	if sessionID != commit.SessionId || (assignedWorker != "" && assignedWorker != workerID) {
		return nil, ErrStaleRun
	}
	if finished != 0 {
		if commit.CommitVersion != 0 {
			var version uint64
			err := tx.QueryRowContext(ctx, "SELECT version FROM run_commits WHERE run_id=?", commit.RunId).Scan(&version)
			if err == nil && version == commit.CommitVersion {
				return nil, ErrCommitted
			}
			if err != nil && !errors.Is(err, sql.ErrNoRows) {
				return nil, err
			}
		}
		return nil, ErrStaleRun
	}
	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return nil, err
	}
	if detail.Summary.ActiveRunId != commit.RunId {
		return nil, ErrStaleRun
	}

	if commit.CommitVersion != 0 {
		if _, err := tx.ExecContext(ctx, "INSERT INTO run_commits(run_id,version) VALUES(?,?)", commit.RunId, commit.CommitVersion); err != nil {
			return nil, err
		}
	}
	if terminal != nil {
		if terminal.RunId != commit.RunId || terminal.SessionId != sessionID {
			return nil, ErrStaleRun
		}
		fresh, err := appendEvents(ctx, tx, workerID, []*v1.RunEvent{terminal})
		if err != nil {
			return nil, err
		}
		if len(fresh) != 1 {
			return nil, errors.New("terminal event sequence already used")
		}
	}

	// Uploads alone are not proof of delivery. Only publish the exact server
	// receipts belonging to this turn, atomically with queue promotion.
	if len(commit.Artifacts) > 512 {
		return nil, ErrInvalidArtifact
	}
	if len(commit.Artifacts) > 0 {
		limit, err := artifactLimit(ctx, tx, commit.RunId)
		if err != nil {
			return nil, err
		}
		for _, meta := range commit.Artifacts {
			if meta.GetSizeBytes() > limit {
				return nil, ErrInvalidArtifact
			}
		}
	}
	for _, meta := range commit.Artifacts {
		if meta.GetRunId() != commit.RunId || meta.GetExpiresAtUnixMs() <= now {
			return nil, ErrInvalidArtifact
		}
		var raw string
		err := tx.QueryRowContext(ctx, `SELECT proto_json FROM artifacts WHERE id=? AND run_id=?`, meta.Id, commit.RunId).Scan(&raw)
		if errors.Is(err, sql.ErrNoRows) {
			return nil, ErrInvalidArtifact
		}
		if err != nil {
			return nil, err
		}
		var saved v1.ArtifactMeta
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &saved); err != nil {
			return nil, err
		}
		if !proto.Equal(&saved, meta) {
			return nil, ErrInvalidArtifact
		}
		result, err := tx.ExecContext(ctx, `INSERT INTO committed_artifacts(artifact_id,run_id)
            VALUES(?,?) ON CONFLICT(artifact_id) DO NOTHING`, meta.Id, commit.RunId)
		if err != nil {
			return nil, err
		}
		if n, err := result.RowsAffected(); err != nil || n != 1 {
			return nil, ErrInvalidArtifact
		}
	}

	finalStatus := v1.RunStatus_RUN_STATUS_COMPLETED
	pauseReason := commit.PauseReason
	pauseDetail := commit.PauseDetail
	if commit.Cancelled {
		finalStatus = v1.RunStatus_RUN_STATUS_CANCELLED
		if pauseReason == v1.PauseReason_PAUSE_REASON_UNSPECIFIED {
			pauseReason = v1.PauseReason_PAUSE_REASON_USER_STOPPED
		}
		if pauseDetail == "" {
			pauseDetail = "用户已停止任务"
		}
	} else if commit.ErrorMessage != "" {
		finalStatus = v1.RunStatus_RUN_STATUS_FAILED
		pauseReason, pauseDetail = v1.PauseReason_PAUSE_REASON_UNSPECIFIED, ""
	} else if pauseReason != v1.PauseReason_PAUSE_REASON_UNSPECIFIED || pauseDetail != "" {
		finalStatus = v1.RunStatus_RUN_STATUS_PAUSED
	}

	if _, err := tx.ExecContext(ctx,
		`UPDATE runs SET status = ?, worker_id = CASE WHEN ? != '' THEN ? ELSE worker_id END,
		 error_message = ?, finished_at_ms = ?, pause_reason = ?, pause_detail = ?, goal_unverified_reason = ?, encrypted_options = '', dispatched = 1 WHERE id = ?`,
		int32(finalStatus), workerID, workerID, commit.ErrorMessage, now,
		int32(pauseReason), pauseDetail, commit.GoalUnverifiedReason, commit.RunId,
	); err != nil {
		return nil, err
	}

	// Older workers return exactly the pre-input history on setup failure.
	// Preserve the admitted input in that case, but allow real compactions
	// and partial progress to replace the snapshot.
	restoreDeduplicatedCommitImages(commit)
	n := len(commit.FinalMessages)
	staleBase := finalStatus == v1.RunStatus_RUN_STATUS_FAILED && len(detail.Messages) == n+1 &&
		detail.Messages[n].GetRole() == "user" && sameHistory(detail.Messages[:n], commit.FinalMessages)
	if n > 0 && !staleBase {
		detail.Archive = append(detail.Archive, commit.ArchiveDelta...)
		detail.Messages = commit.FinalMessages
	}
	if len(commit.GoalReviews) > 0 {
		detail.GoalReviews = append(detail.GoalReviews, commit.GoalReviews...)
	}
	if len(commit.GoalReviewEntries) > 0 {
		for _, entry := range commit.GoalReviewEntries {
			if entry == nil {
				continue
			}
			cl := proto.Clone(entry).(*v1.GoalReviewEntry)
			if cl.RunId == "" {
				cl.RunId = commit.RunId
			}
			if cl.CreatedAtUnixMs == 0 {
				cl.CreatedAtUnixMs = now
			}
			detail.GoalReviewEntries = append(detail.GoalReviewEntries, cl)
		}
	}
	sessionGoalVersion, gvErr := readSessionGoalVersionTx(ctx, tx, sessionID)
	if gvErr == nil && runGoalVersion == sessionGoalVersion && commit.GoalStatus != v1.GoalStatus_GOAL_STATUS_UNSPECIFIED && detail.Summary.GoalCondition != "" {
		detail.Summary.GoalStatus = commit.GoalStatus
		if commit.GoalStatus == v1.GoalStatus_GOAL_STATUS_MET {
			detail.Summary.GoalPaused = false
			detail.Summary.LastGoalUnverifiedReason = ""
		}
	}
	if commit.ReplaceTodos || len(commit.FinalTodos) != 0 {
		detail.Todos = commit.FinalTodos
	}
	settleStoppedTodos(detail.Todos, finalStatus)
	// The tunnel strips unverified empty outcomes. Only a complete capture
	// replaces the snapshot, independently of push or model success. Missing
	// outcomes (capture failed, setup, scratch or compaction) preserve it.
	if git := commit.GitOutcome; git != nil && (git.UncommittedDiffPatch != "" || (git.HeadSha != "" && len(git.ChangedFiles) == 0)) {
		if _, err := tx.ExecContext(ctx, `INSERT INTO session_git_captures(session_id, run_id) VALUES(?, ?)
			ON CONFLICT(session_id) DO UPDATE SET run_id=excluded.run_id`, sessionID, commit.RunId); err != nil {
			return nil, err
		}
		detail.LatestDiffPatch = git.UncommittedDiffPatch
		detail.LastPushError = git.PushError
	} else if git := commit.GitOutcome; git != nil && git.PushError != "" {
		detail.LastPushError = git.PushError
	}
	if len(commit.Checkpoints) > 0 || len(commit.CheckpointBlobs) > 0 {
		if err := saveCheckpointsTx(ctx, tx, sessionID, commit.RunId, commit.Checkpoints, commit.CheckpointBlobs, now); err != nil {
			return nil, err
		}
	}
	detail.UsageRecords = appendUniqueUsageRecords(detail.UsageRecords, commit.UsageRecords, commit.RunId, sessionID)
	detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, commit.ActivityLogs, commit.RunId, sessionID)
	detail.FileChanges = append(detail.FileChanges, commit.FileChanges...)
	detail.Summary.LastRunStatus = finalStatus
	detail.Summary.LastPauseReason = pauseReason
	detail.Summary.LastPauseDetail = pauseDetail
	detail.Summary.LastGoalUnverifiedReason = commit.GoalUnverifiedReason
	detail.Summary.MessageCount = int32(len(detail.Messages))
	detail.Summary.UpdatedAtUnixMs = now
	detail.Summary.WarmWorkerId = workerID
	if err := queueResults(ctx, tx, detail, commit, finalStatus); err != nil {
		return nil, err
	}
	next, err := finishTurn(ctx, tx, detail)
	if err != nil {
		return nil, err
	}
	if finalStatus == v1.RunStatus_RUN_STATUS_COMPLETED {
		detail.Summary.PlanPendingApproval = computePlanPendingApproval(detail)
	} else {
		detail.Summary.PlanPendingApproval = false
	}
	newRaw, err := marshalJSON(detail)
	if err != nil {
		return nil, err
	}
	sumRaw, err := marshalSessionSummaryJSON(detail)
	if err != nil {
		return nil, err
	}
	warmExp := int64(0)
	if workerID != "" && warmTTLms > 0 {
		warmExp = now + warmTTLms
	}
	if _, err = tx.ExecContext(ctx,
		`UPDATE sessions SET detail_json = ?, summary_json = ?, warm_worker_id = ?, warm_expires_at_ms = ?, updated_at_ms = ? WHERE id = ?`,
		newRaw, sumRaw, workerID, warmExp, now, sessionID); err != nil {
		return nil, err
	}

	// Optimistic MemoryMutation merge: never silently drop concurrent edits.
	var memWrites uint32
	for _, mut := range commit.MemoryMutations {
		if mut == nil || mut.Item == nil || mut.Item.Slug == "" {
			continue
		}
		switch mut.Op {
		case v1.MemoryMutationOp_MEMORY_MUTATION_OP_DELETE:
			var delVer uint64
			if qerr := tx.QueryRowContext(ctx, `SELECT version FROM memories WHERE project_id = ? AND slug = ?`, projectID, mut.Item.Slug).Scan(&delVer); qerr == nil && delVer > 0 {
				if err := bumpMemoryNextVersionTx(ctx, tx, projectID, delVer); err != nil {
					return nil, err
				}
			}
			if mut.ExpectedVersion > 0 {
				_, err = tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ? AND slug = ? AND version = ?`,
					projectID, mut.Item.Slug, mut.ExpectedVersion)
			} else {
				_, err = tx.ExecContext(ctx, `DELETE FROM memories WHERE project_id = ? AND slug = ?`,
					projectID, mut.Item.Slug)
			}
			if err != nil {
				return nil, err
			}
		case v1.MemoryMutationOp_MEMORY_MUTATION_OP_UPSERT:
			var curVer uint64
			rowErr := tx.QueryRowContext(ctx, `SELECT version FROM memories WHERE project_id = ? AND slug = ?`,
				projectID, mut.Item.Slug).Scan(&curVer)
			item := proto.Clone(mut.Item).(*v1.MemoryItem)
			item.UpdatedAtUnixMs = now
			if errors.Is(rowErr, sql.ErrNoRows) {
				// New slug (or deleted-and-recreated): allocate monotonic version.
			} else if rowErr == nil {
				if mut.ExpectedVersion != curVer {
					// Preserve both concurrent edits (including concurrent creates with expected_version == 0).
					item.Slug = fmt.Sprintf("%s-conflict-%s", item.Slug, uuid.NewString()[:6])
				}
			} else {
				return nil, rowErr
			}
			ver, err := allocNextMemoryVersionTx(ctx, tx, projectID)
			if err != nil {
				return nil, err
			}
			item.Version = ver
			mraw, err := marshalJSON(item)
			if err != nil {
				return nil, err
			}
			if _, err := tx.ExecContext(ctx,
				`INSERT INTO memories(project_id, slug, version, proto_json, updated_at_ms)
				 VALUES(?, ?, ?, ?, ?)
				 ON CONFLICT(project_id, slug) DO UPDATE SET version=excluded.version, proto_json=excluded.proto_json, updated_at_ms=excluded.updated_at_ms`,
				projectID, item.Slug, item.Version, mraw, now,
			); err != nil {
				return nil, err
			}
			memWrites++
		}
	}
	if memWrites > 0 {
		if err := incrementMemoryWritesTx(ctx, tx, projectID, memWrites); err != nil {
			return nil, err
		}
	}

	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return next, nil
}

// --- Artifacts ---

func (s *SQLiteStore) SaveArtifact(ctx context.Context, meta *v1.ArtifactMeta, storagePath string) error {
	raw, err := marshalJSON(meta)
	if err != nil {
		return err
	}
	result, err := s.db.ExecContext(ctx,
		`INSERT INTO artifacts(id, run_id, proto_json, storage_path, expires_at_ms) VALUES(?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING`,
		meta.Id, meta.RunId, raw, storagePath, meta.ExpiresAtUnixMs,
	)
	if err != nil {
		return err
	}
	n, err := result.RowsAffected()
	if err == nil && n == 0 {
		return ErrArtifactExists
	}
	return err
}

func (s *SQLiteStore) ListArtifacts(ctx context.Context, sessionID, runID string) ([]*v1.ArtifactMeta, error) {
	if sessionID == "" && runID == "" {
		return nil, errors.New("session_id or run_id required")
	}
	now := time.Now().UnixMilli()
	var (
		rows *sql.Rows
		err  error
	)
	if runID != "" {
		rows, err = s.db.QueryContext(ctx, `SELECT a.proto_json FROM committed_artifacts c
        JOIN artifacts a ON a.id=c.artifact_id JOIN runs r ON r.id=c.run_id
        JOIN sessions s ON s.id=r.session_id
        WHERE (?='' OR r.session_id=?) AND r.id=? AND a.expires_at_ms>?
        ORDER BY r.started_at_ms DESC, c.rowid DESC`, sessionID, sessionID, runID, now)
	} else {
		rows, err = s.db.QueryContext(ctx, `
		SELECT proto_json FROM (
			SELECT a.id AS artifact_id, a.proto_json, r.started_at_ms AS sort_ts, c.rowid AS sort_ord
			FROM committed_artifacts c
			JOIN artifacts a ON a.id=c.artifact_id
			JOIN runs r ON r.id=c.run_id
			JOIN sessions s ON s.id=r.session_id
			WHERE r.session_id=? AND a.expires_at_ms>?
			UNION ALL
			SELECT a.id AS artifact_id, a.proto_json, sar.copied_at_ms AS sort_ts, sar.rowid AS sort_ord
			FROM session_artifact_refs sar
			JOIN artifacts a ON a.id=sar.artifact_id
			WHERE sar.session_id=? AND a.expires_at_ms>?
		)
		GROUP BY artifact_id
		ORDER BY MAX(sort_ts) DESC, MAX(sort_ord) DESC`, sessionID, now, sessionID, now)
	}
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	list := make([]*v1.ArtifactMeta, 0)
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var meta v1.ArtifactMeta
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &meta); err != nil {
			return nil, err
		}
		list = append(list, &meta)
	}
	return list, rows.Err()
}

func (s *SQLiteStore) GetArtifact(ctx context.Context, artifactID string) (*StoredArtifact, error) {
	var raw, path string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, storage_path FROM artifacts WHERE id = ?`, artifactID).Scan(&raw, &path)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var meta v1.ArtifactMeta
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &meta); err != nil {
		return nil, err
	}
	return &StoredArtifact{Meta: &meta, StoragePath: path}, nil
}

// --- Cluster Compute Configs ---

func (s *SQLiteStore) UpsertSshHost(ctx context.Context, host *v1.SshHostConfig, encryptedPrivKey, encryptedPass *string) (*v1.SshHostConfig, error) {
	clone := proto.Clone(host).(*v1.SshHostConfig)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	if clone.Port == 0 {
		clone.Port = 22
	}
	priv, pass := "", ""
	if existing, err := s.GetSshHost(ctx, clone.Id); err == nil {
		priv = existing.EncryptedPrivateKey
		pass = existing.EncryptedPassword
	}
	if encryptedPrivKey != nil {
		priv = *encryptedPrivKey
	}
	if encryptedPass != nil {
		pass = *encryptedPass
	}
	clone.HasPrivateKey = priv != ""
	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx,
		`INSERT INTO ssh_hosts(id, proto_json, encrypted_private_key, encrypted_password)
		 VALUES(?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_private_key=excluded.encrypted_private_key, encrypted_password=excluded.encrypted_password`,
		clone.Id, raw, priv, pass,
	)
	return clone, err
}

func (s *SQLiteStore) GetSshHost(ctx context.Context, id string) (*StoredSshHost, error) {
	var raw, priv, pass string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_private_key, encrypted_password FROM ssh_hosts WHERE id = ?`, id).Scan(&raw, &priv, &pass)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var h v1.SshHostConfig
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &h); err != nil {
		return nil, err
	}
	h.HasPrivateKey = priv != ""
	return &StoredSshHost{Host: &h, EncryptedPrivateKey: priv, EncryptedPassword: pass}, nil
}

func (s *SQLiteStore) ListSshHosts(ctx context.Context) ([]*v1.SshHostConfig, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json, encrypted_private_key FROM ssh_hosts ORDER BY id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.SshHostConfig
	for rows.Next() {
		var raw, priv string
		if err := rows.Scan(&raw, &priv); err != nil {
			return nil, err
		}
		var h v1.SshHostConfig
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &h); err != nil {
			return nil, err
		}
		h.HasPrivateKey = priv != ""
		out = append(out, &h)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) DeleteSshHost(ctx context.Context, id string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM ssh_hosts WHERE id = ?`, id)
	return err
}

func (s *SQLiteStore) UpsertK8SCluster(ctx context.Context, c *v1.K8SClusterConfig, encryptedKubeconfig *string) (*v1.K8SClusterConfig, error) {
	clone := proto.Clone(c).(*v1.K8SClusterConfig)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	if clone.Namespace == "" {
		clone.Namespace = "default"
	}
	clone.UpdatedAtUnixMs = time.Now().UnixMilli()
	kc := ""
	if existing, err := s.GetK8SCluster(ctx, clone.Id); err == nil {
		kc = existing.EncryptedKubeconfig
	}
	if encryptedKubeconfig != nil {
		kc = *encryptedKubeconfig
	}
	clone.HasKubeconfig = kc != ""
	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx,
		`INSERT INTO k8s_clusters(id, proto_json, encrypted_kubeconfig) VALUES(?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_kubeconfig=excluded.encrypted_kubeconfig`,
		clone.Id, raw, kc,
	)
	return clone, err
}

func (s *SQLiteStore) GetK8SCluster(ctx context.Context, id string) (*StoredK8SCluster, error) {
	var raw, kc string
	err := s.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_kubeconfig FROM k8s_clusters WHERE id = ?`, id).Scan(&raw, &kc)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var c v1.K8SClusterConfig
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &c); err != nil {
		return nil, err
	}
	c.HasKubeconfig = kc != ""
	return &StoredK8SCluster{Cluster: &c, EncryptedKubeconfig: kc}, nil
}

func (s *SQLiteStore) ListK8SClusters(ctx context.Context) ([]*v1.K8SClusterConfig, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT proto_json, encrypted_kubeconfig FROM k8s_clusters ORDER BY id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.K8SClusterConfig
	for rows.Next() {
		var raw, kc string
		if err := rows.Scan(&raw, &kc); err != nil {
			return nil, err
		}
		var c v1.K8SClusterConfig
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &c); err != nil {
			return nil, err
		}
		c.HasKubeconfig = kc != ""
		out = append(out, &c)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) DeleteK8SCluster(ctx context.Context, id string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM k8s_clusters WHERE id = ?`, id)
	return err
}

func (s *SQLiteStore) UpsertEnvTemplate(ctx context.Context, t *v1.EnvTemplate) (*v1.EnvTemplate, error) {
	clone := proto.Clone(t).(*v1.EnvTemplate)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	clone.UpdatedAtUnixMs = time.Now().UnixMilli()
	raw, err := marshalJSON(clone)
	if err != nil {
		return nil, err
	}
	_, err = s.db.ExecContext(ctx,
		`INSERT INTO env_templates(id, cluster_id, proto_json) VALUES(?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET cluster_id=excluded.cluster_id, proto_json=excluded.proto_json`,
		clone.Id, clone.ClusterId, raw,
	)
	return clone, err
}

func (s *SQLiteStore) ListEnvTemplates(ctx context.Context, clusterID string) ([]*v1.EnvTemplate, error) {
	rows, err := s.db.QueryContext(ctx,
		`SELECT proto_json FROM env_templates WHERE (? = '' OR cluster_id = ?) ORDER BY id ASC`,
		clusterID, clusterID,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.EnvTemplate
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var t v1.EnvTemplate
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &t); err != nil {
			return nil, err
		}
		out = append(out, &t)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) DeleteEnvTemplate(ctx context.Context, id string) error {
	_, err := s.db.ExecContext(ctx, `DELETE FROM env_templates WHERE id = ?`, id)
	return err
}
