use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use harness_proto::harness::v1::{
    content_block, ChatMessage, ExecutionPolicy, InterruptRequest, McpServerSpec, MemoryItem,
    ModelEndpoint, ModelProfile, PermissionMode, Project, ProviderKind, RunEvent, RunRecord,
    RunStatus, SandboxPolicy, SessionDetail, SessionSummary, SkillBundle, TaskCommitBundle,
};
use prost::Message;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

pub struct LocalStore {
    conn: Mutex<Connection>,
    pub default_workspace_dir: PathBuf,
}

impl LocalStore {
    pub fn open(db_path: &Path, default_workspace_dir: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir_all(&default_workspace_dir).map_err(|e| e.to_string())?;

        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600));
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS projects (
                 id TEXT PRIMARY KEY,
                 json TEXT NOT NULL,
                 git_secret TEXT NOT NULL DEFAULT '',
                 updated_at_ms INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 json TEXT NOT NULL,
                 updated_at_ms INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS model_profiles (
                 id TEXT PRIMARY KEY,
                 json TEXT NOT NULL,
                 api_key TEXT NOT NULL DEFAULT '',
                 is_default INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS memories (
                 project_id TEXT NOT NULL,
                 slug TEXT NOT NULL,
                 version INTEGER NOT NULL,
                 json TEXT NOT NULL,
                 updated_at_ms INTEGER NOT NULL,
                 PRIMARY KEY (project_id, slug)
             );
             CREATE TABLE IF NOT EXISTS skills (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL DEFAULT '',
                 scope TEXT NOT NULL DEFAULT 'global',
                 blob BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS mcp_servers (
                 id TEXT PRIMARY KEY,
                 json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS runs (
                 id TEXT PRIMARY KEY,
                 session_id TEXT NOT NULL,
                 project_id TEXT NOT NULL,
                 status INTEGER NOT NULL,
                 error_message TEXT NOT NULL DEFAULT '',
                 started_at_ms INTEGER NOT NULL,
                 finished_at_ms INTEGER NOT NULL DEFAULT 0,
                 latest_seq INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS run_events (
                 run_id TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 blob BLOB NOT NULL,
                 PRIMARY KEY (run_id, seq)
             );
             CREATE TABLE IF NOT EXISTS pending_interrupts (
                 interrupt_id TEXT PRIMARY KEY,
                 run_id TEXT NOT NULL,
                 session_id TEXT NOT NULL,
                 json TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;

        let store = Self {
            conn: Mutex::new(conn),
            default_workspace_dir,
        };
        store.seed_defaults()?;
        Ok(store)
    }

    fn seed_defaults(&self) -> Result<(), String> {
        let now = now_ms();
        let proj_count: i64 = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))
                .map_err(|e| e.to_string())?
        };
        if proj_count == 0 {
            let def_proj = Project {
                id: "default".to_string(),
                tenant_id: "local".to_string(),
                name: "本机默认工作区".to_string(),
                local_dir_path: self.default_workspace_dir.to_string_lossy().into_owned(),
                created_at_unix_ms: now,
                updated_at_unix_ms: now,
                default_policy: Some(ExecutionPolicy {
                    permission_mode: PermissionMode::Ask as i32,
                    max_rounds: 40,
                    interrupt_timeout_sec: 1800,
                    max_artifact_bytes: 1024 * 1024 * 1024,
                    checkpoints_enabled: true,
                    sandbox: Some(SandboxPolicy {
                        enabled: true,
                        allow_network: false,
                        extra_writable_paths: Vec::new(),
                        protected_write_paths: Vec::new(),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let _ = self.upsert_project(def_proj, None)?;
        }

        let prof_count: i64 = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.query_row("SELECT COUNT(*) FROM model_profiles", [], |r| r.get(0))
                .map_err(|e| e.to_string())?
        };
        if prof_count == 0 {
            let presets = vec![
                ModelProfile {
                    id: "deepseek-chat".to_string(),
                    name: "DeepSeek Chat".to_string(),
                    kind: ProviderKind::OpenaiCompatible as i32,
                    base_url: "https://api.deepseek.com/v1".to_string(),
                    model: "deepseek-chat".to_string(),
                    stream: true,
                    is_default: true,
                    ..Default::default()
                },
                ModelProfile {
                    id: "openai-responses".to_string(),
                    name: "OpenAI GPT-4.1 (Responses)".to_string(),
                    kind: ProviderKind::OpenaiResponses as i32,
                    base_url: "https://api.openai.com/v1".to_string(),
                    model: "gpt-4.1".to_string(),
                    stream: true,
                    ..Default::default()
                },
                ModelProfile {
                    id: "claude-sonnet".to_string(),
                    name: "Anthropic Claude Sonnet".to_string(),
                    kind: ProviderKind::Anthropic as i32,
                    base_url: "https://api.anthropic.com".to_string(),
                    model: "claude-sonnet-4-5".to_string(),
                    stream: true,
                    ..Default::default()
                },
            ];
            for p in presets {
                let _ = self.upsert_model_profile(p, None)?;
            }
        }
        Ok(())
    }

    pub fn upsert_project(
        &self,
        mut proj: Project,
        git_secret: Option<String>,
    ) -> Result<Project, String> {
        let now = now_ms();
        if proj.id.is_empty() {
            proj.id = Uuid::new_v4().to_string();
        }
        if proj.created_at_unix_ms == 0 {
            proj.created_at_unix_ms = now;
        }
        proj.updated_at_unix_ms = now;

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing_secret: Option<String> = conn
            .query_row(
                "SELECT git_secret FROM projects WHERE id = ?1",
                params![proj.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let secret = git_secret.or(existing_secret).unwrap_or_default();
        proj.has_git_secret = !secret.is_empty();

        let raw = serde_json::to_string(&proj).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO projects(id, json, git_secret, updated_at_ms) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET json=excluded.json, git_secret=excluded.git_secret, updated_at_ms=excluded.updated_at_ms",
            params![proj.id, raw, secret, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(proj)
    }

    pub fn get_project(&self, project_id: &str) -> Result<Option<(Project, String)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT json, git_secret FROM projects WHERE id = ?1",
                params![project_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match row {
            Some((raw, secret)) => {
                let mut p: Project = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                p.has_git_secret = !secret.is_empty();
                Ok(Some((p, secret)))
            }
            None => Ok(None),
        }
    }

    pub fn list_projects(&self) -> Result<Vec<Project>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT json, git_secret FROM projects ORDER BY updated_at_ms DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            let (raw, sec) = row.map_err(|e| e.to_string())?;
            if let Ok(mut p) = serde_json::from_str::<Project>(&raw) {
                p.has_git_secret = !sec.is_empty();
                out.push(p);
            }
        }
        Ok(out)
    }

    pub fn delete_project(&self, project_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM projects WHERE id = ?1", params![project_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_session(&self, project_id: &str, title: &str) -> Result<SessionDetail, String> {
        let now = now_ms();
        let pid = if project_id.trim().is_empty() {
            "default"
        } else {
            project_id.trim()
        };
        let t = if title.trim().is_empty() {
            "新会话"
        } else {
            title.trim()
        };
        let detail = SessionDetail {
            summary: Some(SessionSummary {
                id: Uuid::new_v4().to_string(),
                project_id: pid.to_string(),
                title: t.to_string(),
                created_at_unix_ms: now,
                updated_at_unix_ms: now,
                ..Default::default()
            }),
            ..Default::default()
        };
        let raw = serde_json::to_string(&detail).map_err(|e| e.to_string())?;
        let id = detail
            .summary
            .as_ref()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO sessions(id, project_id, json, updated_at_ms) VALUES(?1, ?2, ?3, ?4)",
            params![id, pid, raw, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(detail)
    }

    pub fn get_session(&self, session_id: &str) -> Result<Option<SessionDetail>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw_opt: Option<String> = conn
            .query_row(
                "SELECT json FROM sessions WHERE id = ?1",
                params![session_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(raw) = raw_opt else {
            return Ok(None);
        };
        let mut detail: SessionDetail = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT json FROM pending_interrupts WHERE session_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        detail.pending_interrupts.clear();
        for r in rows.flatten() {
            if let Ok(ireq) = serde_json::from_str::<InterruptRequest>(&r) {
                detail.pending_interrupts.push(ireq);
            }
        }
        Ok(Some(detail))
    }

    pub fn list_sessions(&self, project_id: &str) -> Result<Vec<SessionSummary>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT json FROM sessions WHERE (?1 = '' OR project_id = ?1) ORDER BY updated_at_ms DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![project_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            if let Ok(d) = serde_json::from_str::<SessionDetail>(&r) {
                if let Some(mut s) = d.summary {
                    s.message_count = i32::try_from(d.messages.len()).unwrap_or(0);
                    out.push(s);
                }
            }
        }
        Ok(out)
    }

    pub fn update_session_title(
        &self,
        session_id: &str,
        title: &str,
    ) -> Result<Option<SessionSummary>, String> {
        let Some(mut d) = self.get_session(session_id)? else {
            return Ok(None);
        };
        let now = now_ms();
        if let Some(s) = d.summary.as_mut() {
            s.title = title.to_string();
            s.updated_at_unix_ms = now;
        }
        let raw = serde_json::to_string(&d).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE sessions SET json = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![raw, now, session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(d.summary)
    }

    pub fn mark_session_turn_started(
        &self,
        session_id: &str,
        run_id: &str,
        user_msg: &ChatMessage,
    ) -> Result<(), String> {
        let Some(mut d) = self.get_session(session_id)? else {
            return Ok(());
        };
        let now = now_ms();
        if let Some(s) = d.summary.as_mut() {
            s.active_run_id = run_id.to_string();
            s.last_run_status = RunStatus::Running as i32;
            s.updated_at_unix_ms = now;
            if s.title == "新会话" {
                for b in &user_msg.blocks {
                    if let Some(content_block::Kind::Text(t)) = &b.kind {
                        let one_line = t.replace('\n', " ");
                        let trimmed = one_line.trim();
                        if !trimmed.is_empty() {
                            s.title = trimmed.chars().take(24).collect();
                            break;
                        }
                    }
                }
            }
        }
        let raw = serde_json::to_string(&d).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE sessions SET json = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![raw, now, session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_model_profile(
        &self,
        mut prof: ModelProfile,
        api_key: Option<String>,
    ) -> Result<ModelProfile, String> {
        if prof.id.is_empty() {
            prof.id = Uuid::new_v4().to_string();
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing: Option<(String, String)> = conn
            .query_row(
                "SELECT json, api_key FROM model_profiles WHERE id = ?1",
                params![prof.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let final_key = match api_key {
            Some(k) => {
                prof.masked_api_key = mask_secret(&k);
                k
            }
            None => {
                if let Some((old_raw, old_k)) = existing {
                    if let Ok(old_p) = serde_json::from_str::<ModelProfile>(&old_raw) {
                        prof.masked_api_key = old_p.masked_api_key;
                    }
                    old_k
                } else {
                    String::new()
                }
            }
        };
        prof.has_api_key = !final_key.is_empty();

        if prof.is_default {
            let mut stmt = conn
                .prepare("SELECT id, json FROM model_profiles WHERE is_default = 1 AND id != ?1")
                .map_err(|e| e.to_string())?;
            let others: Vec<(String, String)> = stmt
                .query_map(params![prof.id], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            for (oid, oraw) in others {
                if let Ok(mut op) = serde_json::from_str::<ModelProfile>(&oraw) {
                    op.is_default = false;
                    if let Ok(nraw) = serde_json::to_string(&op) {
                        let _ = conn.execute(
                            "UPDATE model_profiles SET json = ?1, is_default = 0 WHERE id = ?2",
                            params![nraw, oid],
                        );
                    }
                }
            }
        }

        let raw = serde_json::to_string(&prof).map_err(|e| e.to_string())?;
        let def_int = i32::from(prof.is_default);
        conn.execute(
            "INSERT INTO model_profiles(id, json, api_key, is_default) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET json=excluded.json, api_key=excluded.api_key, is_default=excluded.is_default",
            params![prof.id, raw, final_key, def_int],
        )
        .map_err(|e| e.to_string())?;
        Ok(prof)
    }

    pub fn list_model_profiles(&self) -> Result<Vec<ModelProfile>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT json, api_key FROM model_profiles ORDER BY is_default DESC, id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(mut p) = serde_json::from_str::<ModelProfile>(&row.0) {
                p.has_api_key = !row.1.is_empty();
                out.push(p);
            }
        }
        Ok(out)
    }

    pub fn resolve_model_endpoint(&self, profile_id: &str) -> Result<ModelEndpoint, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, String)> = if !profile_id.trim().is_empty() {
            conn.query_row(
                "SELECT json, api_key FROM model_profiles WHERE id = ?1",
                params![profile_id.trim()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        } else {
            None
        };
        let (raw, api_key) = match row {
            Some(pair) => pair,
            None => conn
                .query_row(
                    "SELECT json, api_key FROM model_profiles ORDER BY is_default DESC, id ASC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|_| "尚未配置任何模型 Profile".to_string())?,
        };
        let p: ModelProfile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        Ok(ModelEndpoint {
            profile_id: p.id,
            name: p.name,
            kind: p.kind,
            base_url: p.base_url,
            api_key,
            model: p.model,
            max_tokens: p.max_tokens,
            temperature: p.temperature,
            stream: p.stream,
            use_max_completion_tokens: p.use_max_completion_tokens,
            extra_headers: p.extra_headers,
            reasoning_effort: p.reasoning_effort,
        })
    }

    pub fn delete_model_profile(&self, profile_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM model_profiles WHERE id = ?1",
            params![profile_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_memories(&self, project_id: &str) -> Result<Vec<MemoryItem>, String> {
        let pid = if project_id.is_empty() {
            "default"
        } else {
            project_id
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT json FROM memories WHERE project_id = ?1 ORDER BY updated_at_ms DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![pid], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            if let Ok(m) = serde_json::from_str::<MemoryItem>(&r) {
                out.push(m);
            }
        }
        Ok(out)
    }

    pub fn upsert_memory(
        &self,
        project_id: &str,
        mut item: MemoryItem,
    ) -> Result<MemoryItem, String> {
        let pid = if project_id.is_empty() {
            "default"
        } else {
            project_id
        };
        let now = now_ms();
        if item.slug.is_empty() {
            item.slug = Uuid::new_v4().simple().to_string()[..8].to_string();
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cur_ver: u64 = conn
            .query_row(
                "SELECT version FROM memories WHERE project_id = ?1 AND slug = ?2",
                params![pid, item.slug],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|v| u64::try_from(v).ok())
            .unwrap_or(0);
        item.version = cur_ver + 1;
        item.updated_at_unix_ms = now;
        let raw = serde_json::to_string(&item).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO memories(project_id, slug, version, json, updated_at_ms) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_id, slug) DO UPDATE SET version=excluded.version, json=excluded.json, updated_at_ms=excluded.updated_at_ms",
            params![pid, item.slug, i64::try_from(item.version).unwrap_or(1), raw, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(item)
    }

    pub fn delete_memory(&self, project_id: &str, slug: &str) -> Result<(), String> {
        let pid = if project_id.is_empty() {
            "default"
        } else {
            project_id
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM memories WHERE project_id = ?1 AND slug = ?2",
            params![pid, slug],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_skills(&self, project_id: &str) -> Result<Vec<SkillBundle>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT blob FROM skills WHERE scope = 'global' OR project_id = ?1 OR ?1 = '' ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![project_id], |r| r.get::<_, Vec<u8>>(0))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for blob in rows.flatten() {
            if let Ok(sk) = SkillBundle::decode(blob.as_slice()) {
                out.push(sk);
            }
        }
        Ok(out)
    }

    pub fn upsert_skill(
        &self,
        project_id: &str,
        mut sk: SkillBundle,
    ) -> Result<SkillBundle, String> {
        if sk.id.is_empty() {
            sk.id = Uuid::new_v4().to_string();
        }
        if sk.scope.is_empty() {
            sk.scope = if project_id.is_empty() {
                "global".to_string()
            } else {
                "project".to_string()
            };
        }
        let blob = sk.encode_to_vec();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO skills(id, project_id, scope, blob) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET project_id=excluded.project_id, scope=excluded.scope, blob=excluded.blob",
            params![sk.id, project_id, sk.scope, blob],
        )
        .map_err(|e| e.to_string())?;
        Ok(sk)
    }

    pub fn delete_skill(&self, skill_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM skills WHERE id = ?1", params![skill_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_mcp_servers(&self) -> Result<Vec<McpServerSpec>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT json FROM mcp_servers ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            if let Ok(m) = serde_json::from_str::<McpServerSpec>(&r) {
                out.push(m);
            }
        }
        Ok(out)
    }

    pub fn upsert_mcp_server(&self, mut spec: McpServerSpec) -> Result<McpServerSpec, String> {
        if spec.id.is_empty() {
            spec.id = Uuid::new_v4().to_string();
        }
        let raw = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO mcp_servers(id, json) VALUES(?1, ?2) ON CONFLICT(id) DO UPDATE SET json=excluded.json",
            params![spec.id, raw],
        )
        .map_err(|e| e.to_string())?;
        Ok(spec)
    }

    pub fn delete_mcp_server(&self, mcp_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM mcp_servers WHERE id = ?1", params![mcp_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_run(&self, rec: &RunRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO runs(id, session_id, project_id, status, error_message, started_at_ms, finished_at_ms, latest_seq)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                rec.run_id,
                rec.session_id,
                rec.project_id,
                rec.status,
                rec.error_message,
                rec.started_at_unix_ms,
                rec.finished_at_unix_ms,
                i64::try_from(rec.latest_seq).unwrap_or(0)
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn append_run_event(&self, ev: &RunEvent) -> Result<(), String> {
        let blob = ev.encode_to_vec();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let seq_i64 = i64::try_from(ev.seq).unwrap_or(0);
        conn.execute(
            "INSERT OR IGNORE INTO run_events(run_id, seq, blob) VALUES(?1, ?2, ?3)",
            params![ev.run_id, seq_i64, blob],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE runs SET latest_seq = MAX(latest_seq, ?1) WHERE id = ?2",
            params![seq_i64, ev.run_id],
        )
        .map_err(|e| e.to_string())?;

        match &ev.payload {
            Some(harness_proto::harness::v1::run_event::Payload::InterruptRaised(ireq)) => {
                if let Ok(raw) = serde_json::to_string(ireq) {
                    let _ = conn.execute(
                        "INSERT OR REPLACE INTO pending_interrupts(interrupt_id, run_id, session_id, json) VALUES(?1, ?2, ?3, ?4)",
                        params![ireq.interrupt_id, ireq.run_id, ireq.session_id, raw],
                    );
                }
            }
            Some(harness_proto::harness::v1::run_event::Payload::InterruptResolved(ires)) => {
                let _ = conn.execute(
                    "DELETE FROM pending_interrupts WHERE interrupt_id = ?1",
                    params![ires.interrupt_id],
                );
            }
            Some(harness_proto::harness::v1::run_event::Payload::StatusChanged(sc)) => {
                let _ = conn.execute(
                    "UPDATE runs SET status = ?1 WHERE id = ?2",
                    params![sc.status, ev.run_id],
                );
            }
            _ => {}
        }
        Ok(())
    }

    pub fn list_run_events_after(&self, run_id: &str, after_seq: u64) -> Result<Vec<RunEvent>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT blob FROM run_events WHERE run_id = ?1 AND seq > ?2 ORDER BY seq ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![run_id, i64::try_from(after_seq).unwrap_or(0)],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for blob in rows.flatten() {
            if let Ok(ev) = RunEvent::decode(blob.as_slice()) {
                out.push(ev);
            }
        }
        Ok(out)
    }

    pub fn get_run(&self, run_id: &str) -> Result<Option<RunRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, session_id, project_id, status, error_message, started_at_ms, finished_at_ms, latest_seq FROM runs WHERE id = ?1",
            params![run_id],
            |r| {
                Ok(RunRecord {
                    run_id: r.get(0)?,
                    session_id: r.get(1)?,
                    project_id: r.get(2)?,
                    worker_id: "local".to_string(),
                    status: r.get(3)?,
                    error_message: r.get(4)?,
                    started_at_unix_ms: r.get(5)?,
                    finished_at_unix_ms: r.get(6)?,
                    latest_seq: u64::try_from(r.get::<_, i64>(7).unwrap_or(0)).unwrap_or(0),
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_runs(&self, session_id: &str, limit: i32) -> Result<Vec<RunRecord>, String> {
        let lim = if limit <= 0 { 50 } else { limit };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, project_id, status, error_message, started_at_ms, finished_at_ms, latest_seq
                 FROM runs WHERE (?1 = '' OR session_id = ?1) ORDER BY started_at_ms DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id, lim], |r| {
                Ok(RunRecord {
                    run_id: r.get(0)?,
                    session_id: r.get(1)?,
                    project_id: r.get(2)?,
                    worker_id: "local".to_string(),
                    status: r.get(3)?,
                    error_message: r.get(4)?,
                    started_at_unix_ms: r.get(5)?,
                    finished_at_unix_ms: r.get(6)?,
                    latest_seq: u64::try_from(r.get::<_, i64>(7).unwrap_or(0)).unwrap_or(0),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn commit_run(&self, commit: &TaskCommitBundle) -> Result<(), String> {
        let now = now_ms();
        let status = if commit.cancelled {
            RunStatus::Cancelled
        } else if !commit.error_message.is_empty() {
            RunStatus::Failed
        } else {
            RunStatus::Completed
        };

        if let Some(mut d) = self.get_session(&commit.session_id)? {
            if !commit.final_messages.is_empty() {
                d.messages = commit.final_messages.clone();
            }
            d.todos = commit.final_todos.clone();
            if let Some(git) = &commit.git_outcome {
                d.latest_diff_patch = git.uncommitted_diff_patch.clone();
            }
            d.usage_records.extend(commit.usage_records.clone());
            d.file_changes.extend(commit.file_changes.clone());
            if let Some(s) = d.summary.as_mut() {
                if s.active_run_id == commit.run_id {
                    s.active_run_id.clear();
                }
                s.last_run_status = status as i32;
                s.message_count = i32::try_from(d.messages.len()).unwrap_or(0);
                s.updated_at_unix_ms = now;
            }
            let raw = serde_json::to_string(&d).map_err(|e| e.to_string())?;
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE sessions SET json = ?1, updated_at_ms = ?2 WHERE id = ?3",
                params![raw, now, commit.session_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE runs SET status = ?1, error_message = ?2, finished_at_ms = ?3 WHERE id = ?4",
                params![status as i32, commit.error_message, now, commit.run_id],
            )
            .map_err(|e| e.to_string())?;
            let _ = conn.execute(
                "DELETE FROM pending_interrupts WHERE run_id = ?1",
                params![commit.run_id],
            );
        }
        Ok(())
    }
}

fn mask_secret(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        String::new()
    } else if t.len() <= 6 {
        "••••••".to_string()
    } else {
        let head: String = t.chars().take(3).collect();
        let tail: String = t
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("{head}••••{tail}")
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
