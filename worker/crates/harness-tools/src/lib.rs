pub mod artifacts;
pub mod checkpoints;
pub mod images;
pub mod mcp;
pub mod permissions;

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dashmap::DashMap;
use harness_llm::ToolDefinition;
use harness_proto::harness::v1::{
    CheckpointRecord, FileChangeDiff, ImageRef, McpDiscovery, SandboxPolicy, SkillBundle, TodoItem,
    TodoStatus,
};
use harness_sandbox::{run_shell_command, ProcessRegistry, SandboxConfig};
use ignore::WalkBuilder;
use regex::Regex;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::checkpoints::CheckpointTracker;
use crate::mcp::McpHub;

#[derive(Debug, Clone)]
pub struct ToolExecutionOutput {
    pub content: String,
    pub is_error: bool,
    pub file_diffs: Vec<FileChangeDiff>,
    pub checkpoint: Option<CheckpointRecord>,
    pub updated_todos: Option<Vec<TodoItem>>,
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
const LARGE_RESULT_PREVIEW_CHARS: usize = 2_000;

/// Persists oversized tool output to runtime_dir/tool-results and returns a compact
/// head+tail preview matching HarnessStudio's <persisted-output> format.
pub fn persist_large_output(runtime_dir: &Path, label: &str, raw: &str) -> String {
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
    let file_name = format!(
        "{}_{}.txt",
        if safe_label.is_empty() {
            "output"
        } else {
            &safe_label
        },
        &Uuid::new_v4().simple().to_string()[..8]
    );
    let spill_path = out_dir.join(&file_name);
    let partial = out_dir.join(format!(".{file_name}.partial"));
    let preview = head_tail_preview(raw, LARGE_RESULT_PREVIEW_CHARS);
    // Partial writes must never be selected for delivery.
    if let Err(e) = std::fs::create_dir_all(&out_dir)
        .and_then(|_| std::fs::write(&partial, raw))
        .and_then(|_| std::fs::rename(&partial, &spill_path))
    {
        return format!("[full tool output could not be saved: {e}]\n{preview}");
    }
    format!(
        "<persisted-output>\nFull output: {}\nPreview:\n{}\n</persisted-output>",
        spill_path.display(),
        preview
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
    pub skills: Vec<SkillBundle>,
    pub mcp_hub: Arc<McpHub>,
    pub proc_registry: Arc<ProcessRegistry>,
    observations: DashMap<PathBuf, [u8; 32]>,
    todos: Mutex<Vec<TodoItem>>,
    background: Arc<Mutex<BackgroundJobs>>,
    bg_notify: Arc<tokio::sync::Notify>,
    stop_jobs: CancellationToken,
    pub artifacts: Option<artifacts::ArtifactClient>,
    github_auth: Option<Arc<EphemeralGitHubAuth>>,
    mcp_status_sink: Option<Arc<dyn Fn(McpDiscovery) + Send + Sync>>,
    pub checkpoints: CheckpointTracker,
    model_name: String,
    model_accepts_images: bool,
}

impl ToolSuite {
    pub fn new(
        workspace: PathBuf,
        runtime_dir: PathBuf,
        sandbox_policy: SandboxPolicy,
        skills: Vec<SkillBundle>,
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
            background: Arc::default(),
            bg_notify: Arc::new(tokio::sync::Notify::new()),
            stop_jobs: CancellationToken::new(),
            artifacts: None,
            github_auth: None,
            mcp_status_sink: None,
            checkpoints,
            model_name: String::new(),
            model_accepts_images: true,
        }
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

    // Each invocation owns its checklist and file versions. Processes and
    // background delivery still belong to the enclosing run.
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
            background: self.background.clone(),
            bg_notify: self.bg_notify.clone(),
            stop_jobs: self.stop_jobs.clone(),
            artifacts: self.artifacts.clone(),
            github_auth: self.github_auth.clone(),
            mcp_status_sink: self.mcp_status_sink.clone(),
            checkpoints: self.checkpoints.for_subagent("subagent"),
            model_name: self.model_name.clone(),
            model_accepts_images: self.model_accepts_images,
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
        self.stop_jobs.cancel();
        let mut remaining = Vec::new();
        let wait = CancellationToken::new();
        while self.has_background_work() {
            remaining.extend(self.wait_for_background_results(&wait).await);
        }
        remaining
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let mut defs = vec![
            ToolDefinition {
                name: "bash".to_string(),
                description: "Run a zsh shell command inside the macOS Seatbelt sandbox by default (writable: workspace and /tmp; network disabled unless allowed). Set bypass_sandbox=true ONLY when network access or host paths outside workspace are required.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Shell command to execute" },
                        "bypass_sandbox": { "type": "boolean", "description": "Set true only when network or paths outside workspace are needed" },
                        "run_in_background": { "type": "boolean", "description": "Run asynchronously in background" },
                        "timeout": { "type": "integer", "description": "Timeout in seconds (default 120, max 1800)" }
                    },
                    "required": ["command"]
                }),
            },
            ToolDefinition {
                name: "read_file".to_string(),
                description: "Read UTF-8 text by path or artifact://ID (1-based offset and line limit). For images, use read_image.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "offset": { "type": "integer", "description": "1-based starting line" },
                        "byte_offset": { "type": "integer", "description": "For artifact:// only, read a binary slice as base64 from this zero-based byte offset" },
                        "limit": { "type": "integer", "description": "Maximum number of lines to return" }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "read_image".to_string(),
                description: "Read an image file (PNG, JPEG, WebP, GIF, HEIC, TIFF, BMP) by workspace path or artifact://ID and attach it for visual inspection.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to the image file or artifact://ID" }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "write_file".to_string(),
                description: "Write UTF-8 content to a file (automatically creates parent directories).".to_string(),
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
                description: "Replace exact text in a file. Pass old_text + new_text for a single edit, or edits=[{old_text, new_text, replace_all?}] for atomic multi-edit.".to_string(),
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
                description: "Find files in the workspace matching a substring or glob suffix/pattern.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string", "description": "Glob or filename pattern (e.g. '*.rs' or 'src/')" }
                    },
                    "required": ["pattern"]
                }),
            },
            ToolDefinition {
                name: "grep".to_string(),
                description: "Search file contents in the workspace using a regular expression.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string", "description": "Regular expression pattern" },
                        "path": { "type": "string", "description": "Optional subdirectory or file path" }
                    },
                    "required": ["pattern"]
                }),
            },
            ToolDefinition {
                name: "todo_write".to_string(),
                description: "Update the structured todo checklist for the current task (at most one item may be in_progress).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "todos": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "content": { "type": "string" },
                                    "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] },
                                    "active_form": { "type": "string" }
                                },
                                "required": ["content", "status"]
                            }
                        }
                    },
                    "required": ["todos"]
                }),
            },
        ];

        if !self.skills.is_empty() {
            defs.push(ToolDefinition {
                name: "load_skill".to_string(),
                description:
                    "Load full SKILL.md instructions and bundled script paths for a named skill."
                        .to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Skill name to load" }
                    },
                    "required": ["name"]
                }),
            });
        }

        defs.push(ToolDefinition {
            name: "subagent".to_string(),
            description: "Delegate a focused subtask to an isolated child agent with its own context, turn limit, and timeout.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Clear task description and expected output for the subagent" },
                    "readonly": { "type": "boolean", "description": "Restrict subagent to read-only inspection tools (default false)" },
                    "max_turns": { "type": "integer", "description": "Optional turn ceiling override (defaults to policy subagent_max_turns)" },
                    "timeout_seconds": { "type": "integer", "description": "Optional wall-clock timeout in seconds (defaults to policy subagent_timeout_seconds)" }
                },
                "required": ["prompt"]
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
        defs.extend(self.mcp_hub.tool_definitions());
        defs
    }

    pub fn definitions_for_subagent(&self, readonly: bool) -> Vec<ToolDefinition> {
        self.definitions()
            .into_iter()
            .filter(|d| {
                if d.name == "subagent" {
                    return false;
                }
                if readonly
                    && (matches!(d.name.as_str(), "write_file" | "edit_file" | "connect_mcp")
                        || d.name.starts_with("mcp__"))
                {
                    return false;
                }
                true
            })
            .collect()
    }

    pub async fn execute(
        &self,
        tool_name: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> ToolExecutionOutput {
        let mut out = match tool_name {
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
            "todo_write" => self.exec_todo_write(input),
            "load_skill" => self.exec_load_skill(input),
            "connect_mcp" => self.exec_connect_mcp(input).await,
            other if self.mcp_hub.has_tool(other) => {
                match self.mcp_hub.call_tool(other, input).await {
                    Ok(outcome) => ToolExecutionOutput {
                        content: outcome.content,
                        is_error: outcome.is_error,
                        file_diffs: Vec::new(),
                        checkpoint: None,
                        updated_todos: None,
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
        out.content = persist_large_output(&self.runtime_dir, tool_name, &out.content);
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
        };

        if input
            .get("run_in_background")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let job_id = format!("bg_{}", &Uuid::new_v4().simple().to_string()[..8]);
            let cmd_owned = cmd.to_string();
            let reg = Arc::clone(&self.proc_registry);
            let jobs = Arc::clone(&self.background);
            let notify = Arc::clone(&self.bg_notify);
            let gh_bg = self.github_auth.clone();
            let runtime = self.runtime_dir.clone();
            let cancel_clone = cancel.clone();
            let stop = self.stop_jobs.clone();
            let jid = job_id.clone();
            jobs.lock().unwrap_or_else(|e| e.into_inner()).running += 1;
            tokio::spawn(async move {
                let outcome = tokio::select! {
                    biased;
                    _ = stop.cancelled() => Err(harness_sandbox::SandboxError::Cancelled),
                    result = run_shell_command(
                        &cmd_owned,
                        &sb_cfg,
                        Duration::from_secs(1800),
                        &reg,
                        &cancel_clone,
                    ) => result,
                };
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
                let result = persist_large_output(&runtime, "background", &safe);
                let mut state = jobs.lock().unwrap_or_else(|e| e.into_inner());
                state.ready.push(result);
                state.running -= 1;
                notify.notify_one();
            });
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
                out.is_error = res.exit_code != 0;
                out
            }
            Err(e) => ToolExecutionOutput::err(e.to_string()),
        };

        if let Some(ref before) = before_tree {
            let (diffs, cp) = self.checkpoints.record_workspace_mutation(before, cmd);
            out.file_diffs = diffs;
            out.checkpoint = cp;
        }
        out
    }

    async fn exec_read_image(&self, input: &Value, cancel: &CancellationToken) -> ToolExecutionOutput {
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
                return ToolExecutionOutput::err(format!("'{raw_p}' is a directory, not an image file"));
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

        let mut rendered: Vec<String> = slice
            .iter()
            .take(max_lines)
            .enumerate()
            .map(|(idx, line)| format!("{:>5}: {}", offset + idx + 1, line))
            .collect();
        if slice.len() > max_lines {
            rendered.push(format!(
                "... ({} more lines; total {} lines. Pass offset/limit to read more.)",
                slice.len() - max_lines,
                total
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
        let Some(pattern) = input.get("pattern").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("pattern is required");
        };
        let regex_pat = glob_to_regex(pattern);
        let matcher = Regex::new(&regex_pat).ok();
        let mut matches = Vec::new();

        for entry in WalkBuilder::new(&self.workspace)
            .hidden(false)
            .git_ignore(true)
            .max_depth(Some(12))
            .build()
            .flatten()
        {
            if entry.file_type().is_some_and(|ft| ft.is_file()) {
                if let Ok(rel) = entry.path().strip_prefix(&self.workspace) {
                    let rel_str = rel.to_string_lossy();
                    if rel_str.starts_with(".git/") || rel_str.starts_with(".harness_runtime/") {
                        continue;
                    }
                    let matched = match &matcher {
                        Some(re) => re.is_match(&rel_str),
                        None => rel_str.contains(pattern),
                    };
                    if matched {
                        matches.push(rel_str.into_owned());
                        if matches.len() >= 500 {
                            break;
                        }
                    }
                }
            }
        }
        matches.sort();
        if matches.is_empty() {
            ToolExecutionOutput::ok("(no matching files)")
        } else {
            ToolExecutionOutput::ok(matches.join("\n"))
        }
    }

    fn exec_grep(&self, input: &Value) -> ToolExecutionOutput {
        let Some(pattern) = input.get("pattern").and_then(Value::as_str) else {
            return ToolExecutionOutput::err("pattern is required");
        };
        let re = match Regex::new(pattern) {
            Ok(r) => r,
            Err(e) => return ToolExecutionOutput::err(format!("invalid regex: {e}")),
        };
        let root = input
            .get("path")
            .and_then(Value::as_str)
            .map(|p| self.resolve_path(p))
            .unwrap_or_else(|| self.workspace.clone());

        let mut hits = Vec::new();
        for entry in WalkBuilder::new(&root)
            .hidden(false)
            .git_ignore(true)
            .max_depth(Some(12))
            .build()
            .flatten()
        {
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let p = entry.path();
            let rel_str = p
                .strip_prefix(&self.workspace)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned();
            if rel_str.starts_with(".git/") || rel_str.starts_with(".harness_runtime/") {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(p) else {
                continue;
            };
            for (idx, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    let snippet: String = line.chars().take(240).collect();
                    hits.push(format!("{}:{}: {}", rel_str, idx + 1, snippet));
                    if hits.len() >= 250 {
                        hits.push("... (truncated at 250 matches)".to_string());
                        return ToolExecutionOutput::ok(hits.join("\n"));
                    }
                }
            }
        }
        if hits.is_empty() {
            ToolExecutionOutput::ok("(no matches)")
        } else {
            ToolExecutionOutput::ok(hits.join("\n"))
        }
    }

    fn exec_todo_write(&self, input: &Value) -> ToolExecutionOutput {
        let Some(arr) = input.get("todos").and_then(Value::as_array) else {
            return ToolExecutionOutput::err("todos array is required");
        };
        let mut items = Vec::with_capacity(arr.len());
        let mut in_progress_count = 0usize;
        for (idx, raw) in arr.iter().enumerate() {
            let content = raw
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if content.is_empty() {
                continue;
            }
            let st_str = raw
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("pending");
            let status = match st_str {
                "in_progress" => {
                    in_progress_count += 1;
                    TodoStatus::InProgress
                }
                "completed" | "done" => TodoStatus::Completed,
                _ => TodoStatus::Pending,
            };
            if in_progress_count > 1 {
                return ToolExecutionOutput::err(
                    "At most one todo item may be 'in_progress' at a time.",
                );
            }
            let active_form = raw
                .get("active_form")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            items.push(TodoItem {
                id: format!("todo_{}", idx + 1),
                content,
                status: status as i32,
                active_form,
            });
        }
        if let Ok(mut guard) = self.todos.lock() {
            *guard = items.clone();
        }
        let mut out = ToolExecutionOutput::ok(format!("Updated {} todo items.", items.len()));
        out.updated_todos = Some(items);
        out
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
            return ToolExecutionOutput::err(format!("skill '{name}' is not enabled for this run"));
        };
        let skill_dir = self.runtime_dir.join("skills").join(&sk.name);
        let mut out = format!(
            "# Skill: {}\nBase directory: {}\n\n{}",
            sk.name,
            skill_dir.display(),
            sk.skill_md
        );
        if !sk.bundled_files.is_empty() {
            out.push_str("\n\n## Bundled Files\n");
            for f in &sk.bundled_files {
                out.push_str(&format!("- {}\n", skill_dir.join(&f.rel_path).display()));
            }
        }
        ToolExecutionOutput::ok(out)
    }

}

fn glob_to_regex(pat: &str) -> String {
    let mut re = String::from("(?i)");
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    re.push_str(".*");
                    i += 2;
                    continue;
                }
                re.push_str("[^/]*");
            }
            '?' => re.push('.'),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(chars[i]);
            }
            c => re.push(c),
        }
        i += 1;
    }
    if !pat.contains('/') && !pat.starts_with('*') {
        format!("(^|/){re}")
    } else {
        re
    }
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
    async fn f01_f02_foreground_bash_tracks_created_modified_deleted_and_checkpoints() -> Result<(), Box<dyn std::error::Error>> {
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
        let ro = tools
            .exec_bash(&json!({"command": "ls"}), &cancel)
            .await;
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
        let png_bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, png_b64)?;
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
}
