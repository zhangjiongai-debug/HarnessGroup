pub mod artifacts;
pub mod browser;
pub mod checkpoints;
pub mod collaboration;
pub mod images;
pub mod mcp;
pub mod permissions;
mod release;
pub use release::ReleaseFailure;
pub mod skills;
pub mod tasks;
pub mod todos;
pub mod tool_access;
pub mod web_fetch;

use sha2::{Digest, Sha256};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dashmap::DashMap;
use harness_llm::ToolDefinition;
use harness_proto::harness::v1::{
    BrowserPageState, CheckpointRecord, FileChangeDiff, ImageRef, McpDiscovery, MemoryItem,
    MemoryMutation, MemoryMutationOp, SandboxPolicy, TodoItem, TodoStatus,
};
use harness_sandbox::{run_shell_command, ProcessRegistry, SandboxConfig};
use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::browser::BrowserManager;
use crate::checkpoints::CheckpointTracker;
use crate::mcp::McpHub;
use crate::skills::ResolvedSkill;
use crate::tool_access::{classify_tool, ToolAccessConfig};

#[derive(Debug, Clone)]
pub struct ToolExecutionOutput {
    pub content: String,
    pub is_error: bool,
    pub file_diffs: Vec<FileChangeDiff>,
    pub checkpoint: Option<CheckpointRecord>,
    pub updated_todos: Option<Vec<TodoItem>>,
    pub release_check: Option<Result<String, ReleaseFailure>>,
    pub images: Vec<ImageRef>,
    pub updated_mcp_discovery: Option<McpDiscovery>,
}

impl ToolExecutionOutput {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            file_diffs: Vec::new(),
            checkpoint: None,
            updated_todos: None,
            release_check: None,
            images: Vec::new(),
            updated_mcp_discovery: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            content: format!("Error: {}", msg.into()),
            is_error: true,
            file_diffs: Vec::new(),
            checkpoint: None,
            updated_todos: None,
            release_check: None,
            images: Vec::new(),
            updated_mcp_discovery: None,
        }
    }
}

/// Ephemeral in-memory GitHub App Installation Token passed to subprocesses ONLY via env vars.
/// Zeroized on Drop; NEVER written to disk or ~/.gitconfig.
#[derive(Default)]
pub struct EphemeralGitHubAuth {
    token: String,
    bot_name: String,
    bot_email: String,
}

impl EphemeralGitHubAuth {
    pub fn new(token: String, bot_name: String, bot_email: String) -> Option<Self> {
        let t = token.trim().to_string();
        if t.is_empty() {
            return None;
        }
        Some(Self {
            token: t,
            bot_name: bot_name.trim().to_string(),
            bot_email: bot_email.trim().to_string(),
        })
    }

    pub fn basic_auth_b64(&self) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{}", self.token))
    }

    /// Builds ephemeral subprocess env vars so gh and git HTTPS push/fetch authenticate
    /// without touching disk or ~/.gitconfig.
    pub fn subprocess_env(&self) -> Vec<(String, String)> {
        let mut envs = vec![
            ("GH_TOKEN".to_string(), self.token.clone()),
            ("GITHUB_TOKEN".to_string(), self.token.clone()),
            ("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()),
        ];
        let mut cfg_pairs: Vec<(&str, String)> = vec![(
            "http.https://github.com/.extraheader",
            format!("AUTHORIZATION: basic {}", self.basic_auth_b64()),
        )];
        if !self.bot_name.is_empty() {
            cfg_pairs.push(("user.name", self.bot_name.clone()));
        }
        if !self.bot_email.is_empty() {
            cfg_pairs.push(("user.email", self.bot_email.clone()));
        }
        envs.push(("GIT_CONFIG_COUNT".to_string(), cfg_pairs.len().to_string()));
        for (idx, (k, v)) in cfg_pairs.into_iter().enumerate() {
            envs.push((format!("GIT_CONFIG_KEY_{idx}"), k.to_string()));
            envs.push((format!("GIT_CONFIG_VALUE_{idx}"), v));
        }
        envs
    }

    /// Redacts the raw token and base64 basic auth header from any tool output before returning or logging.
    pub fn redact(&self, text: &str) -> String {
        if self.token.is_empty() || text.is_empty() {
            return text.to_string();
        }
        let b64 = self.basic_auth_b64();
        let mut out = text.replace(&self.token, "[REDACTED_GITHUB_TOKEN]");
        if !b64.is_empty() {
            out = out.replace(&b64, "[REDACTED_GITHUB_AUTH]");
        }
        out
    }
}

impl Drop for EphemeralGitHubAuth {
    fn drop(&mut self) {
        // SAFETY: zeroize the in-memory token bytes before releasing memory.
        unsafe {
            let bytes = self.token.as_bytes_mut();
            for b in bytes.iter_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
        self.token.clear();
    }
}

/// Aligns with HarnessStudio ContextCompactor.largeResultCharLimit (8,000 chars).
pub const LARGE_RESULT_CHAR_LIMIT: usize = 8_000;
/// Cap read_file output safely below LARGE_RESULT_CHAR_LIMIT to prevent double-spill loops.
pub const READ_FILE_MAX_CHARS: usize = 6_500;
const LARGE_RESULT_PREVIEW_CHARS: usize = 2_000;

/// Persists oversized tool output to runtime_dir/tool-results and returns a compact
/// head+tail preview matching HarnessStudio's <persisted-output> format.
pub fn persist_large_output(runtime_dir: &Path, label: &str, raw: &str) -> String {
    persist_output(runtime_dir, label, raw, None)
}

fn persist_output(
    runtime_dir: &Path,
    label: &str,
    raw: &str,
    client: Option<&artifacts::ArtifactClient>,
) -> String {
    if raw.chars().count() <= LARGE_RESULT_CHAR_LIMIT {
        return raw.to_string();
    }
    let out_dir = runtime_dir.join("tool-results");

    let safe_label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let client = client.filter(|_| harness_llm::experiments::enabled("63"));
    let id = Uuid::new_v4();
    let filename_id = id.simple().to_string();
    let file_name = format!(
        "{}_{}.txt",
        if safe_label.is_empty() {
            "output"
        } else {
            &safe_label
        },
        if client.is_some() {
            &filename_id
        } else {
            &filename_id[..8]
        }
    );
    let spill_path = out_dir.join(&file_name);
    let partial = out_dir.join(format!(".{file_name}.partial"));
    harness_llm::diagnostics::log_here(
        "tool_output_spill",
        serde_json::json!({
            "label": label,
            "raw_chars": raw.chars().count(),
            "raw_bytes": raw.len(),
            "raw_sha256": harness_llm::diagnostics::sha256_hex(raw.as_bytes()),
            "spill_path": spill_path.display().to_string(),
        }),
    );
    let preview = head_tail_preview(raw, LARGE_RESULT_PREVIEW_CHARS);
    // Partial writes must never be selected for delivery.
    if let Err(e) = std::fs::create_dir_all(&out_dir)
        .and_then(|_| std::fs::write(&partial, raw))
        .and_then(|_| std::fs::rename(&partial, &spill_path))
    {
        return format!("[full tool output could not be saved: {e}]\n{preview}");
    }
    let total_lines = raw.lines().count();
    let target = if let Some(client) = client {
        client.register_spill(id, spill_path, raw);
        format!("artifact://{id}")
    } else {
        spill_path.display().to_string()
    };
    format!(
        "<persisted-output>\nFull output: {target} ({total_lines} lines; use read_file with offset/limit to inspect specific line ranges)\nPreview:\n{preview}\n</persisted-output>",
    )
}

pub fn head_tail_preview(raw: &str, max_chars: usize) -> String {
    let total = raw.chars().count();
    if total <= max_chars {
        return raw.to_string();
    }
    let head_len = (max_chars * 3) / 5;
    let tail_len = max_chars.saturating_sub(head_len);
    let head: String = raw.chars().take(head_len).collect();
    let tail: String = raw.chars().skip(total.saturating_sub(tail_len)).collect();
    let omitted = total.saturating_sub(head_len + tail_len);
    format!("{head}\n... [{omitted} chars omitted] ...\n{tail}")
}

#[derive(Default)]
struct BackgroundJobs {
    running: usize,
    ready: Vec<String>,
}

pub struct ToolSuite {
    pub workspace: PathBuf,
    pub runtime_dir: PathBuf,
    pub sandbox_policy: SandboxPolicy,
    pub skills: Vec<ResolvedSkill>,
    pub mcp_hub: Arc<McpHub>,
    pub proc_registry: Arc<ProcessRegistry>,
    observations: DashMap<PathBuf, [u8; 32]>,
    todos: Mutex<Vec<TodoItem>>,
    pub tasks: Arc<tasks::Tasks>,
    pub owner: String,
    background: Arc<Mutex<BackgroundJobs>>,
    bg_notify: Arc<tokio::sync::Notify>,

    pub artifacts: Option<artifacts::ArtifactClient>,
    github_auth: Option<Arc<EphemeralGitHubAuth>>,
    mcp_status_sink: Option<Arc<dyn Fn(McpDiscovery) + Send + Sync>>,
    pub checkpoints: CheckpointTracker,
    model_name: String,
    model_accepts_images: bool,
    pub session_id: String,
    pub browser: Option<Arc<BrowserManager>>,
    browser_state_sink: Option<Arc<dyn Fn(BrowserPageState) + Send + Sync>>,
    pub tool_access: ToolAccessConfig,
    pub memory_enabled: bool,
    known_memories: Mutex<Vec<MemoryItem>>,
    memory_mutations: Mutex<Vec<MemoryMutation>>,
    pub allowed_localhost_ports: Vec<u16>,
}

impl ToolSuite {
    pub fn new(
        workspace: PathBuf,
        runtime_dir: PathBuf,
        sandbox_policy: SandboxPolicy,
        skills: Vec<ResolvedSkill>,
        initial_todos: Vec<TodoItem>,
        mcp_hub: McpHub,
        proc_registry: Arc<ProcessRegistry>,
    ) -> Self {
        let checkpoints = CheckpointTracker::new(
            workspace.clone(),
            &runtime_dir,
            String::new(),
            String::new(),
            "main".to_string(),
            false,
        );
        Self {
            workspace,
            runtime_dir,
            sandbox_policy,
            skills,
            mcp_hub: Arc::new(mcp_hub),
            proc_registry,
            observations: DashMap::new(),
            todos: Mutex::new(initial_todos),
            tasks: Arc::default(),
            owner: "main".into(),
            background: Arc::default(),
            bg_notify: Arc::new(tokio::sync::Notify::new()),

            artifacts: None,
            github_auth: None,
            mcp_status_sink: None,
            checkpoints,
            model_name: String::new(),
            model_accepts_images: true,
            session_id: String::new(),
            browser: None,
            browser_state_sink: None,
            tool_access: ToolAccessConfig::default(),
            memory_enabled: false,
            known_memories: Mutex::new(Vec::new()),
            memory_mutations: Mutex::new(Vec::new()),
            allowed_localhost_ports: Vec::new(),
        }
    }

    pub fn with_allowed_localhost_ports(mut self, ports: Vec<u16>) -> Self {
        self.allowed_localhost_ports = ports;
        self
    }

    pub fn with_memories(mut self, enabled: bool, memories: Vec<MemoryItem>) -> Self {
        self.memory_enabled = enabled;
        self.known_memories = Mutex::new(memories);
        self
    }

    pub fn drain_memory_mutations(&self) -> Vec<MemoryMutation> {
        let mut g = self
            .memory_mutations
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn current_memories(&self) -> Vec<MemoryItem> {
        self.known_memories
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn with_tool_access(mut self, cfg: ToolAccessConfig) -> Self {
        self.tool_access = cfg;
        self
    }

    pub fn with_browser<F>(
        mut self,
        session_id: String,
        browser: Arc<BrowserManager>,
        state_sink: F,
    ) -> Self
    where
        F: Fn(BrowserPageState) + Send + Sync + 'static,
    {
        self.session_id = session_id;
        self.browser = Some(browser);
        self.browser_state_sink = Some(Arc::new(state_sink));
        self
    }

    pub fn with_checkpoints(mut self, tracker: CheckpointTracker) -> Self {
        self.checkpoints = tracker;
        self
    }

    pub fn with_model_vision(mut self, model_name: String, accepts_images: bool) -> Self {
        self.model_name = model_name;
        self.model_accepts_images = accepts_images;
        self
    }

    pub fn with_github_auth(mut self, auth: Option<Arc<EphemeralGitHubAuth>>) -> Self {
        self.github_auth = auth;
        self
    }

    pub fn with_mcp_status_sink<F>(mut self, sink: F) -> Self
    where
        F: Fn(McpDiscovery) + Send + Sync + 'static,
    {
        self.mcp_status_sink = Some(Arc::new(sink));
        self
    }

    pub fn current_todos(&self) -> Vec<TodoItem> {
        self.todos.lock().map(|g| g.clone()).unwrap_or_default()
    }

    // Each child drains its own command output. The enclosing run keeps the
    // shared registry for inspection, cancellation and process cleanup.
    pub fn for_subagent(&self) -> Self {
        Self {
            workspace: self.workspace.clone(),
            runtime_dir: self.runtime_dir.clone(),
            sandbox_policy: self.sandbox_policy.clone(),
            skills: self.skills.clone(),
            mcp_hub: self.mcp_hub.clone(),
            proc_registry: self.proc_registry.clone(),
            observations: DashMap::new(),
            todos: Mutex::default(),
            tasks: self.tasks.clone(),
            owner: self.owner.clone(),
            background: Arc::default(),
            bg_notify: Arc::default(),

            artifacts: self.artifacts.clone(),
            github_auth: self.github_auth.clone(),
            mcp_status_sink: self.mcp_status_sink.clone(),
            checkpoints: self.checkpoints.for_subagent("subagent"),
            model_name: self.model_name.clone(),
            model_accepts_images: self.model_accepts_images,
            session_id: self.session_id.clone(),
            browser: self.browser.clone(),
            browser_state_sink: self.browser_state_sink.clone(),
            tool_access: self.tool_access.for_subagent(false),
            memory_enabled: false,
            known_memories: Mutex::new(Vec::new()),
            memory_mutations: Mutex::new(Vec::new()),
            allowed_localhost_ports: self.allowed_localhost_ports.clone(),
        }
    }

    pub fn drain_background_results(&self) -> Vec<String> {
        std::mem::take(
            &mut self
                .background
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ready,
        )
    }

    pub fn has_background_work(&self) -> bool {
        let jobs = self.background.lock().unwrap_or_else(|e| e.into_inner());
        jobs.running != 0 || !jobs.ready.is_empty()
    }

    pub async fn wait_for_background_results(&self, cancel: &CancellationToken) -> Vec<String> {
        loop {
            {
                let mut jobs = self.background.lock().unwrap_or_else(|e| e.into_inner());
                if jobs.running == 0 || !jobs.ready.is_empty() {
                    return std::mem::take(&mut jobs.ready);
                }
            }
            // One consumer per run. notify_one retains a permit across the
            // gap between unlocking and polling the waiter.
            tokio::select! {
                _ = cancel.cancelled() => return Vec::new(),
                _ = self.bg_notify.notified() => {}
            }
        }
    }

    pub async fn finish_background(&self) -> Vec<String> {
        let mut remaining = Vec::new();
        let wait = CancellationToken::new();
        while self.has_background_work() {
            remaining.extend(self.wait_for_background_results(&wait).await);
        }
        remaining
    }

    fn all_definitions(&self) -> Vec<ToolDefinition> {
        let mut defs = vec![
 ToolDefinition{name:"compact".into(),description:"Schedule context summary at next turn boundary.".into(),input_schema:json!({"type":"object","properties":{}})},
 ToolDefinition{name:"read_archive".into(),description:"Read archived record by 1-based position (optional offset).".into(),input_schema:json!({"type":"object","properties":{"position":{"type":"integer","minimum":1},"offset":{"type":"integer","minimum":0}},"required":["position"]})},
            ToolDefinition {
                name: "bash".to_string(),
                description: "Run zsh command in sandbox (workspace + /tmp writable). Set bypass_sandbox=true only when network or outside-workspace paths are required.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "bypass_sandbox": { "type": "boolean", "description": "Need network or outside-workspace paths" },
                        "run_in_background": { "type": "boolean" },
                        "verify_release": { "type": "string", "description": "After foreground success check via gh: owner/repo workflow.yml tag asset1,asset2 [SHA or @repo-dir, default workspace HEAD]" },
                        "timeout": { "type": "integer", "description": "Seconds (default 120, max 1800)" }
                    },
                    "required": ["command"]
                }),
            },
            ToolDefinition {
                name: "read_file".to_string(),
                description: "Read UTF-8 text by path or artifact://ID (1-based offset/limit). Use read_image for images.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "offset": { "type": "integer", "description": "1-based start line" },
                        "byte_offset": { "type": "integer", "description": "artifact:// base64 slice start byte" },
                        "limit": { "type": "integer", "description": "Max lines" }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "read_image".to_string(),
                description: "Read image by path or artifact://ID for visual inspection.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "write_file".to_string(),
                description: "Write UTF-8 file (creates parent dirs).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }),
            },
            ToolDefinition {
                name: "edit_file".to_string(),
                description: "Exact text replace: old_text+new_text, or edits=[{old_text,new_text,replace_all?}].".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string" },
                        "new_text": { "type": "string" },
                        "replace_all": { "type": "boolean" },
                        "edits": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "old_text": { "type": "string" },
                                    "new_text": { "type": "string" },
                                    "replace_all": { "type": "boolean" }
                                },
                                "required": ["old_text", "new_text"]
                            }
                        }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "glob".to_string(),
                description: "Find files by glob pattern (** recursive).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" },
                        "path": { "type": "string", "description": "Root dir (default workspace)" },
                        "limit": { "type": "integer", "description": "1-1000, default 200" }
                    },
                    "required": ["pattern"]
                }),
            },
            ToolDefinition {
                name: "grep".to_string(),
                description: "Search files by regex or literal (prefer over bash grep/rg).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" },
                        "path": { "type": "string", "description": "File or dir (default workspace)" },
                        "include": { "type": "string", "description": "File glob filter" },
                        "case_insensitive": { "type": "boolean" },
                        "literal": { "type": "boolean" },
                        "context": { "type": "integer", "description": "0-5, default 0" },
                        "limit": { "type": "integer", "description": "1-500, default 100" }
                    },
                    "required": ["pattern"]
                }),
            },
            ToolDefinition {
                name: "web_fetch".to_string(),
                description: "Fetch HTTP/HTTPS URL as readable text.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" },
                        "max_chars": { "type": "integer", "description": "500-100000, default 25000" },
                        "raw": { "type": "boolean", "description": "Return raw body" }
                    },
                    "required": ["url"]
                }),
            },
            ToolDefinition {
                name: "todo_write".to_string(),
                description: "Update task todo list (max one in_progress).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "complete_on_success": { "type": "boolean", "description": "Verify the active step with this batch. When true, omit todos or pass [] to keep the list." },
                        "todos": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "content": { "type": "string" },
                                    "status": { "type": "string", "enum": ["pending", "in_progress", "completed", "failed", "blocked", "waiting"] },
                                    "reason": { "type": "string" },
                                    "active_form": { "type": "string" }
                                },
                                "required": ["content", "status"]
                            }
                        }
                    }
                }),
            },
        ];

        if self.memory_enabled {
            defs.push(ToolDefinition {
                name: "save_memory".to_string(),
                description: "Save durable cross-session memory.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "type": {
                            "type": "string",
                            "enum": ["user", "feedback", "project", "reference"]
                        },
                        "description": { "type": "string" },
                        "body": { "type": "string" }
                    },
                    "required": ["name", "type", "description", "body"]
                }),
            });
        }

        if !self.skills.is_empty() {
            defs.push(ToolDefinition {
                name: "load_skill".to_string(),
                description: "Load SKILL.md and script paths for a named skill.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" }
                    },
                    "required": ["name"]
                }),
            });
        }

        for (name, description) in [
            ("create_worktree", "Create isolated worktree for a subagent"),
            ("remove_worktree", "Remove a clean unused worktree"),
        ] {
            defs.push(ToolDefinition {
                name: name.into(),
                description: description.into(),
                input_schema: json!({
                   "type":"object","properties":{"name":{"type":"string"}},"required":["name"]
                }),
            });
        }
        for (name, key, help) in [
            (
                "check_background",
                "job_id",
                "List or inspect background jobs (cancel=true to stop)",
            ),
            ("cancel_background", "job_id", "Cancel a background job"),
            (
                "subagent_status",
                "agent_id",
                "List child agents or inspect one with review patch",
            ),
            ("cancel_subagent", "agent_id", "Cancel a child agent"),
        ] {
            defs.push(ToolDefinition {
                name: name.into(),
                description: help.into(),
                input_schema: json!({
                   "type":"object",
                   "properties":{(key):{"type":"string"},"cancel":{"type":"boolean"}},
                   "required":if name.starts_with("cancel"){vec![key]}else{vec![]}
                }),
            });
        }
        defs.push(ToolDefinition {
            name: "subagent".to_string(),
            description: "Delegate a focused task. Inspect agents/*.md for available roles, or pass agent=\"acp:<name>\" to delegate to a configured external ACP agent. Pass agent_id with a new prompt to resume a previous child. Isolated worktrees return a review patch, never merged automatically.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Clear task description and expected output for the subagent" },
                    "role":{"type":"string","description":"Profile from agents/<role>.md or acp:<name> for an external ACP agent"},
                    "agent":{"type":"string","description":"Alias for role: profile name or acp:<name> for an external ACP agent"},
                    "agent_id":{"type":"string","description":"Resume a previous agent in this session"},
                    "session_id":{"type":"string","description":"For acp:<name>: continue that external ACP agent session"},
                    "mode":{"type":"string","description":"For acp:<name>: optional ACP session mode id"},
                    "description":{"type":"string","description":"Short title shown on the task card"},
                    "model":{"type":"string","enum":["auto","light","main"],"description":"auto (default; explore/readonly roles route to light model), light, or main"},
                    "token_budget":{"type":"integer","minimum":1},
                    "worktree":{"type":"string","description":"auto or a unique name for independent edits. Inspect patch via subagent_status."},
                    "run_in_background":{"type":"boolean","description":"Return agent_id immediately. Use a worktree for edits."},
                    "lightweight":{"type":"boolean","description":"Use auxiliary/lightweight model for a small or read-only task"},
                    "readonly": { "type": "boolean", "description": "Restrict subagent to read-only inspection tools (default false)" },
                    "max_turns": { "type": "integer", "description": "Optional turn ceiling override (defaults to policy subagent_max_turns)" },
                    "timeout_seconds": { "type": "integer", "description": "Optional wall-clock timeout in seconds (defaults to policy subagent_timeout_seconds)" }
                },
                "required": ["prompt"]
            }),
        });
        defs.push(ToolDefinition {
            name: "delegate_agent".to_string(),
            description: "Delegate a task to an external coding agent over the Agent Client Protocol (ACP), e.g. Gemini CLI, Claude Code, or Codex. Pass session_id from an earlier result to continue the same external session.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "agent": { "type": "string", "description": "Configured ACP agent name" },
                    "prompt": { "type": "string", "description": "Full instructions for the external agent" },
                    "session_id": { "type": "string", "description": "Continue an existing external ACP session" },
                    "mode": { "type": "string", "description": "Optional ACP session mode id" },
                    "description": { "type": "string", "description": "Short title for the task card" },
                    "worktree": { "type": "string", "description": "auto or a unique name: run in an isolated git worktree" },
                    "run_in_background": { "type": "boolean", "description": "Return immediately and deliver the result later" },
                    "timeout_seconds": { "type": "integer", "description": "Optional wall-clock timeout in seconds (30-7200)" }
                },
                "required": ["agent", "prompt"]
            }),
        });

        if self.artifacts.is_some() {
            defs.push(ToolDefinition {
                name: "list_artifacts".to_string(),
                description: "List unexpired files and tool logs from previous runs of this session, newest first. Pass artifact://ID to read_file.".to_string(),
                input_schema: json!({"type":"object","properties":{"start":{"type":"integer","description":"Zero-based result offset"}}}),
            });
        }
        if !self.mcp_hub.is_empty() {
            defs.push(ToolDefinition {
                name: "connect_mcp".to_string(),
                description: "Connect or retry an authorized MCP server configured for this workspace and refresh its mcp__* tools for subsequent rounds.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Name or ID of the authorized MCP server to connect or retry" }
                    },
                    "required": ["name"]
                }),
            });
        }
        defs.extend(collaboration::definitions());
        defs.extend(self.mcp_hub.tool_definitions());

        if self.browser.is_some()
            && !(self.sandbox_policy.enabled && !self.sandbox_policy.allow_network)
        {
            defs.extend(browser_tool_definitions());
        }

        defs
    }

    /// Returns visible tool definitions filtered by the unified M07 ToolAccessConfig.
    pub fn definitions_for(&self, cfg: &ToolAccessConfig) -> Vec<ToolDefinition> {
        self.all_definitions()
            .into_iter()
            .filter(|d| {
                let (cat, mutating) = classify_tool(&d.name);
                cfg.allows_tool(&d.name, cat, mutating)
            })
            .collect()
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.definitions_for(&self.tool_access)
    }

    pub fn definitions_for_subagent(&self, readonly: bool) -> Vec<ToolDefinition> {
        let sub_cfg = self.tool_access.for_subagent(readonly);
        self.definitions_for(&sub_cfg)
    }

    /// Dispatch-time double-check (M07): blocks disabled, role-forbidden, or read-only-disallowed tools.
    pub fn check_tool_gate(&self, tool_name: &str, input: &Value) -> Result<(), String> {
        self.check_tool_gate_with(&self.tool_access, tool_name, input)
    }

    pub fn check_tool_gate_with(
        &self,
        cfg: &ToolAccessConfig,
        tool_name: &str,
        input: &Value,
    ) -> Result<(), String> {
        let (cat, mutating) = classify_tool(tool_name);
        cfg.check_call(tool_name, cat, mutating, input)
    }

    /// Executes `browser_click` with an explicit payment confirmation callback (never auto-approved).
    pub async fn exec_browser_click<F, Fut>(
        &self,
        input: &Value,
        cancel: &CancellationToken,
        confirm_payment: F,
    ) -> ToolExecutionOutput
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = bool>,
    {
        let Some(ref browser) = self.browser else {
            return ToolExecutionOutput::err("浏览器未初始化");
        };
        // Snapshot refs start at 1. Models can supply 0 or -1 as a placeholder
        // when requesting a coordinate click with all schema fields populated.
        let reference = input.get("ref").and_then(Value::as_i64);
        let res = if let Some(ref_id) = reference.filter(|id| *id > 0) {
            browser
                .click(&self.session_id, ref_id, cancel, confirm_payment)
                .await
        } else if let (Some(x), Some(y)) = (
            input.get("x").and_then(Value::as_f64),
            input.get("y").and_then(Value::as_f64),
        ) {
            if reference.is_some() && x == 0.0 && y == 0.0 {
                return ToolExecutionOutput::err("请提供有效的元素编号或目标坐标");
            }
            browser
                .click_point(&self.session_id, x, y, cancel, confirm_payment)
                .await
        } else {
            return ToolExecutionOutput::err("请提供 ref，或同时提供 x 和 y 视口坐标");
        };
        self.emit_browser_state(browser).await;
        match res {
            Ok(text) => ToolExecutionOutput::ok(text),
            Err(e) => ToolExecutionOutput::err(e.0),
        }
    }

    /// Executes `browser_handoff`, notifying the caller of state transitions so the UI floats & focuses.
    pub async fn exec_browser_handoff<F>(
        &self,
        input: &Value,
        cancel: &CancellationToken,
        on_state: F,
    ) -> ToolExecutionOutput
    where
        F: Fn(BrowserPageState),
    {
        let Some(ref browser) = self.browser else {
            return ToolExecutionOutput::err("浏览器未初始化");
        };
        let reason = input
            .get("reason")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("请接管浏览器");
        let sink = self.browser_state_sink.clone();
        let res = browser
            .handoff(&self.session_id, reason, cancel, move |st| {
                if let Some(ref f) = sink {
                    f(st.clone());
                }
                on_state(st);
            })
            .await;
        match res {
            Ok(text) => ToolExecutionOutput::ok(text),
            Err(e) => ToolExecutionOutput::err(e.0),
        }
    }

    async fn emit_browser_state(&self, browser: &BrowserManager) {
        if let Some(ref sink) = self.browser_state_sink {
            let st = browser.page_state(&self.session_id).await;
            sink(st);
        }
    }

    async fn exec_browser_simple(
        &self,
        tool_name: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutput {
        let Some(ref browser) = self.browser else {
            return ToolExecutionOutput::err("浏览器未初始化");
        };
        let sid = &self.session_id;
        let out = match tool_name {
            "browser_navigate" => {
                let Some(url) = input
                    .get("url")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                else {
                    return ToolExecutionOutput::err("url is required");
                };
                match browser.navigate(sid, url, cancel).await {
                    Ok(t) => ToolExecutionOutput::ok(t),
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_snapshot" => match browser.snapshot(sid, 12_000, cancel).await {
                Ok(t) => ToolExecutionOutput::ok(t),
                Err(e) => ToolExecutionOutput::err(e.0),
            },
            "browser_type" => {
                let Some(ref_id) = input.get("ref").and_then(Value::as_i64) else {
                    return ToolExecutionOutput::err("ref is required");
                };
                let Some(text) = input.get("text").and_then(Value::as_str) else {
                    return ToolExecutionOutput::err("text is required");
                };
                let submit = input
                    .get("submit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                match browser.type_text(sid, ref_id, text, submit, cancel).await {
                    Ok(t) => ToolExecutionOutput::ok(t),
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_scroll" => {
                let down = input
                    .get("direction")
                    .and_then(Value::as_str)
                    .map(|d| d != "up")
                    .unwrap_or(true);
                let amount = input.get("amount").and_then(Value::as_i64);
                match browser.scroll(sid, down, amount, cancel).await {
                    Ok(t) => ToolExecutionOutput::ok(t),
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_press_key" => {
                let Some(key) = input.get("key").and_then(Value::as_str) else {
                    return ToolExecutionOutput::err("key is required");
                };
                match browser.press_key(sid, key, cancel).await {
                    Ok(t) => ToolExecutionOutput::ok(t),
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_screenshot" => {
                if !self.model_accepts_images {
                    let name = if self.model_name.is_empty() {
                        "当前模型"
                    } else {
                        self.model_name.as_str()
                    };
                    return ToolExecutionOutput::err(format!(
                        "当前模型 '{name}' 不支持图片输入，请改用 browser_snapshot"
                    ));
                }
                match browser.screenshot(sid, cancel).await {
                    Ok((bytes, title, url)) => {
                        match images::ingest_image_bytes(
                            &bytes,
                            "browser-screenshot.jpg".to_string(),
                        ) {
                            Ok(img_ref) => ToolExecutionOutput {
                                content: format!(
                                    "浏览器截图（{}×{}）：{title} {url}",
                                    img_ref.width, img_ref.height
                                ),
                                is_error: false,
                                file_diffs: Vec::new(),
                                checkpoint: None,
                                updated_todos: None,
                                release_check: None,
                                images: vec![img_ref],
                                updated_mcp_discovery: None,
                            },
                            Err(e) => ToolExecutionOutput::err(format!("截图处理失败：{e}")),
                        }
                    }
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_wait" => {
                let seconds = input
                    .get("seconds")
                    .and_then(Value::as_f64)
                    .or_else(|| {
                        input
                            .get("seconds")
                            .and_then(Value::as_i64)
                            .map(|v| v as f64)
                    })
                    .unwrap_or(3.0);
                let text = input.get("text").and_then(Value::as_str);
                match browser.wait(sid, seconds, text, cancel).await {
                    Ok(t) => ToolExecutionOutput::ok(t),
                    Err(e) => ToolExecutionOutput::err(e.0),
                }
            }
            "browser_back" => match browser.back(sid, cancel).await {
                Ok(t) => ToolExecutionOutput::ok(t),
                Err(e) => ToolExecutionOutput::err(e.0),
            },
            "browser_close" => {
                browser.close_page(sid).await;
                ToolExecutionOutput::ok("已关闭浏览器标签页。")
            }
            "browser_click" => {
                self.exec_browser_click(input, cancel, |_| async { false })
                    .await
            }
            "browser_handoff" => self.exec_browser_handoff(input, cancel, |_| {}).await,
            other => ToolExecutionOutput::err(format!("unknown browser tool '{other}'")),
        };
        self.emit_browser_state(browser).await;
        out
    }

    pub async fn execute(
        &self,
        tool_name: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutput {
        let mut out = match tool_name {
            "check_background" | "cancel_background" | "subagent_status" | "cancel_subagent" => {
                self.tasks.manage(tool_name, input)
            }
            "bash" => self.exec_bash(input, cancel).await,
            "list_artifacts" => {
                artifacts::lookup(self.artifacts.as_ref(), None, input, cancel).await
            }
            "read_file"
                if input["path"]
                    .as_str()
                    .is_some_and(|p| p.starts_with("artifact://")) =>
            {
                let id = input["path"]
                    .as_str()
                    .and_then(|p| p.strip_prefix("artifact://"));
                artifacts::lookup(self.artifacts.as_ref(), id, input, cancel).await
            }
            "read_file" => self.exec_read_file(input),
            "read_image" => self.exec_read_image(input, cancel).await,
            "write_file" => self.exec_write_file(input),
            "edit_file" => self.exec_edit_file(input),
            "glob" => self.exec_glob(input),
            "grep" => self.exec_grep(input),
            "web_fetch" => self.exec_web_fetch(input, cancel).await,
            "todo_write" => self.exec_todo_write(input),
            "save_memory" => self.exec_save_memory(input),
            "load_skill" => self.exec_load_skill(input),
            "connect_mcp" => self.exec_connect_mcp(input).await,
            other if other.starts_with("browser_") => {
                self.exec_browser_simple(other, input, cancel).await
            }
            other if self.mcp_hub.has_tool(other) => {
                match self.mcp_hub.call_tool(other, input).await {
                    Ok(outcome) => ToolExecutionOutput {
                        content: outcome.content,
                        is_error: outcome.is_error,
                        file_diffs: Vec::new(),
                        checkpoint: None,
                        updated_todos: None,
                        release_check: None,
                        images: outcome.images,
                        updated_mcp_discovery: None,
                    },
                    Err(e) => ToolExecutionOutput::err(e),
                }
            }
            other => ToolExecutionOutput::err(format!("unknown tool '{other}'")),
        };
        if let Some(ref gh) = self.github_auth {
            out.content = gh.redact(&out.content);
        }
        out.content = self.mcp_hub.redact(&out.content);
        out.content = persist_output(
            &self.runtime_dir,
            tool_name,
            &out.content,
            self.artifacts.as_ref(),
        );
        out
    }

    async fn exec_connect_mcp(&self, input: &Value) -> ToolExecutionOutput {
        let Some(name) = input.get("name").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("name is required");
        };
        let sink = self.mcp_status_sink.clone();
        let res = self
            .mcp_hub
            .connect_server(name, move |snap| {
                if let Some(ref f) = sink {
                    f(snap);
                }
            })
            .await;
        match res {
            Ok((msg, discovery)) => {
                let mut out = ToolExecutionOutput::ok(msg);
                out.updated_mcp_discovery = Some(discovery);
                out
            }
            Err((err, discovery)) => {
                let mut out = ToolExecutionOutput::err(err);
                out.updated_mcp_discovery = Some(discovery);
                out
            }
        }
    }

    fn resolve_path(&self, raw: &str) -> PathBuf {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workspace.join(p)
        }
    }

    fn observation_key(path: &Path) -> PathBuf {
        path.canonicalize().unwrap_or_else(|_| {
            match (
                path.parent().and_then(|p| p.canonicalize().ok()),
                path.file_name(),
            ) {
                (Some(parent), Some(name)) => parent.join(name),
                _ => path.to_path_buf(),
            }
        })
    }

    fn record_observed(&self, path: &Path, content: &str) {
        self.observations
            .insert(Self::observation_key(path), Sha256::digest(content).into());
    }

    fn check_external_conflict(
        &self,
        path: &Path,
        display: &str,
        current: Option<&str>,
    ) -> Option<String> {
        let seen = self.observations.get(&Self::observation_key(path))?;
        if current.map(|s| <[u8; 32]>::from(Sha256::digest(s))) != Some(*seen) {
            return Some(format!(
                "'{display}' was modified on disk since it was last read. Call read_file first to inspect the latest contents before overwriting."
            ));
        }
        None
    }

    async fn exec_bash(&self, input: &Value, cancel: &CancellationToken) -> ToolExecutionOutput {
        let Some(cmd) = input.get("command").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("command is required");
        };
        if cmd.trim().is_empty() {
            return ToolExecutionOutput::err("command is empty");
        }
        let bypass = input
            .get("bypass_sandbox")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let timeout_secs = input
            .get("timeout")
            .and_then(Value::as_u64)
            .unwrap_or(120)
            .clamp(1, 1800);

        let sb_cfg = SandboxConfig {
            enabled: self.sandbox_policy.enabled && !bypass,
            allow_network: self.sandbox_policy.allow_network || bypass,
            workspace: self.workspace.clone(),
            cwd: self.workspace.clone(),
            extra_writable_paths: self.sandbox_policy.extra_writable_paths.clone(),
            protected_write_paths: self.sandbox_policy.protected_write_paths.clone(),
            extra_env: self
                .github_auth
                .as_ref()
                .map(|g| g.subprocess_env())
                .unwrap_or_default(),
            allowed_localhost_ports: self.allowed_localhost_ports.clone(),
        };

        let release = if let Some(spec) = release::verify_release_spec(input) {
            let spec = match spec {
                Ok(s) => s,
                Err(e) => return ToolExecutionOutput::err(e),
            };
            if input["run_in_background"] == true || (sb_cfg.enabled && !sb_cfg.allow_network) {
                return ToolExecutionOutput::err(
                    "verify_release requires a foreground command with network access",
                );
            }
            match release::Release::parse(spec) {
                Ok(check) => Some(check),
                Err(e) => return ToolExecutionOutput::err(e),
            }
        } else {
            None
        };

        if input
            .get("run_in_background")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let job_id = format!("bg_{}", Uuid::new_v4().simple());
            let cmd_owned = cmd.to_string();
            let reg = Arc::clone(&self.proc_registry);
            let jobs = Arc::clone(&self.background);
            let notify = Arc::clone(&self.bg_notify);
            let gh_bg = self.github_auth.clone();
            let runtime = self.runtime_dir.clone();
            let artifacts = self.artifacts.clone();
            let cancel_clone = cancel.child_token();

            let jid = job_id.clone();
            // Diagnostics only: spawned tasks do not inherit task locals.
            let diag_ctx = harness_llm::diagnostics::current();
            let tasks = self.tasks.clone();
            let mut task = harness_proto::harness::v1::BackgroundTask {
                id: jid.clone(),
                owner: self.owner.clone(),
                kind: "bash".into(),
                request_json: json!({"command":cmd}).to_string(),
                ..Default::default()
            };
            if let Err(e) = tasks.start(&mut task, cancel_clone.clone()) {
                return ToolExecutionOutput::err(e);
            }
            jobs.lock().unwrap_or_else(|e| e.into_inner()).running += 1;
            tokio::spawn(harness_llm::diagnostics::scope(diag_ctx, async move {
                let outcome = run_shell_command(
                    &cmd_owned,
                    &sb_cfg,
                    Duration::from_secs(timeout_secs),
                    &reg,
                    &cancel_clone,
                )
                .await;
                task.exit_code = outcome.as_ref().map(|r| r.exit_code).unwrap_or(-1);
                task.status = if cancel_clone.is_cancelled() {
                    "cancelled"
                } else if task.exit_code == 0 {
                    "completed"
                } else {
                    "failed"
                }
                .into();
                let summary = match outcome {
                    Ok(res) => format!(
                        "<background-results job=\"{jid}\" exit_code=\"{}\">\n{}\n{}</background-results>",
                        res.exit_code, res.stdout, res.stderr
                    ),
                    Err(err) => format!("<background-results job=\"{jid}\" exit_code=\"-1\">{err}</background-results>"),
                };
                let safe = gh_bg
                    .as_ref()
                    .map(|g| g.redact(&summary))
                    .unwrap_or(summary);
                let result = persist_output(&runtime, "background", &safe, artifacts.as_ref());
                task.finished_at_ms = tasks::timestamp();
                task.output = result.clone();
                tasks.publish(&task);
                let mut state = jobs.lock().unwrap_or_else(|e| e.into_inner());
                state.ready.push(result);
                state.running -= 1;
                notify.notify_one();
            }));
            return ToolExecutionOutput::ok(format!(
                "Started background job {job_id}. Its output will be injected automatically in <background-results> once it completes."
            ));
        }

        let track_files = !permissions::is_read_only_shell(cmd);
        let before_tree = if track_files {
            Some(self.checkpoints.capture_workspace_tree().0)
        } else {
            None
        };

        let mut out = match run_shell_command(
            cmd,
            &sb_cfg,
            Duration::from_secs(timeout_secs),
            &self.proc_registry,
            cancel,
        )
        .await
        {
            Ok(res) => {
                let mut formatted = String::new();
                if !res.stdout.is_empty() {
                    formatted.push_str(&res.stdout);
                }
                if !res.stderr.is_empty() {
                    if !formatted.is_empty() && !formatted.ends_with('\n') {
                        formatted.push('\n');
                    }
                    formatted.push_str("[stderr]\n");
                    formatted.push_str(&res.stderr);
                }
                if formatted.is_empty() {
                    formatted.push_str("(no output)");
                }
                if res.timed_out {
                    formatted.push_str(&format!("\n[timed out after {timeout_secs}s]"));
                } else if res.exit_code != 0 {
                    formatted.push_str(&format!("\n[exit code: {}]", res.exit_code));
                }
                if res.likely_sandbox_violation {
                    formatted.push_str(&format!(
                        "\n[sandbox hint: command may have hit {} network or filesystem restrictions ({}); if needed, retry with bypass_sandbox=true]",
                        res.backend.display_name(),
                        res.detail
                    ));
                }
                let mut out = ToolExecutionOutput::ok(formatted);
                out.is_error = res.timed_out || res.exit_code != 0;
                out
            }
            Err(e) => ToolExecutionOutput::err(e.to_string()),
        };

        if let Some(check) = release.filter(|_| !out.is_error) {
            let result = check.verify(&sb_cfg, &self.proc_registry, cancel).await;
            match &result {
                Ok(_) => {
                    out.content.push_str("\nGitHub release verified.");
                }
                Err(e) => {
                    out.is_error = true;
                    out.content
                        .push_str(&format!("\nGitHub verification failed: {}", e.reason()));
                }
            }
            out.release_check = Some(result);
        }
        if let Some(ref before) = before_tree {
            let (diffs, cp) = self.checkpoints.record_workspace_mutation(before, cmd);
            out.file_diffs = diffs;
            out.checkpoint = cp;
        }
        out
    }

    async fn exec_read_image(
        &self,
        input: &Value,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutput {
        let Some(raw_p) = input.get("path").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("path is required");
        };
        let raw_p = raw_p.trim();
        if raw_p.is_empty() {
            return ToolExecutionOutput::err("path is required");
        }
        if !self.model_accepts_images {
            let label = if self.model_name.is_empty() {
                "current model"
            } else {
                self.model_name.as_str()
            };
            return ToolExecutionOutput::err(format!(
                "current model '{label}' does not support image input; switch to a vision-capable model before calling read_image"
            ));
        }

        let (bytes, filename) = if let Some(id) = raw_p.strip_prefix("artifact://") {
            let Some(ref client) = self.artifacts else {
                return ToolExecutionOutput::err("Artifact service unavailable");
            };
            let fetched = tokio::select! {
                _ = cancel.cancelled() => return ToolExecutionOutput::err("Cancelled"),
                res = client.fetch_bytes(id, images::MAX_IMAGE_RAW_BYTES) => res,
            };
            match fetched {
                Ok(pair) => pair,
                Err(e) => return ToolExecutionOutput::err(format!("cannot read '{raw_p}': {e}")),
            }
        } else {
            let path = self.resolve_path(raw_p);
            if path.is_dir() {
                return ToolExecutionOutput::err(format!(
                    "'{raw_p}' is a directory, not an image file"
                ));
            }
            let meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(e) => return ToolExecutionOutput::err(format!("cannot read '{raw_p}': {e}")),
            };
            if meta.len() as usize > images::MAX_IMAGE_RAW_BYTES {
                return ToolExecutionOutput::err(format!(
                    "'{raw_p}' exceeds maximum image size ({} bytes)",
                    meta.len()
                ));
            }
            let data = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => return ToolExecutionOutput::err(format!("cannot read '{raw_p}': {e}")),
            };
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(raw_p)
                .to_string();
            (data, fname)
        };

        match images::ingest_image_bytes(&bytes, filename) {
            Ok(img) => {
                let mut out = ToolExecutionOutput::ok(format!(
                    "Loaded image {raw_p} ({}, {}×{} px, {} bytes).",
                    img.mime_type,
                    img.width,
                    img.height,
                    img.inline_bytes.len()
                ));
                out.images.push(img);
                out
            }
            Err(e) => ToolExecutionOutput::err(format!("cannot decode image '{raw_p}': {e}")),
        }
    }

    fn exec_read_file(&self, input: &Value) -> ToolExecutionOutput {
        let Some(raw_p) = input.get("path").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("path is required");
        };
        let path = self.resolve_path(raw_p);
        if path.is_dir() {
            return ToolExecutionOutput::err(format!("'{raw_p}' is a directory, not a file"));
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return ToolExecutionOutput::err(format!("cannot read '{raw_p}': {e}")),
        };
        if images::is_image_path(&path) || images::is_image_magic(&bytes) {
            return ToolExecutionOutput::err(format!(
                "'{raw_p}' is a binary image file ({} bytes). Use read_image to inspect images.",
                bytes.len()
            ));
        }
        let probe_len = bytes.len().min(8192);
        if bytes[..probe_len].contains(&0) {
            return ToolExecutionOutput::err(format!(
                "'{raw_p}' is a binary file ({} bytes) and cannot be read as UTF-8 text",
                bytes.len()
            ));
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return ToolExecutionOutput::err(format!("'{raw_p}' is not valid UTF-8"));
        };
        self.record_observed(&path, &text);

        let all_lines: Vec<&str> = text.split('\n').collect();
        let total = all_lines.len();
        let offset = input
            .get("offset")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(1)
            .saturating_sub(1)
            .min(total);
        let slice = &all_lines[offset..];

        let max_lines = input
            .get("limit")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(350);

        let mut rendered: Vec<String> = Vec::new();
        let mut total_chars: usize = 0;
        let mut emitted: usize = 0;
        for (idx, line) in slice.iter().take(max_lines).enumerate() {
            let formatted = format!("{:>5}: {}", offset + idx + 1, line);
            let line_chars = formatted.chars().count();
            let sep_chars = usize::from(!rendered.is_empty());
            if emitted > 0 && total_chars + sep_chars + line_chars > READ_FILE_MAX_CHARS {
                break;
            }
            if emitted == 0 && line_chars > READ_FILE_MAX_CHARS {
                let cap = READ_FILE_MAX_CHARS.saturating_sub(24);
                let truncated: String = formatted.chars().take(cap).collect();
                let entry = format!("{truncated}... [line truncated]");
                rendered.push(entry);
                emitted = 1;
                break;
            }
            total_chars += sep_chars + line_chars;
            rendered.push(formatted);
            emitted += 1;
        }
        if emitted < slice.len() {
            let remaining = slice.len() - emitted;
            let next_offset = offset + emitted + 1;
            rendered.push(format!(
                "... ({remaining} more lines; total {total} lines. Pass offset={next_offset} to continue.)"
            ));
        }
        ToolExecutionOutput::ok(rendered.join("\n"))
    }

    fn exec_write_file(&self, input: &Value) -> ToolExecutionOutput {
        let Some(raw_p) = input.get("path").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("path is required");
        };
        let Some(content) = input.get("content").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("content is required");
        };
        let path = self.resolve_path(raw_p);
        let before = std::fs::read_to_string(&path).ok();
        if let Some(conflict) = self.check_external_conflict(&path, raw_p, before.as_deref()) {
            return ToolExecutionOutput::err(conflict);
        }
        let before_snap = self.checkpoints.capture_file(&path);
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return ToolExecutionOutput::err(format!("create parent dir: {e}"));
            }
        }
        if let Err(e) = std::fs::write(&path, content) {
            return ToolExecutionOutput::err(format!("write '{raw_p}': {e}"));
        }
        self.checkpoints.invalidate_path(&path);
        self.record_observed(&path, content);

        let (diff_opt, cp_opt) =
            self.checkpoints
                .record_single_file_mutation(&path, before_snap, "write_file");
        let mut out = ToolExecutionOutput::ok(format!("Wrote {} bytes to {raw_p}", content.len()));
        if let Some(diff) = diff_opt {
            out.file_diffs.push(diff);
        }
        out.checkpoint = cp_opt;
        out
    }

    fn exec_edit_file(&self, input: &Value) -> ToolExecutionOutput {
        let Some(raw_p) = input.get("path").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("path is required");
        };
        let default_replace_all = input
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mut pairs: Vec<(String, String, bool)> = Vec::new();
        if let Some(arr) = input.get("edits").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let Some(old_t) = item.get("old_text").and_then(Value::as_str) else {
                    return ToolExecutionOutput::err(format!("edits[{i}] missing old_text"));
                };
                let Some(new_t) = item.get("new_text").and_then(Value::as_str) else {
                    return ToolExecutionOutput::err(format!("edits[{i}] missing new_text"));
                };
                if old_t.is_empty() {
                    return ToolExecutionOutput::err(format!(
                        "edits[{i}] old_text cannot be empty"
                    ));
                }
                let rep = item
                    .get("replace_all")
                    .and_then(Value::as_bool)
                    .unwrap_or(default_replace_all);
                pairs.push((old_t.to_string(), new_t.to_string(), rep));
            }
        } else if let (Some(old_t), Some(new_t)) = (
            input.get("old_text").and_then(Value::as_str),
            input.get("new_text").and_then(Value::as_str),
        ) {
            if old_t.is_empty() {
                return ToolExecutionOutput::err("old_text cannot be empty");
            }
            pairs.push((old_t.to_string(), new_t.to_string(), default_replace_all));
        } else {
            return ToolExecutionOutput::err(
                "old_text + new_text (or non-empty edits array) are required",
            );
        }

        let path = self.resolve_path(raw_p);
        let before = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => return ToolExecutionOutput::err(format!("cannot read '{raw_p}': {e}")),
        };

        if let Some(conflict) = self.check_external_conflict(&path, raw_p, Some(&before)) {
            return ToolExecutionOutput::err(conflict);
        }
        let mut updated = before.clone();
        for (i, (old_t, new_t, replace_all)) in pairs.iter().enumerate() {
            let matches_count = updated.matches(old_t.as_str()).count();
            if matches_count == 0 {
                return ToolExecutionOutput::err(format!(
                    "edit #{i}: old_text not found in '{raw_p}' (no changes written)"
                ));
            }
            if matches_count > 1 && !replace_all {
                return ToolExecutionOutput::err(format!(
                    "edit #{i}: old_text matched {matches_count} locations in '{raw_p}'. Include more context or set replace_all=true."
                ));
            }
            if *replace_all {
                updated = updated.replace(old_t.as_str(), new_t.as_str());
            } else {
                updated = updated.replacen(old_t.as_str(), new_t.as_str(), 1);
            }
        }

        let before_snap = self.checkpoints.capture_file(&path);
        if let Err(e) = std::fs::write(&path, &updated) {
            return ToolExecutionOutput::err(format!("write '{raw_p}': {e}"));
        }
        self.checkpoints.invalidate_path(&path);
        self.record_observed(&path, &updated);

        let (diff_opt, cp_opt) =
            self.checkpoints
                .record_single_file_mutation(&path, before_snap, "edit_file");
        let mut out =
            ToolExecutionOutput::ok(format!("Applied {} edit(s) to {raw_p}", pairs.len()));
        if let Some(diff) = diff_opt {
            out.file_diffs.push(diff);
        }
        out.checkpoint = cp_opt;
        out
    }

    fn exec_glob(&self, input: &Value) -> ToolExecutionOutput {
        let Some(raw_pattern) = input.get("pattern").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("pattern is required");
        };
        let pattern = raw_pattern.trim();
        if pattern.is_empty() {
            return ToolExecutionOutput::err("pattern is required");
        }
        let target = input
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|p| self.resolve_path(p))
            .unwrap_or_else(|| self.workspace.clone());
        if !target.exists() {
            return ToolExecutionOutput::err(format!("path not found: {}", target.display()));
        }

        let cap = input
            .get("limit")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(200)
            .clamp(1, 1000);

        let normalized_pat = if pattern.ends_with('/') {
            format!("{}**", pattern.trim_start_matches("./"))
        } else if pattern.contains('/') {
            pattern.trim_start_matches("./").to_string()
        } else if pattern.starts_with('*') || pattern.contains('?') {
            format!("**/{pattern}")
        } else {
            format!("**/*{pattern}*")
        };
        let regex_pat = glob_to_regex(&normalized_pat, true);
        let matcher = Regex::new(&regex_pat).ok();

        let include_hidden = pattern.starts_with('.')
            || pattern.contains("/.")
            || target
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'));

        const MAX_VISITED: usize = 100_000;
        const MAX_COLLECTED: usize = 10_000;
        let mut visited = 0usize;
        let mut walk_truncated = false;
        let mut matches = Vec::new();
        let mut total_matches = 0usize;

        for entry in WalkBuilder::new(&target)
            .hidden(!include_hidden)
            .git_ignore(true)
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                !is_skipped_search_dir(e.path())
            })
            .build()
            .flatten()
        {
            visited += 1;
            if visited > MAX_VISITED {
                walk_truncated = true;
                break;
            }
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let rel_from_ws = display_rel_path(entry.path(), &self.workspace);
            let rel_from_target = entry
                .path()
                .strip_prefix(&target)
                .ok()
                .map(path_to_posix)
                .unwrap_or_else(|| rel_from_ws.clone());
            let matched = match &matcher {
                Some(re) => re.is_match(&rel_from_target) || re.is_match(&rel_from_ws),
                None => rel_from_target.contains(pattern) || rel_from_ws.contains(pattern),
            };
            if matched {
                total_matches += 1;
                if matches.len() < MAX_COLLECTED {
                    matches.push(rel_from_ws);
                }
            }
        }

        matches.sort();
        if matches.is_empty() {
            if walk_truncated {
                return ToolExecutionOutput::ok(
                    "(no matches; traversal stopped after 100000 entries — narrow pattern or path)",
                );
            }
            return ToolExecutionOutput::ok("(no matches)");
        }

        let mut shown: Vec<String> = matches.into_iter().take(cap).collect();
        if total_matches > cap {
            let omitted = total_matches - cap;
            if walk_truncated {
                shown.push(format!(
                    "... (at least {omitted} more matches omitted; traversal capped at {MAX_VISITED} entries — narrow the pattern or pass a narrower path)"
                ));
            } else {
                shown.push(format!(
                    "... ({omitted} more matches omitted out of {total_matches}; narrow the pattern or pass a narrower path)"
                ));
            }
        } else if walk_truncated {
            shown.push(format!(
                "... (traversal stopped at {MAX_VISITED} entries; narrow the pattern or pass a narrower path)"
            ));
        }
        ToolExecutionOutput::ok(shown.join("\n"))
    }

    fn exec_grep(&self, input: &Value) -> ToolExecutionOutput {
        let Some(raw_pattern) = input.get("pattern").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("pattern is required");
        };
        if raw_pattern.is_empty() {
            return ToolExecutionOutput::err("pattern is required");
        }
        let case_insensitive = input
            .get("case_insensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let literal = input
            .get("literal")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let ctx_lines = input
            .get("context")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0)
            .min(5);
        let cap = input
            .get("limit")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(100)
            .clamp(1, 500);
        let include_raw = input
            .get("include")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut fell_back_to_literal = false;
        let re = if literal {
            match RegexBuilder::new(&regex::escape(raw_pattern))
                .case_insensitive(case_insensitive)
                .build()
            {
                Ok(r) => r,
                Err(e) => return ToolExecutionOutput::err(format!("invalid search pattern: {e}")),
            }
        } else {
            match RegexBuilder::new(raw_pattern)
                .case_insensitive(case_insensitive)
                .build()
            {
                Ok(r) => r,
                Err(_) => match RegexBuilder::new(&regex::escape(raw_pattern))
                    .case_insensitive(case_insensitive)
                    .build()
                {
                    Ok(fallback) => {
                        fell_back_to_literal = true;
                        fallback
                    }
                    Err(e) => {
                        return ToolExecutionOutput::err(format!(
                            "invalid regular expression '{raw_pattern}': {e}"
                        ));
                    }
                },
            }
        };

        let include_filter = include_raw.and_then(|inc| {
            let norm = if inc.contains('/') {
                inc.trim_start_matches("./").to_string()
            } else {
                format!("**/{inc}")
            };
            Regex::new(&glob_to_regex(&norm, false)).ok()
        });

        let target = input
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|p| self.resolve_path(p))
            .unwrap_or_else(|| self.workspace.clone());
        if !target.exists() {
            return ToolExecutionOutput::err(format!("path not found: {}", target.display()));
        }

        const MAX_VISITED: usize = 100_000;
        const MAX_FILE_BYTES: u64 = 2_000_000;
        let mut walk_truncated = false;
        let mut candidate_files: Vec<PathBuf> = Vec::new();

        if target.is_dir() {
            let include_hidden = include_raw
                .is_some_and(|i| i.starts_with('.') || i.contains("/."))
                || target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'));
            let mut visited = 0usize;
            for entry in WalkBuilder::new(&target)
                .hidden(!include_hidden)
                .git_ignore(true)
                .filter_entry(|e| {
                    if e.depth() == 0 {
                        return true;
                    }
                    !is_skipped_search_dir(e.path())
                })
                .build()
                .flatten()
            {
                visited += 1;
                if visited > MAX_VISITED {
                    walk_truncated = true;
                    break;
                }
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let p = entry.path();
                if let Ok(meta) = entry.metadata() {
                    if meta.len() > MAX_FILE_BYTES {
                        continue;
                    }
                }
                if let Some(ref inc_re) = include_filter {
                    let rel = display_rel_path(p, &self.workspace);
                    if !inc_re.is_match(&rel) {
                        continue;
                    }
                }
                candidate_files.push(p.to_path_buf());
            }
            candidate_files.sort_by(|a, b| {
                display_rel_path(a, &self.workspace).cmp(&display_rel_path(b, &self.workspace))
            });
        } else {
            candidate_files.push(target);
        }

        let mut output_lines: Vec<String> = Vec::new();
        if fell_back_to_literal {
            output_lines.push(format!(
                "(note: invalid regex '{raw_pattern}', matched literally)"
            ));
        }

        let mut total_matches = 0usize;
        let mut shown_matches = 0usize;
        let mut matched_files = 0usize;
        let mut emitted_context_block = false;

        for file_path in candidate_files {
            let Ok(bytes) = std::fs::read(&file_path) else {
                continue;
            };
            if bytes.is_empty() || bytes[..bytes.len().min(4096)].contains(&0) {
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            let lines: Vec<&str> = text
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l))
                .collect();
            let mut matched_indices: Vec<usize> = Vec::new();
            for (idx, line) in lines.iter().enumerate() {
                if re.is_match(line) {
                    matched_indices.push(idx);
                }
            }
            if matched_indices.is_empty() {
                continue;
            }
            matched_files += 1;
            let label = display_rel_path(&file_path, &self.workspace);

            if shown_matches < cap {
                let allowed = matched_indices.len().min(cap - shown_matches);
                let slice = &matched_indices[..allowed];
                if ctx_lines == 0 {
                    for &idx in slice {
                        output_lines.push(format!(
                            "{}:{}: {}",
                            label,
                            idx + 1,
                            clip_search_line(lines[idx])
                        ));
                    }
                } else {
                    let match_set: std::collections::HashSet<usize> =
                        slice.iter().copied().collect();
                    let mut windows: Vec<(usize, usize)> = Vec::new();
                    for &idx in slice {
                        let lo = idx.saturating_sub(ctx_lines);
                        let hi = (idx + ctx_lines).min(lines.len().saturating_sub(1));
                        if let Some(last) = windows.last_mut() {
                            if lo <= last.1 + 1 {
                                last.1 = last.1.max(hi);
                                continue;
                            }
                        }
                        windows.push((lo, hi));
                    }
                    for (w_idx, (lo, hi)) in windows.into_iter().enumerate() {
                        if emitted_context_block || w_idx > 0 {
                            output_lines.push("--".to_string());
                        }
                        for (i, line) in lines.iter().enumerate().take(hi + 1).skip(lo) {
                            let sep = if match_set.contains(&i) { ':' } else { '-' };
                            output_lines.push(format!(
                                "{label}{sep}{}{sep} {}",
                                i + 1,
                                clip_search_line(line)
                            ));
                        }
                        emitted_context_block = true;
                    }
                }
                shown_matches += allowed;
            }
            total_matches += matched_indices.len();
        }

        if total_matches == 0 {
            if walk_truncated {
                return ToolExecutionOutput::ok(
                    "(no matches; traversal stopped after 100000 entries — narrow path or include)",
                );
            }
            return ToolExecutionOutput::ok("(no matches)");
        }
        if total_matches > cap {
            let omitted = total_matches - cap;
            if walk_truncated {
                output_lines.push(format!(
                    "... (at least {omitted} more matches across {matched_files} files; traversal capped at {MAX_VISITED} entries — narrow pattern, path, or include)"
                ));
            } else {
                output_lines.push(format!(
                    "... ({omitted} more matches across {matched_files} files; narrow pattern, path, or include)"
                ));
            }
        } else if walk_truncated {
            output_lines.push(format!(
                "... (traversal stopped at {MAX_VISITED} entries; narrow path or include)"
            ));
        }
        ToolExecutionOutput::ok(output_lines.join("\n"))
    }

    async fn exec_web_fetch(
        &self,
        input: &Value,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutput {
        let Some(url) = input.get("url").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("url is required");
        };
        let max_chars = input
            .get("max_chars")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(web_fetch::DEFAULT_MAX_CHARS);
        let raw = input.get("raw").and_then(Value::as_bool).unwrap_or(false);
        let cfg = web_fetch::WebFetchConfig::from_sandbox(
            self.sandbox_policy.enabled,
            self.sandbox_policy.allow_network,
        );
        web_fetch::fetch(url, max_chars, raw, &cfg, cancel).await
    }

    fn exec_save_memory(&self, input: &Value) -> ToolExecutionOutput {
        if !self.memory_enabled {
            return ToolExecutionOutput::err("Memory is disabled for this session.");
        }
        let name = input
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if name.is_empty() {
            return ToolExecutionOutput::err("Memory name cannot be empty");
        }
        let mtype = input
            .get("type")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if !is_valid_memory_type(&mtype) {
            return ToolExecutionOutput::err(format!("Unknown memory type: {mtype}"));
        }
        let description = input
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let raw_body = input.get("body").and_then(Value::as_str).unwrap_or("");
        let body = strip_leading_frontmatter(raw_body);
        if description.is_empty() || body.is_empty() {
            return ToolExecutionOutput::err("Memory description and body are required");
        }
        let slug = slugify_memory_name(name);

        let mut known = self
            .known_memories
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut mutations = self
            .memory_mutations
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        // Preserve the initial snapshot version if this slug was already mutated earlier in the same run.
        let expected_version = if let Some(prev) = mutations
            .iter()
            .find(|m| m.item.as_ref().is_some_and(|i| i.slug == slug))
        {
            prev.expected_version
        } else {
            known
                .iter()
                .find(|m| m.slug == slug)
                .map(|m| m.version)
                .unwrap_or(0)
        };

        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let item = MemoryItem {
            slug: slug.clone(),
            name: name.to_string(),
            memory_type: mtype,
            description: description.to_string(),
            body,
            version: expected_version,
            updated_at_unix_ms: now_ms,
        };

        if let Some(slot) = known.iter_mut().find(|m| m.slug == slug) {
            *slot = item.clone();
        } else {
            known.push(item.clone());
        }
        mutations.retain(|m| m.item.as_ref().is_none_or(|i| i.slug != slug));
        mutations.push(MemoryMutation {
            op: MemoryMutationOp::Upsert as i32,
            item: Some(item),
            expected_version,
        });

        ToolExecutionOutput::ok(format!("Saved memory {slug}"))
    }

    fn exec_load_skill(&self, input: &Value) -> ToolExecutionOutput {
        let Some(name) = input.get("name").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("name is required");
        };
        let Some(sk) = self
            .skills
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
        else {
            let available: Vec<&str> = self.skills.iter().map(|s| s.name.as_str()).collect();
            let avail_str = if available.is_empty() {
                "none".to_string()
            } else {
                available.join(", ")
            };
            return ToolExecutionOutput::err(format!(
                "skill '{name}' is not enabled for this run (available: {avail_str})"
            ));
        };
        let mut out = format!(
            "# Skill: {}\nSource: {}\nBase directory: {}\n\n{}",
            sk.name,
            sk.source.as_str(),
            sk.base_dir.display(),
            sk.skill_md
        );
        if !sk.bundled_files.is_empty() {
            out.push_str("\n\n## Bundled Files\n");
            for rel in &sk.bundled_files {
                out.push_str(&format!("- {}\n", sk.base_dir.join(rel).display()));
            }
        }
        ToolExecutionOutput::ok(out)
    }
}

fn is_skipped_search_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                ".git"
                    | ".harness_runtime"
                    | ".build"
                    | "node_modules"
                    | ".transcripts"
                    | ".task_outputs"
                    | ".checkpoints"
                    | "DerivedData"
            )
        })
}

fn path_to_posix(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn display_rel_path(path: &Path, workspace: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(workspace) {
        let s = path_to_posix(rel);
        if !s.is_empty() {
            return s;
        }
    }
    if let (Ok(cp), Ok(cw)) = (path.canonicalize(), workspace.canonicalize()) {
        if let Ok(rel) = cp.strip_prefix(&cw) {
            let s = path_to_posix(rel);
            if !s.is_empty() {
                return s;
            }
        }
    }
    path_to_posix(path)
}

fn clip_search_line(line: &str) -> String {
    let mut chars = line.chars();
    let clipped: String = chars.by_ref().take(500).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

fn glob_to_regex(pat: &str, case_insensitive: bool) -> String {
    let mut re = String::from(if case_insensitive { "(?i)^" } else { "^" });
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    if i + 2 < chars.len() && chars[i + 2] == '/' {
                        re.push_str("(?:.*/)?");
                        i += 3;
                        continue;
                    }
                    re.push_str(".*");
                    i += 2;
                    continue;
                }
                re.push_str("[^/]*");
            }
            '?' => re.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(chars[i]);
            }
            c => re.push(c),
        }
        i += 1;
    }
    re.push('$');
    re
}

/// The 11 built-in AI browser tools (X03/X04), aligned 1:1 with HarnessStudio BrowserTools.swift.
pub fn browser_tool_definitions() -> Vec<ToolDefinition> {
    const SAFETY: &str = "安全规则：禁止代付/下单或输入密码、银行卡、验证码；遇到登录、验证码、支付或下单确认时调用 browser_handoff。";
    vec![
        ToolDefinition {
            name: "browser_navigate".to_string(),
            description: format!(
                "在内置无头浏览器打开 URL、域名或搜索词（Bing）；打开后用 browser_snapshot 读取页面。{SAFETY}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "URL、域名或搜索词" }
                },
                "required": ["url"]
            }),
        },
        ToolDefinition {
            name: "browser_snapshot".to_string(),
            description: "读取当前页标题、URL、带 [ref] 编号的可交互元素和文本摘录（页面变化后需重新获取）。".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "browser_click".to_string(),
            description: "点击页面元素：优先传 snapshot 的 ref 编号；若目标图标或自定义控件无 ref，可结合 browser_screenshot 传视口像素坐标 x 和 y（支付/下单按钮会被拦截；仅登录/验证码/支付时用 browser_handoff）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "integer", "description": "browser_snapshot 返回的正整数编号。按坐标点击时省略或填 0。" },
                    "x": { "type": "number", "description": "无 ref 时的兜底视口横坐标（像素，结合 browser_screenshot 使用）" },
                    "y": { "type": "number", "description": "无 ref 时的兜底视口纵坐标（像素，结合 browser_screenshot 使用）" }
                }
            }),
        },
        ToolDefinition {
            name: "browser_type".to_string(),
            description: "清空并在 ref 输入框输入文字（submit=true 按回车；拒绝密码/银行卡/验证码框）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "integer" },
                    "text": { "type": "string" },
                    "submit": { "type": "boolean", "description": "输入后按回车，默认 false" }
                },
                "required": ["ref", "text"]
            }),
        },
        ToolDefinition {
            name: "browser_scroll".to_string(),
            description: "滚动页面（down/up，amount 像素，默认一屏；滚动后需重新 snapshot）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "direction": { "type": "string", "enum": ["down", "up"] },
                    "amount": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "browser_press_key".to_string(),
            description: "按键：Enter, Tab, Escape, Backspace, Delete, Arrow*, PageUp/Down, Home, End, Space。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" }
                },
                "required": ["key"]
            }),
        },
        ToolDefinition {
            name: "browser_screenshot".to_string(),
            description: "截取当前视口图片（优先用 browser_snapshot，仅需看图/布局/验证码时使用）。".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "browser_wait".to_string(),
            description: "等待页面出现 text 或单纯等待 seconds 秒（默认 3，最多 30）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "seconds": { "type": "integer", "description": "默认 3，最多 30" },
                    "text": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "browser_back".to_string(),
            description: "后退到上一页。".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "browser_handoff".to_string(),
            description: "交由用户操作（登录/扫码/验证码/支付/下单确认），阻塞直至用户交还。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "reason": { "type": "string", "description": "需用户完成的操作说明" }
                },
                "required": ["reason"]
            }),
        },
        ToolDefinition {
            name: "browser_close".to_string(),
            description: "关闭本会话浏览器标签页（保留登录态）。".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

const TEMPORARY_MEMORY_MARKERS: [&str; 17] = [
    "this session",
    "current session",
    "this turn",
    "current turn",
    "this task",
    "current task",
    "for now",
    "just this time",
    "today only",
    "本次会话",
    "当前会话",
    "这一轮",
    "当前轮次",
    "本次任务",
    "当前任务",
    "暂时",
    "这次",
];

pub fn is_valid_memory_type(mtype: &str) -> bool {
    matches!(mtype, "user" | "feedback" | "project" | "reference")
}

pub fn slugify_memory_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.trim().to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let clipped: String = trimmed.chars().take(60).collect();
    let clipped = clipped.trim_end_matches('-');
    if clipped.is_empty() {
        "memory".to_string()
    } else {
        clipped.to_string()
    }
}

pub fn normalize_memory_text(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn strip_leading_frontmatter(body: &str) -> String {
    let mut out = body.trim().to_string();
    for _ in 0..3 {
        if !out.starts_with("---\n") && !out.starts_with("---\r\n") {
            break;
        }
        let rest = out
            .trim_start_matches("---")
            .trim_start_matches('\r')
            .trim_start_matches('\n');
        let Some(idx) = rest.find("\n---") else {
            break;
        };
        let after = rest[idx + 4..]
            .trim_start_matches('\r')
            .trim_start_matches('\n');
        out = after.trim().to_string();
    }
    out
}

pub fn has_temporary_memory_marker(name: &str, desc: &str, body: &str) -> bool {
    let hay = normalize_memory_text(&format!("{name}\n{desc}\n{body}"));
    TEMPORARY_MEMORY_MARKERS.iter().any(|m| hay.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_github_auth_env_and_redaction() {
        let auth = EphemeralGitHubAuth::new(
            "ghs_secret_123456".to_string(),
            "my-app[bot]".to_string(),
            "99+my-app[bot]@users.noreply.github.com".to_string(),
        )
        .expect("auth");
        let env = auth.subprocess_env();
        let map: std::collections::HashMap<_, _> = env.into_iter().collect();
        assert_eq!(
            map.get("GH_TOKEN").map(String::as_str),
            Some("ghs_secret_123456")
        );
        assert_eq!(
            map.get("GITHUB_TOKEN").map(String::as_str),
            Some("ghs_secret_123456")
        );
        assert_eq!(
            map.get("GIT_TERMINAL_PROMPT").map(String::as_str),
            Some("0")
        );
        assert_eq!(map.get("GIT_CONFIG_COUNT").map(String::as_str), Some("3"));
        assert_eq!(
            map.get("GIT_CONFIG_KEY_0").map(String::as_str),
            Some("http.https://github.com/.extraheader")
        );
        assert!(map
            .get("GIT_CONFIG_VALUE_0")
            .unwrap()
            .starts_with("AUTHORIZATION: basic "));

        let leaked = format!(
            "token=ghs_secret_123456 header=basic {}",
            auth.basic_auth_b64()
        );
        let redacted = auth.redact(&leaked);
        assert!(!redacted.contains("ghs_secret_123456"));
        assert!(!redacted.contains(&auth.basic_auth_b64()));
        assert!(redacted.contains("[REDACTED_GITHUB_TOKEN]"));
        assert!(redacted.contains("[REDACTED_GITHUB_AUTH]"));
    }

    #[test]
    fn persist_large_output_truncates_above_8k() {
        let tmp = std::env::temp_dir().join(format!("hg_tools_test_{}", Uuid::new_v4().simple()));
        let _ = std::fs::create_dir_all(&tmp);
        let small = "a".repeat(500);
        assert_eq!(persist_large_output(&tmp, "read_file", &small), small);

        let big = format!("HEAD_MARKER_{}_TAIL_MARKER", "x".repeat(12_000));
        let persisted = persist_large_output(&tmp, "bash", &big);
        assert!(persisted.starts_with("<persisted-output>\nFull output: "));
        assert!(persisted.contains("HEAD_MARKER_"));
        assert!(persisted.contains("_TAIL_MARKER"));
        assert!(persisted.len() < 3_000);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod isolation_tests {
    use super::*;

    fn suite(root: &Path) -> ToolSuite {
        ToolSuite::new(
            root.into(),
            root.into(),
            SandboxPolicy::default(),
            vec![],
            vec![],
            McpHub::default(),
            ProcessRegistry::new(),
        )
    }

    #[tokio::test]
    async fn a01_cancel_only_one() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let cancel = CancellationToken::new();
        let job = tools
            .exec_bash(
                &json!({"command":"sleep 20","run_in_background":true}),
                &cancel,
            )
            .await;
        let id = job
            .content
            .split_whitespace()
            .nth(3)
            .unwrap()
            .trim_end_matches('.');
        tools
            .exec_bash(
                &json!({"command":"echo unaffected","run_in_background":true}),
                &cancel,
            )
            .await;
        assert!(
            !tools
                .tasks
                .manage("cancel_background", &json!({"job_id":id}))
                .is_error
        );
        let results = tokio::time::timeout(Duration::from_secs(4), tools.finish_background())
            .await
            .unwrap();
        assert!(!cancel.is_cancelled());
        assert_eq!(results.len(), 2);
        assert_eq!(tools.tasks.get(id).unwrap().status, "cancelled");
        assert!(tools
            .tasks
            .manage("check_background", &json!({}))
            .content
            .contains("unaffected"));
    }

    #[tokio::test]
    async fn simultaneous_results_consumed_once() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let tools = suite(tmp.path());
        let cancel = CancellationToken::new();
        for i in 0..8 {
            let result = tools
                .exec_bash(
                    &json!({"command":format!("echo marker{i}"),"run_in_background":true}),
                    &cancel,
                )
                .await;
            assert!(!result.is_error);
        }
        let mut all = Vec::new();
        while tools.has_background_work() {
            all.extend(
                tokio::time::timeout(
                    Duration::from_secs(5),
                    tools.wait_for_background_results(&cancel),
                )
                .await?,
            );
        }
        assert_eq!(all.len(), 8);
        for i in 0..8 {
            assert_eq!(
                all.iter()
                    .filter(|s| s.contains(&format!("marker{i}")))
                    .count(),
                1
            );
        }
        assert!(tools.finish_background().await.is_empty());
        Ok(())
    }

    #[test]
    fn parent_baseline_survives_child_reads_and_writes_through_aliases() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let parent = suite(root);
        std::fs::write(root.join("a"), "first")?;
        std::os::unix::fs::symlink("a", root.join("alias"))?;
        std::fs::create_dir(root.join("dir"))?;
        assert!(!parent.exec_read_file(&json!({"path":"alias"})).is_error);
        let child = parent.for_subagent();
        assert!(
            !child
                .exec_write_file(&json!({"path":"dir/../a","content":"other"}))
                .is_error
        );
        assert!(!child.exec_read_file(&json!({"path":"a"})).is_error);
        let edit = json!({"path":"./a","old_text":"other","new_text":"done"});
        assert!(parent.exec_edit_file(&edit).is_error);
        assert!(
            parent
                .exec_write_file(&json!({"path":"alias","content":"unexpected"}))
                .is_error
        );
        assert_eq!(std::fs::read_to_string(root.join("a"))?, "other");
        assert!(!parent.exec_read_file(&json!({"path":"dir/../a"})).is_error);
        assert!(!parent.exec_edit_file(&edit).is_error);
        assert_eq!(std::fs::read_to_string(root.join("a"))?, "done");
        Ok(())
    }

    #[tokio::test]
    async fn f01_f02_foreground_bash_tracks_created_modified_deleted_and_checkpoints(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let rt = tempfile::tempdir()?;
        std::fs::write(root.join("keep.txt"), "original\n")?;
        std::fs::write(root.join("drop.txt"), "goodbye\n")?;

        let tracker = CheckpointTracker::new(
            root.to_path_buf(),
            rt.path(),
            "sess-f01".into(),
            "run-f01".into(),
            "main".into(),
            true,
        );
        tracker.set_anchor_message_count(2);
        let tools = ToolSuite::new(
            root.into(),
            rt.path().into(),
            SandboxPolicy {
                enabled: false,
                ..Default::default()
            },
            vec![],
            vec![],
            McpHub::default(),
            ProcessRegistry::new(),
        )
        .with_checkpoints(tracker);
        let cancel = CancellationToken::new();

        // Read-only command should not emit diffs or checkpoints.
        let ro = tools.exec_bash(&json!({"command": "ls"}), &cancel).await;
        assert!(!ro.is_error);
        assert!(ro.file_diffs.is_empty());
        assert!(ro.checkpoint.is_none());

        // Mutating foreground command creates, modifies, and deletes files.
        let mut_out = tools
            .exec_bash(
                &json!({"command": "printf 'updated\\n' > keep.txt && printf 'fresh\\n' > added.txt && rm drop.txt"}),
                &cancel,
            )
            .await;
        assert!(!mut_out.is_error);
        assert_eq!(mut_out.file_diffs.len(), 3);
        let kinds: std::collections::HashMap<_, _> = mut_out
            .file_diffs
            .iter()
            .map(|d| (d.path.as_str(), d.change_kind.as_str()))
            .collect();
        assert_eq!(kinds.get("added.txt"), Some(&"created"));
        assert_eq!(kinds.get("keep.txt"), Some(&"modified"));
        assert_eq!(kinds.get("drop.txt"), Some(&"deleted"));
        for d in &mut_out.file_diffs {
            assert_eq!(d.tool_name, "bash");
            assert_eq!(d.session_id, "sess-f01");
            assert_eq!(d.agent_name, "main");
            assert_eq!(d.anchor_message_count, Some(2));
            assert!(!d.checkpoint_id.is_empty());
        }
        let cp = mut_out.checkpoint.expect("checkpoint created");
        assert_eq!(cp.changes.len(), 3);
        let (cps, blobs) = tools.checkpoints.snapshot_for_commit();
        assert_eq!(cps.len(), 1);
        assert!(blobs.len() >= 3);
        Ok(())
    }

    #[tokio::test]
    async fn f05_read_image_and_text_only_guard() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let rt = tempfile::tempdir()?;
        // Valid 1x1 red PNG
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        let png_bytes =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, png_b64)?;
        std::fs::write(root.join("sample.png"), &png_bytes)?;

        let cancel = CancellationToken::new();
        let vision_tools = suite(root).with_model_vision("gpt-4o".into(), true);

        // read_file on PNG directs model to read_image.
        let rf = vision_tools.exec_read_file(&json!({"path": "sample.png"}));
        assert!(rf.is_error);
        assert!(rf.content.contains("read_image"));

        // read_image succeeds and attaches actual image bytes.
        let ri = vision_tools
            .execute("read_image", &json!({"path": "sample.png"}), &cancel)
            .await;
        assert!(!ri.is_error, "unexpected error: {}", ri.content);
        assert_eq!(ri.images.len(), 1);
        assert_eq!(ri.images[0].mime_type, "image/png");
        assert_eq!(ri.images[0].width, 1);
        assert_eq!(ri.images[0].height, 1);

        // Known text-only model rejects read_image before loading.
        let text_only = ToolSuite::new(
            root.into(),
            rt.path().into(),
            SandboxPolicy::default(),
            vec![],
            vec![],
            McpHub::default(),
            ProcessRegistry::new(),
        )
        .with_model_vision("deepseek-chat".into(), false);
        let denied = text_only
            .execute("read_image", &json!({"path": "sample.png"}), &cancel)
            .await;
        assert!(denied.is_error);
        assert!(denied.images.is_empty());
        assert!(denied.content.contains("does not support image input"));
        Ok(())
    }

    #[test]
    fn f07_grep_filters_literal_context_and_truncation_feedback() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        std::fs::create_dir_all(root.join("src"))?;
        std::fs::create_dir_all(root.join("docs"))?;
        std::fs::write(
            root.join("src/app.rs"),
            "line1\nfn special(a: [i32; 2]) {\n    let x = a[0] + (1 * 2)?;\n    println!(\"HELLO_MIXED\");\n}\nline6\n",
        )?;
        std::fs::write(
            root.join("docs/notes.md"),
            "hello_mixed in docs\nfn special(a: [i32; 2]) in docs\n",
        )?;
        // File with many matches for truncation test
        let many = (1..=15)
            .map(|i| format!("hit_marker_{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(root.join("src/many.rs"), &many)?;

        let tools = suite(root);

        // 1. literal=true matches regex metacharacters cleanly
        let lit = tools.exec_grep(&json!({
            "pattern": "a[0] + (1 * 2)?",
            "literal": true,
            "include": "*.rs"
        }));
        assert!(!lit.is_error);
        assert!(lit.content.contains("src/app.rs:3:"));
        assert!(!lit.content.contains("invalid regex"));

        // 2. case_insensitive + include filter
        let ci = tools.exec_grep(&json!({
            "pattern": "hello_mixed",
            "case_insensitive": true,
            "include": "*.rs"
        }));
        assert!(!ci.is_error);
        assert!(ci.content.contains("src/app.rs:4:"));
        assert!(!ci.content.contains("docs/notes.md"));

        // 3. context lines use '-' separator for neighbors and ':' for match
        let ctx = tools.exec_grep(&json!({
            "pattern": "HELLO_MIXED",
            "path": "src/app.rs",
            "context": 1
        }));
        assert!(!ctx.is_error);
        assert!(ctx.content.contains("src/app.rs-3-"));
        assert!(ctx.content.contains("src/app.rs:4:"));
        assert!(ctx.content.contains("src/app.rs-5-"));

        // 4. limit truncation explicitly reports remaining matches and how to narrow
        let capped = tools.exec_grep(&json!({
            "pattern": "hit_marker_",
            "limit": 5
        }));
        assert!(!capped.is_error);
        assert!(capped.content.contains("10 more matches"));
        assert!(capped.content.contains("narrow"));
        Ok(())
    }

    #[test]
    fn f07_glob_deep_nesting_and_truncation_feedback() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        // Deeper than legacy max_depth(12)
        let mut deep = root.to_path_buf();
        for i in 1..=15 {
            deep = deep.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&deep)?;
        std::fs::write(deep.join("deep_leaf.txt"), "found")?;

        for i in 0..12 {
            std::fs::write(root.join(format!("item_{i:02}.log")), "x")?;
        }

        let tools = suite(root);
        let deep_res = tools.exec_glob(&json!({"pattern": "**/deep_leaf.txt"}));
        assert!(!deep_res.is_error);
        assert!(deep_res.content.contains("deep_leaf.txt"));

        let capped = tools.exec_glob(&json!({"pattern": "*.log", "limit": 5}));
        assert!(!capped.is_error);
        assert!(capped.content.contains("7 more matches omitted"));
        assert!(capped.content.contains("narrow"));
        Ok(())
    }

    #[test]
    fn read_file_caps_output_below_large_result_spill_limit() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut content = String::new();
        for i in 1..=150 {
            content.push_str(&format!("line-{i:03}-{}\n", "a".repeat(92)));
        }
        std::fs::write(root.join("big.txt"), content)?;
        let tools = suite(root);
        let first = tools.exec_read_file(&json!({"path": "big.txt", "offset": 1, "limit": 350}));
        assert!(!first.is_error);
        assert!(
            first.content.chars().count() <= LARGE_RESULT_CHAR_LIMIT,
            "read_file output ({} chars) must stay under LARGE_RESULT_CHAR_LIMIT ({})",
            first.content.chars().count(),
            LARGE_RESULT_CHAR_LIMIT
        );
        let persisted = persist_large_output(root, "read_file", &first.content);
        assert_eq!(persisted, first.content);
        assert!(first.content.contains("Pass offset="));
        assert!(first.content.contains("to continue."));

        std::fs::write(root.join("single_long.txt"), "z".repeat(12_000))?;
        let single = tools.exec_read_file(&json!({"path": "single_long.txt"}));
        assert!(!single.is_error);
        assert!(single.content.chars().count() <= LARGE_RESULT_CHAR_LIMIT);
        assert!(single.content.contains("[line truncated]"));
        Ok(())
    }
}

#[tokio::test]
async fn batch5_spill_resolves_without_network() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let client =
        artifacts::ArtifactClient::new("http://127.0.0.1:0".into(), "s".into(), String::new())?;
    let raw = "abcdef\n".repeat(1600);
    let preview = persist_output(tmp.path(), "bash", &raw, Some(&client));
    let path = std::fs::read_dir(tmp.path().join("tool-results"))?
        .next()
        .ok_or("no spill")??
        .path();
    if !harness_llm::experiments::enabled("63") {
        assert!(preview.contains(&path.to_string_lossy().to_string()));
        return Ok(());
    }
    let id = client.spill_id(&path).ok_or("missing id")?;
    assert!(preview.contains(&format!("Full output: artifact://{id}\n")));
    assert!(!preview.contains(&tmp.path().to_string_lossy().to_string()));
    let read = artifacts::lookup(
        Some(&client),
        Some(&id),
        &json!({"offset":2,"limit":1}),
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(read.content, "abcdef\n");
    std::fs::write(path, raw.replace('a', "z"))?;
    assert!(
        artifacts::lookup(
            Some(&client),
            Some(&id),
            &json!({}),
            &CancellationToken::new()
        )
        .await
        .is_error
    );
    Ok(())
}

#[test]
fn browser_tools_hidden_when_sandbox_network_manually_disabled() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let browser_mgr = BrowserManager::new("test-worker".into());
    let mut access = ToolAccessConfig::default();
    access.browser_enabled = true;
    access.allow_browser = true;

    let net_on = ToolSuite::new(
        tmp.path().to_path_buf(),
        tmp.path().to_path_buf(),
        SandboxPolicy {
            enabled: true,
            allow_network: true,
            extra_writable_paths: Vec::new(),
            protected_write_paths: Vec::new(),
        },
        Vec::new(),
        Vec::new(),
        McpHub::default(),
        ProcessRegistry::new(),
    )
    .with_tool_access(access.clone())
    .with_browser("s1".into(), Arc::clone(&browser_mgr), |_| {});
    assert!(net_on.definitions().iter().any(|d| d.name == "browser_navigate"));

    let net_off = ToolSuite::new(
        tmp.path().to_path_buf(),
        tmp.path().to_path_buf(),
        SandboxPolicy {
            enabled: true,
            allow_network: false,
            extra_writable_paths: Vec::new(),
            protected_write_paths: Vec::new(),
        },
        Vec::new(),
        Vec::new(),
        McpHub::default(),
        ProcessRegistry::new(),
    )
    .with_tool_access(access)
    .with_browser("s2".into(), browser_mgr, |_| {});
    assert!(!net_off.definitions().iter().any(|d| d.name.starts_with("browser_")));
    Ok(())
}
