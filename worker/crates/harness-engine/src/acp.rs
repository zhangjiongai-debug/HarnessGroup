//! External Agent Client Protocol (ACP) client, probe/test, execution governance, and audit (X01–X02).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use harness_proto::harness::v1::{
    mcp_server_spec, run_event, AcpAgentSpec, ActivityCategory, BackgroundTask, ExecutionPolicy,
    FileChangeDiff, GrantKind, InterruptDecision, InterruptKind, InterruptRequest,
    InterruptResolution, McpServerSpec, PermissionMode, RevokeSessionGrantCommand, RunEvent,
    RunStatus, RunStatusChanged, SandboxPolicy, SessionGrant,
};
use harness_sandbox::{run_shell_command, ProcessRegistry, SandboxConfig};
use harness_tools::checkpoints::CheckpointTracker;
use harness_tools::permissions::{evaluate_permission, is_read_only_shell, PermissionOutcome};
use harness_tools::tasks::Tasks;
use harness_tools::{ToolExecutionOutput, ToolSuite};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::agents::{Parent, Tree};
use crate::{now_ms, EventSequencer, InterruptBridge};

const ACP_META_DEFAULT_MODE: &str = "__HARNESS_ACP_DEFAULT_MODE__";
const ACP_META_AUTH_METHOD_ID: &str = "__HARNESS_ACP_AUTH_METHOD_ID__";
const ACP_META_PASS_MCP: &str = "__HARNESS_ACP_PASS_MCP__";
const ACP_META_MAIN_MODEL: &str = "__HARNESS_ACP_MAIN_MODEL__";
const ACP_META_MAIN_REASONING_EFFORT: &str = "__HARNESS_ACP_MAIN_REASONING_EFFORT__";
const ACP_META_SUBAGENT_MODEL: &str = "__HARNESS_ACP_SUBAGENT_MODEL__";
const ACP_META_SUBAGENT_REASONING_EFFORT: &str = "__HARNESS_ACP_SUBAGENT_REASONING_EFFORT__";
const ACP_META_COMPACTION_MODEL: &str = "__HARNESS_ACP_COMPACTION_MODEL__";
const ACP_META_COMPACTION_REASONING_EFFORT: &str = "__HARNESS_ACP_COMPACTION_REASONING_EFFORT__";
const ACP_AUDIT_ACTIVITY_PREFIX: &str = "__HARNESS_ACP_AUDIT__:";
pub const ACP_PROBE_SESSION_ID: &str = "__acp_probe__";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpModelConfig {
    #[serde(default)]
    pub main_model: String,
    #[serde(default)]
    pub main_reasoning_effort: String,
    #[serde(default)]
    pub subagent_model: String,
    #[serde(default)]
    pub subagent_reasoning_effort: String,
    #[serde(default)]
    pub compaction_model: String,
    #[serde(default)]
    pub compaction_reasoning_effort: String,
}

impl AcpModelConfig {
    pub fn is_empty(&self) -> bool {
        self.main_model.trim().is_empty()
            && self.main_reasoning_effort.trim().is_empty()
            && self.subagent_model.trim().is_empty()
            && self.subagent_reasoning_effort.trim().is_empty()
            && self.compaction_model.trim().is_empty()
            && self.compaction_reasoning_effort.trim().is_empty()
    }

    fn env_pairs(&self) -> Vec<(&'static str, &str)> {
        let mut out = Vec::new();
        for (k, v) in [
            ("HARNESS_ACP_MAIN_MODEL", self.main_model.trim()),
            (
                "HARNESS_ACP_MAIN_REASONING_EFFORT",
                self.main_reasoning_effort.trim(),
            ),
            ("HARNESS_ACP_SUBAGENT_MODEL", self.subagent_model.trim()),
            (
                "HARNESS_ACP_SUBAGENT_REASONING_EFFORT",
                self.subagent_reasoning_effort.trim(),
            ),
            ("HARNESS_ACP_COMPACTION_MODEL", self.compaction_model.trim()),
            (
                "HARNESS_ACP_COMPACTION_REASONING_EFFORT",
                self.compaction_reasoning_effort.trim(),
            ),
        ] {
            if !v.is_empty() {
                out.push((k, v));
            }
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpAgentConfig {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub default_mode: String,
    #[serde(default)]
    pub auth_method_id: String,
    #[serde(default = "default_true")]
    pub pass_mcp_servers: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub model_config: AcpModelConfig,
}

fn default_true() -> bool {
    true
}

impl AcpAgentConfig {
    pub fn from_proto(spec: &AcpAgentSpec) -> Self {
        let mut env = HashMap::new();
        let mut default_mode = String::new();
        let mut auth_method_id = String::new();
        let mut pass_mcp_servers = true;
        let mut model_config = AcpModelConfig::default();
        for (k, v) in &spec.env {
            match k.as_str() {
                ACP_META_DEFAULT_MODE => default_mode = v.clone(),
                ACP_META_AUTH_METHOD_ID => auth_method_id = v.clone(),
                ACP_META_PASS_MCP => pass_mcp_servers = v != "false",
                ACP_META_MAIN_MODEL => model_config.main_model = v.trim().to_string(),
                ACP_META_MAIN_REASONING_EFFORT => {
                    model_config.main_reasoning_effort = v.trim().to_string()
                }
                ACP_META_SUBAGENT_MODEL => model_config.subagent_model = v.trim().to_string(),
                ACP_META_SUBAGENT_REASONING_EFFORT => {
                    model_config.subagent_reasoning_effort = v.trim().to_string()
                }
                ACP_META_COMPACTION_MODEL => model_config.compaction_model = v.trim().to_string(),
                ACP_META_COMPACTION_REASONING_EFFORT => {
                    model_config.compaction_reasoning_effort = v.trim().to_string()
                }
                other if other.starts_with("__HARNESS_ACP_") => {}
                _ => {
                    env.insert(k.clone(), v.clone());
                }
            }
        }
        Self {
            id: spec.id.clone(),
            name: spec.name.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            env,
            default_mode,
            auth_method_id,
            pass_mcp_servers,
            enabled: true,
            model_config,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpProbePayload {
    pub op: String,
    #[serde(default)]
    pub agent: Option<AcpAgentConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpAuthMethod {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpOptionInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpDetectResponse {
    pub agents: Vec<AcpAgentConfig>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpTestResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_warning: String,
    #[serde(default)]
    pub agent_info: String,
    #[serde(default)]
    pub protocol_version: i64,
    #[serde(default)]
    pub supports_load_session: bool,
    #[serde(default)]
    pub auth_methods: Vec<AcpAuthMethod>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_models: Vec<AcpOptionInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_reasoning_efforts: Vec<AcpOptionInfo>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_model_id: String,
    #[serde(default)]
    pub stderr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AcpAuditPayload {
    id: String,
    agent: String,
    acp_session_id: String,
    started_at_ms: i64,
    duration_ms: i64,
    tool_calls: usize,
    files_changed: Vec<String>,
    stop_reason: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    worktree: String,
}

#[derive(Debug, Clone)]
pub struct AcpDelegateRequest {
    pub agent: String,
    pub prompt: String,
    pub session_id: Option<String>,
    pub mode: Option<String>,
    pub title: Option<String>,
    pub worktree: Option<String>,
    pub background: bool,
    pub timeout_seconds: Option<i32>,
}

impl AcpDelegateRequest {
    pub fn from_delegate_input(input: &Value) -> Result<Self, String> {
        let agent = input["agent"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        let prompt = input["prompt"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if agent.is_empty() {
            return Err("delegate_agent requires agent".to_string());
        }
        if prompt.is_empty() {
            return Err("delegate_agent requires prompt".to_string());
        }
        Ok(Self {
            agent,
            prompt,
            session_id: input["session_id"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            mode: input["mode"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            title: input["description"]
                .as_str()
                .or_else(|| input["title"].as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            worktree: input["worktree"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            background: input["run_in_background"].as_bool().unwrap_or(false),
            timeout_seconds: input["timeout_seconds"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok()),
        })
    }

    pub fn from_subagent_input(input: &Value) -> Option<Result<Self, String>> {
        let raw_agent = input["agent"]
            .as_str()
            .or_else(|| input["role"].as_str())
            .map(str::trim)?;
        let rest = raw_agent
            .strip_prefix("acp:")
            .or_else(|| raw_agent.strip_prefix("ACP:"))?;
        let agent = rest.trim().to_string();
        let prompt = input["prompt"].as_str().unwrap_or("").trim().to_string();
        if agent.is_empty() {
            return Some(Err("subagent acp:<name> requires agent name".to_string()));
        }
        if prompt.is_empty() {
            return Some(Err("subagent requires prompt".to_string()));
        }
        let mode = input["mode"].as_str().map(str::trim).and_then(|m| {
            let lower = m.to_lowercase();
            if m.is_empty() || matches!(lower.as_str(), "readonly" | "read_only" | "read-only" | "write") {
                None
            } else {
                Some(m.to_string())
            }
        });
        Some(Ok(Self {
            agent,
            prompt,
            session_id: input["session_id"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            mode,
            title: input["description"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            worktree: input["worktree"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            background: input["run_in_background"].as_bool().unwrap_or(false),
            timeout_seconds: input["timeout_seconds"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok()),
        }))
    }
}

#[derive(Debug, Clone)]
pub enum AcpError {
    Launch(String),
    NotRunning,
    Exited(String),
    Timeout(String),
    Rpc { code: i64, message: String },
    Protocol(String),
}

impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Launch(m) => write!(f, "无法启动外部智能体：{m}"),
            Self::NotRunning => write!(f, "外部智能体进程未运行"),
            Self::Exited(m) => {
                if m.is_empty() {
                    write!(f, "外部智能体进程已退出")
                } else {
                    write!(f, "外部智能体进程已退出：{m}")
                }
            }
            Self::Timeout(m) => write!(f, "等待外部智能体响应超时（{m}）"),
            Self::Rpc { code, message } => write!(f, "外部智能体返回错误 {code}：{message}"),
            Self::Protocol(m) => write!(f, "ACP 协议错误：{m}"),
        }
    }
}

impl std::error::Error for AcpError {}

fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    if s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_./:@+,-".contains(&b))
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn build_shell_command(command: &str, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(1 + args.len());
    parts.push(command.trim().to_string());
    for a in args {
        parts.push(shell_quote(a));
    }
    parts.join(" ")
}

const KNOWN_ACP_AGENTS: &[(&str, &str, &[&str])] = &[
    ("grok-build", "grok", &["agent", "stdio"]),
    ("claude-code", "claude-code-acp", &[]),
    ("codex", "codex-acp", &[]),
    ("qwen", "qwen", &["--experimental-acp"]),
    ("goose", "goose", &["acp"]),
    ("antigravity", "agy", &["acp"]),
];

fn login_shell() -> &'static str {
    if Path::new("/bin/zsh").exists() {
        "/bin/zsh"
    } else {
        "/bin/sh"
    }
}

/// Detects known ACP-capable CLIs on the worker's PATH.
pub async fn detect_agents() -> AcpDetectResponse {
    let mut found = Vec::new();
    let shell = login_shell();
    for (name, binary, args) in KNOWN_ACP_AGENTS {
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new(shell)
                .args(["-lc", &format!("command -v {binary}")])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output(),
        )
        .await;
        if let Ok(Ok(output)) = out {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(path) = text
                    .lines()
                    .map(str::trim)
                    .find(|line| line.starts_with('/'))
                {
                    found.push(AcpAgentConfig {
                        id: String::new(),
                        name: (*name).to_string(),
                        command: shell_quote(path),
                        args: args.iter().map(|s| (*s).to_string()).collect(),
                        env: HashMap::new(),
                        default_mode: String::new(),
                        auth_method_id: String::new(),
                        pass_mcp_servers: true,
                        enabled: true,
                        model_config: AcpModelConfig::default(),
                    });
                }
            }
        }
    }
    let detail = if found.is_empty() {
        let binaries: Vec<_> = KNOWN_ACP_AGENTS.iter().map(|(_, bin, _)| *bin).collect();
        format!("工作节点未检测到已安装的已知 ACP 智能体（{}）", binaries.join(" / "))
    } else {
        let names: Vec<_> = found.iter().map(|a| a.name.as_str()).collect();
        format!("检测到 {} 个适配器：{}", found.len(), names.join("、"))
    };
    AcpDetectResponse {
        agents: found,
        detail,
    }
}

/// Executes an ACP probe action (detect or test) received over WorkspaceAction.
pub async fn handle_probe_action(payload_json: &str) -> Result<String, String> {
    let payload: AcpProbePayload =
        serde_json::from_str(payload_json).map_err(|e| format!("无效的 ACP 探测载荷：{e}"))?;
    match payload.op.as_str() {
        "detect" => {
            let res = detect_agents().await;
            serde_json::to_string(&res).map_err(|e| e.to_string())
        }
        "test" => {
            let cfg = payload
                .agent
                .ok_or_else(|| "test 操作缺少 agent 配置".to_string())?;
            let res = test_agent(&cfg).await;
            serde_json::to_string(&res).map_err(|e| e.to_string())
        }
        other => Err(format!("未知的 ACP 探测操作：{other}")),
    }
}

fn parse_acp_select_options(val: &Value) -> Vec<AcpOptionInfo> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let Some(arr) = val.as_array() else {
        return out;
    };
    let mut push_opt = |item: &Value| {
        let Some(id) = item["value"]
            .as_str()
            .or_else(|| item["id"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if seen.insert(id.to_string()) {
            let name = item["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            out.push(AcpOptionInfo {
                id: id.to_string(),
                name: name.to_string(),
            });
        }
    };
    for entry in arr {
        if let Some(group_opts) = entry["options"].as_array() {
            for sub in group_opts {
                push_opt(sub);
            }
        } else {
            push_opt(entry);
        }
    }
    out
}

fn extract_session_model_options(
    val: &Value,
    init: &Value,
) -> (Vec<AcpOptionInfo>, Vec<AcpOptionInfo>, String) {
    let mut available_models = Vec::new();
    let mut available_efforts = Vec::new();
    let mut default_model_id = String::new();

    if let Some(arr) = val["configOptions"].as_array() {
        for opt in arr {
            let id = opt["id"].as_str().unwrap_or("").trim().to_ascii_lowercase();
            let cat = opt["category"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if cat == "model" || id == "model" {
                let parsed = parse_acp_select_options(&opt["options"]);
                if !parsed.is_empty() {
                    available_models = parsed;
                }
                if default_model_id.is_empty() {
                    if let Some(cur) = opt["currentValue"].as_str().map(str::trim) {
                        if !cur.is_empty() {
                            default_model_id = cur.to_string();
                        }
                    }
                }
            } else if cat == "thought_level"
                || id == "thought_level"
                || id == "reasoning_effort"
                || id == "thinking_level"
            {
                let parsed = parse_acp_select_options(&opt["options"]);
                if !parsed.is_empty() {
                    available_efforts = parsed;
                }
            }
        }
    }

    // Grok Build advertises its catalog at initialize, even if session/new needs login.
    // Prefer session-specific options and never mix two different catalogs.
    for state in [
        &val["models"],
        &val["_meta"]["modelState"],
        &init["_meta"]["modelState"],
    ] {
        if default_model_id.is_empty() {
            default_model_id = state["currentModelId"]
                .as_str()
                .or_else(|| state["current_model_id"].as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
        }
        if !available_models.is_empty() {
            break;
        }
        if let Some(arr) = state["availableModels"]
            .as_array()
            .or_else(|| state["available_models"].as_array())
        {
            let mut seen = std::collections::HashSet::new();
            for item in arr {
                let Some(id) = item["modelId"]
                    .as_str()
                    .or_else(|| item["model_id"].as_str())
                    .or_else(|| item["id"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if seen.insert(id.to_string()) {
                    let name = item["name"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id);
                    available_models.push(AcpOptionInfo {
                        id: id.to_string(),
                        name: name.to_string(),
                    });
                }
            }
        }
        if !available_models.is_empty() {
            break;
        }
    }

    (available_models, available_efforts, default_model_id)
}

fn is_grok_build(init: &Value) -> bool {
    init["_meta"]["grokShell"].is_boolean()
        || init["agentCapabilities"]["_meta"]["x.ai/capabilities"].is_object()
        || init["authMethods"]
            .as_array()
            .is_some_and(|methods| methods.iter().any(|method| method["id"] == "grok.com"))
}

fn acp_auth_params(config: &AcpAgentConfig, init: &Value) -> Option<Value> {
    let configured = config.auth_method_id.trim();
    if !configured.is_empty() {
        return Some(json!({ "methodId": configured }));
    }
    // Only use a non-interactive method Grok explicitly advertises as the default.
    let id = init["_meta"]["defaultAuthMethodId"].as_str()?;
    if is_grok_build(init)
        && matches!(id, "cached_token" | "xai.api_key")
        && init["authMethods"]
            .as_array()?
            .iter()
            .any(|m| m["id"] == id)
    {
        return Some(json!({ "methodId": id, "_meta": { "headless": true } }));
    }
    None
}

fn session_probe_warning(init: &Value, error: &AcpError) -> String {
    if AcpClientRuntime::is_auth_error(error) {
        return if is_grok_build(init) {
            "Grok Build 需要认证。请在目标工作节点以运行 Worker 的账号执行 grok login，完成后刷新模型。".into()
        } else {
            "外部智能体需要认证。请在目标工作节点登录或检查认证方式 ID，然后刷新模型。".into()
        };
    }
    match error {
        AcpError::Timeout(_) => "ACP 会话探测超时，模型列表可能不完整。".into(),
        AcpError::Rpc { code, .. } => {
            format!("ACP 会话探测失败（错误码 {code}），模型列表可能不完整。")
        }
        _ => "ACP 会话探测失败，模型列表可能不完整。".into(),
    }
}

/// Launches the configured ACP agent, performs `initialize` and a probe `session/new`,
/// and reports capabilities plus advertised models / thinking levels.
pub async fn test_agent(config: &AcpAgentConfig) -> AcpTestResponse {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
    let conn = match AcpConnection::spawn(config, &cwd, None, None) {
        Ok(c) => c,
        Err(e) => {
            return AcpTestResponse {
                ok: false,
                message: e.to_string(),
                session_warning: String::new(),
                agent_info: String::new(),
                protocol_version: 0,
                supports_load_session: false,
                auth_methods: Vec::new(),
                available_models: Vec::new(),
                available_reasoning_efforts: Vec::new(),
                default_model_id: String::new(),
                stderr: String::new(),
            };
        }
    };
    let init = conn
        .request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": true, "writeTextFile": true },
                    "terminal": true
                },
                "clientInfo": {
                    "name": "HarnessGroup",
                    "title": "HarnessGroup",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
            Some(Duration::from_secs(30)),
        )
        .await;
    match init {
        Ok(r) => {
            let protocol_version = r["protocolVersion"].as_i64().unwrap_or(0);
            if protocol_version != 1 {
                let stderr = conn.stderr_text();
                conn.stop(Duration::from_secs(1));
                return AcpTestResponse {
                    ok: false,
                    session_warning: String::new(),
                    message: format!(
                        "ACP 协议错误：不支持的协议版本 {protocol_version}（HarnessGroup 支持 v1）"
                    ),
                    agent_info: String::new(),
                    protocol_version,
                    supports_load_session: false,
                    auth_methods: Vec::new(),
                    available_models: Vec::new(),
                    available_reasoning_efforts: Vec::new(),
                    default_model_id: String::new(),
                    stderr,
                };
            }
            let supports_load_session = r["agentCapabilities"]["loadSession"]
                .as_bool()
                .unwrap_or(false);
            let supports_close_session = !r["agentCapabilities"]["sessionCapabilities"]["close"]
                .is_null()
                || !r["agentCapabilities"]["session_capabilities"]["close"].is_null();
            let auth_methods: Vec<AcpAuthMethod> = r["authMethods"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| {
                            let id = m["id"].as_str()?.to_string();
                            let name = m["name"].as_str().unwrap_or(&id).to_string();
                            Some(AcpAuthMethod { id, name })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let agent_info = {
                let info = &r["agentInfo"];
                let title = info["title"]
                    .as_str()
                    .or_else(|| info["name"].as_str())
                    .unwrap_or("");
                let ver = info["version"].as_str().unwrap_or("");
                match (title.is_empty(), ver.is_empty()) {
                    (false, false) => format!("{title} {ver}"),
                    (false, true) => title.to_string(),
                    _ => String::new(),
                }
            };

            let session = async {
                if let Some(params) = acp_auth_params(config, &r) {
                    conn.request("authenticate", params, Some(Duration::from_secs(10)))
                        .await?;
                }
                conn.request(
                    "session/new",
                    json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] }),
                    Some(Duration::from_secs(15)),
                )
                .await
            }
            .await;
            let (session, session_warning) = match session {
                Ok(session) => (session, String::new()),
                Err(err) => (Value::Null, session_probe_warning(&r, &err)),
            };
            let (available_models, available_reasoning_efforts, default_model_id) =
                extract_session_model_options(&session, &r);
            if supports_close_session {
                if let Some(sid) = session["sessionId"].as_str().filter(|s| !s.is_empty()) {
                    let _ = conn
                        .request(
                            "session/close",
                            json!({ "sessionId": sid }),
                            Some(Duration::from_secs(3)),
                        )
                        .await;
                }
            }

            let stderr = conn.stderr_text();
            conn.stop(Duration::from_secs(1));

            let display_name = if agent_info.is_empty() {
                config.name.as_str()
            } else {
                agent_info.as_str()
            };
            let mut lines = vec![
                format!("{display_name} 已完成 ACP v{protocol_version} 握手"),
                format!(
                    "恢复会话（session/load）：{}",
                    if supports_load_session { "支持" } else { "不支持" }
                ),
            ];
            if !auth_methods.is_empty() {
                let list: Vec<_> = auth_methods
                    .iter()
                    .map(|m| format!("{}（{}）", m.name, m.id))
                    .collect();
                lines.push(format!("认证方式：{}", list.join("、")));
            }
            if !session_warning.is_empty() {
                lines.push(session_warning.clone());
            }
            if !available_models.is_empty() {
                lines.push(format!("读取到 {} 个模型选项", available_models.len()));
            }
            AcpTestResponse {
                ok: true,
                message: lines.join("\n"),
                session_warning,
                agent_info,
                protocol_version,
                supports_load_session,
                auth_methods,
                available_models,
                available_reasoning_efforts,
                default_model_id,
                stderr,
            }
        }
        Err(e) => {
            let stderr = conn.stderr_text();
            conn.stop(Duration::from_secs(1));
            let tail = stderr.trim();
            let msg = if tail.is_empty() {
                e.to_string()
            } else {
                let suffix: String = tail
                    .chars()
                    .rev()
                    .take(800)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                format!("{e}\nstderr：{suffix}")
            };
            AcpTestResponse {
                ok: false,
                message: msg,
                session_warning: String::new(),
                agent_info: String::new(),
                protocol_version: 0,
                supports_load_session: false,
                auth_methods: Vec::new(),
                available_models: Vec::new(),
                available_reasoning_efforts: Vec::new(),
                default_model_id: String::new(),
                stderr,
            }
        }
    }
}

// ============================================================================
// Bidirectional NDJSON JSON-RPC 2.0 Transport
// ============================================================================

type RequestHandler = Arc<
    dyn Fn(String, Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, AcpError>> + Send>>
        + Send
        + Sync,
>;
type NotificationHandler = Arc<dyn Fn(String, Value) + Send + Sync>;

struct PendingMap {
    next_id: u64,
    pending: HashMap<String, oneshot::Sender<Result<Value, AcpError>>>,
    running: bool,
}

fn id_key(v: &Value) -> Option<String> {
    if let Some(n) = v.as_i64() {
        return Some(format!("n:{n}"));
    }
    if let Some(u) = v.as_u64() {
        return Some(format!("n:{u}"));
    }
    if let Some(f) = v.as_f64() {
        if f.fract() == 0.0 {
            return Some(format!("n:{}", f as i64));
        }
        return Some(format!("n:{f}"));
    }
    if let Some(s) = v.as_str() {
        return Some(format!("s:{s}"));
    }
    None
}

pub struct AcpConnection {
    pid: Option<u32>,
    write_tx: mpsc::UnboundedSender<String>,
    state: Arc<Mutex<PendingMap>>,
    stderr: Arc<Mutex<String>>,
    cancel: CancellationToken,
}

impl AcpConnection {
    fn spawn(
        config: &AcpAgentConfig,
        cwd: &Path,
        on_request: Option<RequestHandler>,
        on_notification: Option<NotificationHandler>,
    ) -> Result<Self, AcpError> {
        let shell_cmd = build_shell_command(&config.command, &config.args);
        let shell = login_shell();
        let mut cmd = Command::new(shell);
        cmd.args(["-lc", &format!("exec {shell_cmd}")])
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in &config.env {
            if !k.starts_with("__HARNESS_ACP_") {
                cmd.env(k, v);
            }
        }
        for (k, v) in config.model_config.env_pairs() {
            if !config.env.contains_key(k) {
                cmd.env(k, v);
            }
        }
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd.spawn().map_err(|e| AcpError::Launch(e.to_string()))?;
        let pid = child.id();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AcpError::Launch("failed to open stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AcpError::Launch("failed to open stdout".into()))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| AcpError::Launch("failed to open stderr".into()))?;

        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();
        let state = Arc::new(Mutex::new(PendingMap {
            next_id: 1,
            pending: HashMap::new(),
            running: true,
        }));
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let cancel = CancellationToken::new();

        // Writer task
        let write_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut stdin = stdin;
            loop {
                tokio::select! {
                    _ = write_cancel.cancelled() => break,
                    maybe_line = write_rx.recv() => {
                        let Some(line) = maybe_line else { break };
                        if stdin.write_all(line.as_bytes()).await.is_err() {
                            break;
                        }
                        if stdin.flush().await.is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = stdin.shutdown().await;
        });

        // Stderr reader task
        let stderr_clone = Arc::clone(&stderr_buf);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr_pipe);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let mut guard = stderr_clone.lock().unwrap_or_else(|e| e.into_inner());
                        guard.push_str(&line);
                        if guard.len() > 8000 {
                            let mut cut = guard.len() - 6000;
                            while cut < guard.len() && !guard.is_char_boundary(cut) {
                                cut += 1;
                            }
                            guard.drain(..cut);
                        }
                    }
                }
            }
        });

        // Stdout reader + process exit monitor
        let state_read = Arc::clone(&state);
        let stderr_read = Arc::clone(&stderr_buf);
        let write_tx_read = write_tx.clone();
        let read_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                            continue;
                        };
                        if let Some(method) = msg.get("method").and_then(|v| v.as_str()) {
                            let params = msg.get("params").cloned().unwrap_or(Value::Null);
                            if let Some(id) = msg.get("id").filter(|v| id_key(v).is_some()) {
                                let id = id.clone();
                                let method = method.to_string();
                                let handler = on_request.clone();
                                let tx = write_tx_read.clone();
                                tokio::spawn(async move {
                                    let reply = match handler {
                                        Some(h) => match h(method, params).await {
                                            Ok(res) => json!({
                                                "jsonrpc": "2.0",
                                                "id": id,
                                                "result": res,
                                            }),
                                            Err(AcpError::Rpc { code, message }) => json!({
                                                "jsonrpc": "2.0",
                                                "id": id,
                                                "error": { "code": code, "message": message },
                                            }),
                                            Err(err) => json!({
                                                "jsonrpc": "2.0",
                                                "id": id,
                                                "error": { "code": -32603, "message": err.to_string() },
                                            }),
                                        },
                                        None => json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "error": { "code": -32601, "message": format!("Method not found: {method}") },
                                        }),
                                    };
                                    let _ = tx.send(format!("{reply}\n"));
                                });
                            } else if let Some(ref notify_fn) = on_notification {
                                notify_fn(method.to_string(), params);
                            }
                            continue;
                        }
                        if let Some(key) = msg.get("id").and_then(id_key) {
                            let sender = state_read
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .pending
                                .remove(&key);
                            if let Some(tx) = sender {
                                if let Some(err) = msg.get("error").filter(|v| !v.is_null()) {
                                    let code = err["code"].as_i64().unwrap_or(-32603);
                                    let message =
                                        err["message"].as_str().unwrap_or("error").to_string();
                                    let _ = tx.send(Err(AcpError::Rpc { code, message }));
                                } else {
                                    let res = msg.get("result").cloned().unwrap_or(Value::Null);
                                    let _ = tx.send(Ok(res));
                                }
                            }
                        }
                    }
                }
            }
            let status_code = match child.wait().await {
                Ok(s) => s.code().unwrap_or(-1),
                Err(_) => -1,
            };
            let tail = stderr_read
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .trim()
                .to_string();
            let detail = if tail.is_empty() {
                format!("退出码 {status_code}")
            } else {
                let suffix: String = tail
                    .chars()
                    .rev()
                    .take(600)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                format!("退出码 {status_code}；stderr：{suffix}")
            };
            let failing: Vec<_> = {
                let mut guard = state_read.lock().unwrap_or_else(|e| e.into_inner());
                guard.running = false;
                guard.pending.drain().collect()
            };
            for (_, tx) in failing {
                let _ = tx.send(Err(AcpError::Exited(detail.clone())));
            }
            read_cancel.cancel();
        });

        Ok(Self {
            pid,
            write_tx,
            state,
            stderr: stderr_buf,
            cancel,
        })
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).running
    }

    pub fn stderr_text(&self) -> String {
        self.stderr
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn notify(&self, method: &str, params: Value) {
        if !self.is_running() {
            return;
        }
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let _ = self.write_tx.send(format!("{msg}\n"));
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, AcpError> {
        let (tx, rx) = oneshot::channel();
        let (id, key) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.running {
                return Err(AcpError::NotRunning);
            }
            let id = guard.next_id;
            guard.next_id += 1;
            let key = format!("n:{id}");
            guard.pending.insert(key.clone(), tx);
            (id, key)
        };
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if self.write_tx.send(format!("{msg}\n")).is_err() {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending
                .remove(&key);
            return Err(AcpError::NotRunning);
        }
        if let Some(dur) = timeout {
            match tokio::time::timeout(dur, rx).await {
                Ok(Ok(res)) => res,
                Ok(Err(_)) => Err(AcpError::Exited(String::new())),
                Err(_) => {
                    self.state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending
                        .remove(&key);
                    Err(AcpError::Timeout(method.to_string()))
                }
            }
        } else {
            match rx.await {
                Ok(res) => res,
                Err(_) => Err(AcpError::Exited(String::new())),
            }
        }
    }

    pub fn stop(&self, grace: Duration) {
        self.cancel.cancel();
        #[cfg(unix)]
        if let Some(pid) = self.pid {
            let pgid = -(pid as i32);
            unsafe {
                libc_kill(pgid, 15); // SIGTERM
                libc_kill(pid as i32, 15);
            }
            let state = Arc::clone(&self.state);
            tokio::spawn(async move {
                tokio::time::sleep(grace).await;
                let still_running = state.lock().unwrap_or_else(|e| e.into_inner()).running;
                if still_running {
                    unsafe {
                        libc_kill(pgid, 9); // SIGKILL
                        libc_kill(pid as i32, 9);
                    }
                }
            });
        }
    }
}

impl Drop for AcpConnection {
    fn drop(&mut self) {
        self.cancel.cancel();
        #[cfg(unix)]
        if let Some(pid) = self.pid {
            if self.is_running() {
                unsafe {
                    libc_kill(-(pid as i32), 9);
                    libc_kill(pid as i32, 9);
                }
            }
        }
    }
}

#[cfg(unix)]
unsafe fn libc_kill(pid: i32, sig: i32) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let _ = kill(pid, sig);
}

// ============================================================================
// Per-session & per-terminal runtime state
// ============================================================================

struct AcpTerminalState {
    output_byte_limit: usize,
    cancel: CancellationToken,
    result_rx: Option<oneshot::Receiver<TerminalExecResult>>,
    result: Option<TerminalExecResult>,
}

#[derive(Debug, Clone)]
struct TerminalExecResult {
    output: String,
    exit_code: Option<i32>,
    timed_out: bool,
}

impl AcpTerminalState {
    fn formatted_output(&self) -> (String, bool) {
        let text = self
            .result
            .as_ref()
            .map(|r| r.output.as_str())
            .unwrap_or("");
        let bytes = text.as_bytes();
        if self.output_byte_limit == 0 || bytes.len() <= self.output_byte_limit {
            return (text.to_string(), false);
        }
        let mut start = bytes.len() - self.output_byte_limit;
        while start < bytes.len() && !text.is_char_boundary(start) {
            start += 1;
        }
        (text[start..].to_string(), true)
    }
}

#[derive(Debug, Clone)]
struct AcpSessionConfigOption {
    id: String,
    category: String,
    current_value: String,
}

fn parse_session_config_options(resp: &Value) -> Vec<AcpSessionConfigOption> {
    let Some(arr) = resp["configOptions"].as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item["id"].as_str()?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            let category = item["category"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let current_value = item["currentValue"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            Some(AcpSessionConfigOption {
                id,
                category,
                current_value,
            })
        })
        .collect()
}

fn parse_session_current_model(resp: &Value, config_options: &[AcpSessionConfigOption]) -> Option<String> {
    if let Some(m) = resp["models"]["currentModelId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(m.to_string());
    }
    config_options
        .iter()
        .find(|o| o.category == "model" || o.id.eq_ignore_ascii_case("model"))
        .map(|o| o.current_value.clone())
        .filter(|s| !s.is_empty())
}

struct AcpTurnState {
    session_id: String,
    cwd: PathBuf,
    cancelled: bool,
    prompting: bool,
    text: String,
    thoughts: String,
    tool_calls: HashMap<String, String>,
    tool_call_count: usize,
    files_changed: Vec<String>,
    current_mode: Option<String>,
    current_model: Option<String>,
    config_options: Vec<AcpSessionConfigOption>,
    task: BackgroundTask,
    file_changes: Vec<FileChangeDiff>,
    checkpoints: CheckpointTracker,
    policy: ExecutionPolicy,
    sandbox_policy: SandboxPolicy,
    allowed_localhost_ports: Vec<u16>,
    turn_cancel: CancellationToken,
    round: i32,
    max_rounds: i32,
    isolated: bool,
    emit_workspace_events: bool,
}

impl AcpTurnState {
    #[allow(clippy::too_many_arguments)]
    fn reset_turn(
        &mut self,
        task: BackgroundTask,
        cwd: PathBuf,
        checkpoints: CheckpointTracker,
        policy: ExecutionPolicy,
        sandbox_policy: SandboxPolicy,
        allowed_localhost_ports: Vec<u16>,
        turn_cancel: CancellationToken,
        round: i32,
        max_rounds: i32,
        isolated: bool,
        emit_workspace_events: bool,
    ) {
        self.cancelled = false;
        self.text.clear();
        self.thoughts.clear();
        self.tool_call_count = 0;
        self.files_changed.clear();
        self.file_changes.clear();
        self.task = task;
        self.cwd = cwd;
        self.checkpoints = checkpoints;
        self.policy = policy;
        self.sandbox_policy = sandbox_policy;
        self.allowed_localhost_ports = allowed_localhost_ports;
        self.turn_cancel = turn_cancel;
        self.round = round;
        self.max_rounds = max_rounds;
        self.isolated = isolated;
        self.emit_workspace_events = emit_workspace_events;
    }
}

struct AcpGrantState {
    session_id: String,
    run_approved_tools: HashSet<String>,
    session_approved_tools: HashSet<(String, String)>,
    run_prefixes: Vec<String>,
    session_prefixes: Vec<String>,
    revoke_rx: mpsc::UnboundedReceiver<RevokeSessionGrantCommand>,
}

impl AcpGrantState {
    fn new(
        session_id: String,
        grants: &[SessionGrant],
        revoke_rx: mpsc::UnboundedReceiver<RevokeSessionGrantCommand>,
    ) -> Self {
        let mut st = Self {
            session_id,
            run_approved_tools: HashSet::new(),
            session_approved_tools: HashSet::new(),
            run_prefixes: Vec::new(),
            session_prefixes: Vec::new(),
            revoke_rx,
        };
        for g in grants {
            let val = g.value.trim();
            if val.is_empty() {
                continue;
            }
            match GrantKind::try_from(g.kind) {
                Ok(GrantKind::Tool) => {
                    st.session_approved_tools
                        .insert((g.agent_scope.clone(), val.to_string()));
                }
                Ok(GrantKind::CommandPrefix) => {
                    if !st.session_prefixes.iter().any(|p| p == val) {
                        st.session_prefixes.push(val.to_string());
                    }
                }
                _ => {}
            }
        }
        st
    }

    fn drain_revocations(&mut self) {
        while let Ok(cmd) = self.revoke_rx.try_recv() {
            if !cmd.session_id.is_empty()
                && !self.session_id.is_empty()
                && cmd.session_id != self.session_id
            {
                continue;
            }
            if cmd.revoke_all {
                self.session_approved_tools.clear();
                self.session_prefixes.clear();
                continue;
            }
            match GrantKind::try_from(cmd.kind) {
                Ok(GrantKind::Tool) => {
                    self.session_approved_tools
                        .retain(|(_, tool)| tool != &cmd.value);
                }
                Ok(GrantKind::CommandPrefix) => {
                    self.session_prefixes.retain(|p| p != &cmd.value);
                }
                _ => {}
            }
        }
    }

    fn is_tool_approved(&mut self, agent_label: &str, grant_key: &str) -> bool {
        self.drain_revocations();
        self.run_approved_tools.contains(grant_key)
            || self
                .session_approved_tools
                .contains(&(String::new(), grant_key.to_string()))
            || self
                .session_approved_tools
                .contains(&(agent_label.to_string(), grant_key.to_string()))
    }

    fn effective_prefixes(&mut self) -> Vec<String> {
        self.drain_revocations();
        let mut out = self.run_prefixes.clone();
        for p in &self.session_prefixes {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
        out
    }
}

struct AcpApprovalCtx<S: Fn(RunEvent) + Send + Sync + 'static> {
    seq: Arc<EventSequencer<S>>,
    interrupts: Arc<InterruptBridge>,
    worker_id: String,
    grants: Arc<Mutex<AcpGrantState>>,
}

#[derive(Clone)]
struct AcpTurnApprovalMeta {
    policy: ExecutionPolicy,
    turn_cancel: CancellationToken,
    round: i32,
    max_rounds: i32,
    isolated: bool,
}

impl<S: Fn(RunEvent) + Send + Sync + 'static> AcpApprovalCtx<S> {
    async fn ask_user(
        &self,
        meta: &AcpTurnApprovalMeta,
        agent_label: &str,
        grant_key: &str,
        input: &Value,
        reason: &str,
        suggested_prefix: Option<String>,
        run_cancel: &CancellationToken,
    ) -> InterruptDecision {
        if self
            .grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_tool_approved(agent_label, grant_key)
        {
            return InterruptDecision::AllowOnce;
        }
        if meta.isolated || meta.policy.headless_background {
            return InterruptDecision::Deny;
        }
        let id = Uuid::new_v4().to_string();
        let rx = self.interrupts.register(id.clone());
        self.seq
            .emit(run_event::Payload::StatusChanged(RunStatusChanged {
                status: RunStatus::WaitingApproval as i32,
                detail: format!("等待人工审批外部智能体操作: {grant_key}"),
                worker_id: self.worker_id.clone(),
                round: meta.round,
                max_rounds: meta.max_rounds,
            }));
        self.seq
            .emit(run_event::Payload::InterruptRaised(InterruptRequest {
                interrupt_id: id.clone(),
                run_id: self.seq.run_id.clone(),
                session_id: self.seq.session_id.clone(),
                kind: InterruptKind::ToolApproval as i32,
                agent_name: agent_label.to_string(),
                tool_name: grant_key.to_string(),
                input_json: input.to_string(),
                reason: reason.to_string(),
                suggested_prefix: suggested_prefix.clone().unwrap_or_default(),
                created_at_unix_ms: now_ms(),
            }));
        let timeout = Duration::from_secs(meta.policy.interrupt_timeout_sec.max(30) as u64);
        let outcome = tokio::select! {
            _ = run_cancel.cancelled() => Err("任务已取消"),
            _ = meta.turn_cancel.cancelled() => Err("外部智能体任务已取消"),
            res = tokio::time::timeout(timeout, rx) => match res {
                Ok(Ok(resolution)) => Ok(resolution),
                Ok(Err(_)) => Err("审批通道关闭"),
                Err(_) => Err("人工审批超时，已自动拒绝执行"),
            }
        };
        let resolution = outcome.unwrap_or_else(|feedback| {
            self.interrupts.waiters.remove(&id);
            InterruptResolution {
                interrupt_id: id,
                run_id: self.seq.run_id.clone(),
                decision: InterruptDecision::Deny as i32,
                feedback: feedback.to_string(),
                ..Default::default()
            }
        });
        self.seq
            .emit(run_event::Payload::InterruptResolved(resolution.clone()));
        let decision =
            InterruptDecision::try_from(resolution.decision).unwrap_or(InterruptDecision::Deny);
        {
            let mut grants = self.grants.lock().unwrap_or_else(|e| e.into_inner());
            match decision {
                InterruptDecision::AllowAlways | InterruptDecision::AllowForRun => {
                    if grant_key != "bash" {
                        grants.run_approved_tools.insert(grant_key.to_string());
                    }
                }
                InterruptDecision::AllowForSession => {
                    if grant_key != "bash" {
                        grants
                            .session_approved_tools
                            .insert((String::new(), grant_key.to_string()));
                    }
                }
                InterruptDecision::AllowPrefix
                | InterruptDecision::AllowPrefixSession
                | InterruptDecision::AllowPrefixRule => {
                    let pfx = if !resolution.allowed_prefix.trim().is_empty() {
                        resolution.allowed_prefix.trim().to_string()
                    } else {
                        suggested_prefix.unwrap_or_default()
                    };
                    if !pfx.is_empty() {
                        if decision == InterruptDecision::AllowPrefix {
                            if !grants.run_prefixes.contains(&pfx) {
                                grants.run_prefixes.push(pfx);
                            }
                        } else if !grants.session_prefixes.contains(&pfx) {
                            grants.session_prefixes.push(pfx);
                        }
                    }
                }
                _ => {}
            }
        }
        self.seq
            .emit(run_event::Payload::StatusChanged(RunStatusChanged {
                status: RunStatus::Running as i32,
                detail: "审批已结束".to_string(),
                worker_id: self.worker_id.clone(),
                round: meta.round,
                max_rounds: meta.max_rounds,
            }));
        decision
    }

    async fn check_tool_permission(
        &self,
        meta: &AcpTurnApprovalMeta,
        agent_label: &str,
        tool: &str,
        input: &Value,
        cwd: &Path,
        run_cancel: &CancellationToken,
    ) -> Result<(), AcpError> {
        let (prefixes, approved) = {
            let mut grants = self.grants.lock().unwrap_or_else(|e| e.into_inner());
            let prefixes = grants.effective_prefixes();
            let approved = grants.is_tool_approved(agent_label, tool);
            (prefixes, approved)
        };
        match evaluate_permission(tool, input, cwd, &meta.policy, &prefixes, approved) {
            PermissionOutcome::Allow => Ok(()),
            PermissionOutcome::Deny(reason) => Err(AcpError::Rpc {
                code: -32000,
                message: format!("Permission denied: {reason}"),
            }),
            PermissionOutcome::Ask {
                reason,
                suggested_prefix,
            } => {
                let d = self
                    .ask_user(
                        meta,
                        agent_label,
                        tool,
                        input,
                        &format!("外部智能体 {agent_label}：{reason}"),
                        if suggested_prefix.is_empty() {
                            None
                        } else {
                            Some(suggested_prefix)
                        },
                        run_cancel,
                    )
                    .await;
                if d == InterruptDecision::Deny {
                    return Err(AcpError::Rpc {
                        code: -32000,
                        message: "Permission denied by user".to_string(),
                    });
                }
                Ok(())
            }
        }
    }
}

struct AcpClientRuntime {
    auth_params: Option<Value>,
    conn: AcpConnection,
    supports_load_session: bool,
    auth_methods: Vec<AcpAuthMethod>,
    sessions: Arc<Mutex<HashMap<String, Arc<Mutex<AcpTurnState>>>>>,
    terminals: Arc<AsyncMutex<HashMap<String, AcpTerminalState>>>,
}

impl AcpClientRuntime {
    #[allow(clippy::too_many_arguments)]
    async fn start<S: Fn(RunEvent) + Send + Sync + 'static>(
        config: AcpAgentConfig,
        cwd: &Path,
        tasks: Arc<Tasks>,
        sandbox_policy: SandboxPolicy,
        proc_registry: Arc<ProcessRegistry>,
        checkpoints: CheckpointTracker,
        approvals: Arc<AcpApprovalCtx<S>>,
        cancel: CancellationToken,
    ) -> Result<Arc<Self>, AcpError> {
        let sessions: Arc<Mutex<HashMap<String, Arc<Mutex<AcpTurnState>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let terminals: Arc<AsyncMutex<HashMap<String, AcpTerminalState>>> =
            Arc::new(AsyncMutex::new(HashMap::new()));

        let notify_sessions = Arc::clone(&sessions);
        let notify_tasks = Arc::clone(&tasks);
        let on_notification: NotificationHandler = Arc::new(move |method, params| {
            if method != "session/update" {
                return;
            }
            let Some(sid) = params["sessionId"].as_str() else {
                return;
            };
            let sess_arc = notify_sessions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(sid)
                .cloned();
            let Some(sess_arc) = sess_arc else {
                return;
            };
            let u = &params["update"];
            let kind = u["sessionUpdate"].as_str().unwrap_or("");
            let mut s = sess_arc.lock().unwrap_or_else(|e| e.into_inner());
            let mut publish = false;
            match kind {
                "agent_message_chunk" => {
                    if let Some(t) = u["content"]["text"].as_str() {
                        s.text.push_str(t);
                    }
                }
                "agent_thought_chunk" => {
                    if let Some(t) = u["content"]["text"].as_str() {
                        if s.thoughts.len() < 40_000 {
                            s.thoughts.push_str(t);
                        }
                    }
                }
                "tool_call" => {
                    let id = u["toolCallId"]
                        .as_str()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| Uuid::new_v4().to_string());
                    let title = u["title"].as_str().unwrap_or("工具调用").to_string();
                    s.tool_calls.insert(id, title.clone());
                    s.tool_call_count += 1;
                    s.task.steps.push(format!("🔧 {title}"));
                    if s.task.steps.len() > 20 {
                        let extra = s.task.steps.len() - 20;
                        s.task.steps.drain(..extra);
                    }
                    publish = true;
                }
                "tool_call_update" => {
                    if let Some(id) = u["toolCallId"].as_str() {
                        if let Some(title) = u["title"].as_str() {
                            s.tool_calls.insert(id.to_string(), title.to_string());
                        }
                        let status = u["status"].as_str().unwrap_or("");
                        if matches!(status, "completed" | "failed") {
                            let label = s
                                .tool_calls
                                .get(id)
                                .cloned()
                                .unwrap_or_else(|| id.to_string());
                            let mark = if status == "completed" { "✓" } else { "✗" };
                            s.task.steps.push(format!("{mark} {label}"));
                            if s.task.steps.len() > 20 {
                                let extra = s.task.steps.len() - 20;
                                s.task.steps.drain(..extra);
                            }
                            publish = true;
                        }
                    }
                }
                "plan" => {
                    if let Some(entries) = u["entries"].as_array() {
                        if !entries.is_empty() {
                            let summary: Vec<_> = entries
                                .iter()
                                .take(5)
                                .map(|e| {
                                    format!(
                                        "[{}] {}",
                                        e["status"].as_str().unwrap_or("pending"),
                                        e["content"].as_str().unwrap_or("")
                                    )
                                })
                                .collect();
                            s.task.steps.push(format!("📋 {}", summary.join(" · ")));
                            publish = true;
                        }
                    }
                }
                "current_mode_update" => {
                    if let Some(m) = u["currentModeId"].as_str() {
                        s.current_mode = Some(m.to_string());
                    }
                }
                _ => {}
            }
            if publish {
                let snapshot = s.task.clone();
                drop(s);
                notify_tasks.publish(&snapshot);
            }
        });

        let req_sessions = Arc::clone(&sessions);
        let req_terminals = Arc::clone(&terminals);
        let req_sandbox = sandbox_policy.clone();
        let req_proc_reg = Arc::clone(&proc_registry);
        let req_checkpoints = checkpoints.clone();
        let req_approvals = Arc::clone(&approvals);
        let req_cancel = cancel.clone();
        let agent_name = config.name.clone();
        let on_request: RequestHandler = Arc::new(move |method, params| {
            let sessions = Arc::clone(&req_sessions);
            let terminals = Arc::clone(&req_terminals);
            let sandbox_policy = req_sandbox.clone();
            let proc_registry = Arc::clone(&req_proc_reg);
            let checkpoints = req_checkpoints.clone();
            let approvals = Arc::clone(&req_approvals);
            let cancel = req_cancel.clone();
            let agent_name = agent_name.clone();
            Box::pin(async move {
                handle_agent_request(
                    &agent_name,
                    &method,
                    &params,
                    &sessions,
                    &terminals,
                    &sandbox_policy,
                    &proc_registry,
                    &checkpoints,
                    &approvals,
                    &cancel,
                )
                .await
            })
        });

        let conn = AcpConnection::spawn(&config, cwd, Some(on_request), Some(on_notification))?;
        let r = conn
            .request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {
                        "fs": { "readTextFile": true, "writeTextFile": true },
                        "terminal": true
                    },
                    "clientInfo": {
                        "name": "HarnessGroup",
                        "title": "HarnessGroup",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
                Some(Duration::from_secs(45)),
            )
            .await?;
        let proto_ver = r["protocolVersion"].as_i64().unwrap_or(0);
        if proto_ver != 1 {
            conn.stop(Duration::from_secs(1));
            return Err(AcpError::Protocol(format!(
                "不支持的协议版本 {proto_ver}（HarnessGroup 支持 v1）"
            )));
        }
        let supports_load_session = r["agentCapabilities"]["loadSession"]
            .as_bool()
            .unwrap_or(false);
        let auth_methods = r["authMethods"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let id = m["id"].as_str()?.to_string();
                        let name = m["name"].as_str().unwrap_or(&id).to_string();
                        Some(AcpAuthMethod { id, name })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Arc::new(Self {
            auth_params: acp_auth_params(&config, &r),
            conn,
            supports_load_session,
            auth_methods,
            sessions,
            terminals,
        }))
    }

    fn is_auth_error(err: &AcpError) -> bool {
        match err {
            AcpError::Rpc { code, message } => {
                *code == -32000 || message.to_lowercase().contains("auth")
            }
            _ => false,
        }
    }

    async fn request_with_auth(
        &self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, AcpError> {
        match self.conn.request(method, params.clone(), timeout).await {
            Ok(v) => Ok(v),
            Err(err) if Self::is_auth_error(&err) => {
                let Some(auth_params) = &self.auth_params else {
                    let list: Vec<_> = self
                        .auth_methods
                        .iter()
                        .map(|m| format!("{}（{}）", m.name, m.id))
                        .collect();
                    let hint = if list.is_empty() {
                        String::new()
                    } else {
                        format!("可用认证方式：{}。", list.join("、"))
                    };
                    return Err(AcpError::Protocol(format!(
                        "外部智能体需要登录。{hint}请先在目标工作节点完成登录，或在设置中填写认证方式 ID 后重试。"
                    )));
                };
                self.conn
                    .request(
                        "authenticate",
                        auth_params.clone(),
                        Some(Duration::from_secs(300)),
                    )
                    .await?;
                self.conn.request(method, params, timeout).await
            }
            Err(err) => Err(err),
        }
    }

    async fn shutdown(&self) {
        let mut terms = self.terminals.lock().await;
        for (_, t) in terms.drain() {
            t.cancel.cancel();
        }
        drop(terms);
        self.conn.stop(Duration::from_secs(2));
    }
}

fn resolve_acp_path(raw: &str, cwd: &Path) -> Result<PathBuf, AcpError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AcpError::Rpc {
            code: -32602,
            message: "path is required".to_string(),
        });
    }
    let p = Path::new(trimmed);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

#[allow(clippy::too_many_arguments)]
async fn handle_agent_request<S: Fn(RunEvent) + Send + Sync + 'static>(
    agent_name: &str,
    method: &str,
    params: &Value,
    sessions: &Arc<Mutex<HashMap<String, Arc<Mutex<AcpTurnState>>>>>,
    terminals: &Arc<AsyncMutex<HashMap<String, AcpTerminalState>>>,
    _sandbox_policy: &SandboxPolicy,
    proc_registry: &Arc<ProcessRegistry>,
    _checkpoints: &CheckpointTracker,
    approvals: &Arc<AcpApprovalCtx<S>>,
    cancel: &CancellationToken,
) -> Result<Value, AcpError> {
    let agent_label = format!("acp:{agent_name}");
    let get_session = || -> Result<Arc<Mutex<AcpTurnState>>, AcpError> {
        let sid = params["sessionId"].as_str().unwrap_or("");
        sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(sid)
            .cloned()
            .ok_or_else(|| AcpError::Rpc {
                code: -32602,
                message: "unknown sessionId".to_string(),
            })
    };

    match method {
        "session/request_permission" => {
            let sess = get_session()?;
            let options: Vec<(String, String)> = params["options"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|o| {
                            let id = o["optionId"].as_str()?.to_string();
                            let kind = o["kind"].as_str().unwrap_or("").to_string();
                            Some((id, kind))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let pick = |kinds: &[&str]| -> Option<String> {
                for k in kinds {
                    if let Some((id, _)) = options.iter().find(|(_, kind)| kind == k) {
                        return Some(id.clone());
                    }
                }
                None
            };
            let cancelled_resp = json!({ "outcome": { "outcome": "cancelled" } });
            let selected = |id: Option<String>| -> Value {
                match id {
                    Some(opt) => json!({ "outcome": { "outcome": "selected", "optionId": opt } }),
                    None => json!({ "outcome": { "outcome": "cancelled" } }),
                }
            };
            let allow = pick(&["allow_once", "allow_always"]);
            let allow_always = pick(&["allow_always", "allow_once"]);
            let reject = pick(&["reject_once", "reject_always"]);

            let (meta, is_cancelled) = {
                let s = sess.lock().unwrap_or_else(|e| e.into_inner());
                (
                    AcpTurnApprovalMeta {
                        policy: s.policy.clone(),
                        turn_cancel: s.turn_cancel.clone(),
                        round: s.round,
                        max_rounds: s.max_rounds,
                        isolated: s.isolated,
                    },
                    s.cancelled,
                )
            };
            if cancel.is_cancelled() || meta.turn_cancel.is_cancelled() || is_cancelled {
                return Ok(cancelled_resp);
            }

            let call = &params["toolCall"];
            let title = call["title"].as_str().unwrap_or("操作");
            let kind = call["kind"].as_str().unwrap_or("other");
            let is_read_kind = matches!(kind, "read" | "search" | "fetch" | "think");
            let perm_mode = PermissionMode::try_from(meta.policy.permission_mode)
                .unwrap_or(PermissionMode::Ask);
            if meta.policy.plan_mode || perm_mode == PermissionMode::ReadOnly {
                return Ok(selected(if is_read_kind { allow } else { reject }));
            }
            if perm_mode == PermissionMode::AutoApprove {
                return Ok(selected(allow));
            }
            let mut input_obj = serde_json::Map::new();
            input_obj.insert("command".to_string(), Value::String(title.to_string()));
            if let Some(raw) = call.get("rawInput").filter(|v| !v.is_null()) {
                input_obj.insert("input".to_string(), raw.clone());
            }
            let grant_key = format!("acp:{agent_name}:{kind}");
            let decision = approvals
                .ask_user(
                    &meta,
                    &agent_label,
                    &grant_key,
                    &Value::Object(input_obj),
                    &format!("外部智能体 {agent_name} 请求执行：{title}"),
                    None,
                    cancel,
                )
                .await;
            if cancel.is_cancelled()
                || meta.turn_cancel.is_cancelled()
                || sess.lock().unwrap_or_else(|e| e.into_inner()).cancelled
            {
                return Ok(cancelled_resp);
            }
            match decision {
                InterruptDecision::AllowOnce => Ok(selected(allow)),
                InterruptDecision::AllowAlways
                | InterruptDecision::AllowForRun
                | InterruptDecision::AllowForSession
                | InterruptDecision::AllowPrefix
                | InterruptDecision::AllowPrefixSession
                | InterruptDecision::AllowPrefixRule => Ok(selected(allow_always)),
                _ => Ok(selected(reject)),
            }
        }

        "fs/read_text_file" => {
            let sess = get_session()?;
            let (cwd, meta) = {
                let s = sess.lock().unwrap_or_else(|e| e.into_inner());
                (
                    s.cwd.clone(),
                    AcpTurnApprovalMeta {
                        policy: s.policy.clone(),
                        turn_cancel: s.turn_cancel.clone(),
                        round: s.round,
                        max_rounds: s.max_rounds,
                        isolated: s.isolated,
                    },
                )
            };
            let path = resolve_acp_path(params["path"].as_str().unwrap_or(""), &cwd)?;
            let path_str = path.to_string_lossy().to_string();
            approvals
                .check_tool_permission(
                    &meta,
                    &agent_label,
                    "read_file",
                    &json!({ "path": path_str }),
                    &cwd,
                    cancel,
                )
                .await?;
            let text = std::fs::read_to_string(&path).map_err(|_| AcpError::Rpc {
                code: -32002,
                message: format!("Resource not found or not UTF-8: {}", path.display()),
            })?;
            let line = params["line"].as_u64().map(|n| n as usize);
            let limit = params["limit"].as_u64().map(|n| n as usize);
            let content = if line.is_some() || limit.is_some() {
                let lines: Vec<&str> = text.split('\n').collect();
                let start = line.unwrap_or(1).saturating_sub(1).min(lines.len());
                let end = limit
                    .map(|l| (start + l).min(lines.len()))
                    .unwrap_or(lines.len());
                lines[start..end].join("\n")
            } else {
                text
            };
            Ok(json!({ "content": content }))
        }

        "fs/write_text_file" => {
            let sess = get_session()?;
            let (cwd, meta, sess_cp, emit_events) = {
                let s = sess.lock().unwrap_or_else(|e| e.into_inner());
                (
                    s.cwd.clone(),
                    AcpTurnApprovalMeta {
                        policy: s.policy.clone(),
                        turn_cancel: s.turn_cancel.clone(),
                        round: s.round,
                        max_rounds: s.max_rounds,
                        isolated: s.isolated,
                    },
                    s.checkpoints.clone(),
                    s.emit_workspace_events,
                )
            };
            let path = resolve_acp_path(params["path"].as_str().unwrap_or(""), &cwd)?;
            let content = params["content"].as_str().ok_or_else(|| AcpError::Rpc {
                code: -32602,
                message: "content is required".to_string(),
            })?;
            let path_str = path.to_string_lossy().to_string();
            approvals
                .check_tool_permission(
                    &meta,
                    &agent_label,
                    "write_file",
                    &json!({ "path": path_str }),
                    &cwd,
                    cancel,
                )
                .await?;
            let before = if sess_cp.is_enabled() {
                sess_cp.capture_file(&path)
            } else {
                None
            };
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| AcpError::Rpc {
                    code: -32603,
                    message: e.to_string(),
                })?;
            }
            std::fs::write(&path, content).map_err(|e| AcpError::Rpc {
                code: -32603,
                message: e.to_string(),
            })?;
            let (diff, cp) = if sess_cp.is_enabled() {
                sess_cp.record_single_file_mutation(&path, before, "fs/write_text_file")
            } else {
                (None, None)
            };
            if emit_events {
                if let Some(ref d) = diff {
                    approvals
                        .seq
                        .emit(run_event::Payload::FileChanged(d.clone()));
                }
                if let Some(cp) = cp {
                    approvals
                        .seq
                        .emit(run_event::Payload::CheckpointCreated(cp));
                }
            }
            let mut s = sess.lock().unwrap_or_else(|e| e.into_inner());
            if !s.files_changed.contains(&path_str) {
                s.files_changed.push(path_str);
            }
            if let Some(d) = diff {
                s.file_changes.push(d);
            }
            Ok(json!({}))
        }

        "terminal/create" => {
            let sess = get_session()?;
            let (session_cwd, meta, sess_cp, sess_sandbox, sess_allowed_ports, emit_events) = {
                let s = sess.lock().unwrap_or_else(|e| e.into_inner());
                (
                    s.cwd.clone(),
                    AcpTurnApprovalMeta {
                        policy: s.policy.clone(),
                        turn_cancel: s.turn_cancel.clone(),
                        round: s.round,
                        max_rounds: s.max_rounds,
                        isolated: s.isolated,
                    },
                    s.checkpoints.clone(),
                    s.sandbox_policy.clone(),
                    s.allowed_localhost_ports.clone(),
                    s.emit_workspace_events,
                )
            };
            let command = params["command"].as_str().unwrap_or("").trim();
            if command.is_empty() {
                return Err(AcpError::Rpc {
                    code: -32602,
                    message: "command is required".to_string(),
                });
            }
            let args: Vec<String> = params["args"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let mut env_prefix = Vec::new();
            if let Some(envs) = params["env"].as_array() {
                for e in envs {
                    if let Some(n) = e["name"].as_str() {
                        let valid_env = !n.is_empty()
                            && (n.as_bytes()[0].is_ascii_alphabetic() || n.as_bytes()[0] == b'_')
                            && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                        if valid_env {
                            let val = e["value"].as_str().unwrap_or("");
                            env_prefix.push(format!("{n}={}", shell_quote(val)));
                        }
                    }
                }
            }
            let base = build_shell_command(command, &args);
            let full = if env_prefix.is_empty() {
                base.clone()
            } else {
                format!("{} {base}", env_prefix.join(" "))
            };
            let cwd = match params["cwd"].as_str() {
                Some(raw) if !raw.trim().is_empty() => resolve_acp_path(raw, &session_cwd)?,
                _ => session_cwd.clone(),
            };
            approvals
                .check_tool_permission(
                    &meta,
                    &agent_label,
                    "bash",
                    &json!({ "command": base }),
                    &cwd,
                    cancel,
                )
                .await?;
            let output_byte_limit = params["outputByteLimit"].as_u64().unwrap_or(0) as usize;
            let term_id = format!("term_{}", &Uuid::new_v4().simple().to_string()[..8]);
            let term_cancel = meta.turn_cancel.child_token();
            let (res_tx, res_rx) = oneshot::channel();

            let track = sess_cp.is_enabled() && !is_read_only_shell(&base);
            let before_tree = if track {
                sess_cp.capture_workspace_tree().0
            } else {
                Default::default()
            };
            let sandbox_cfg = SandboxConfig {
                enabled: sess_sandbox.enabled,
                allow_network: sess_sandbox.allow_network,
                workspace: cwd.clone(),
                cwd: cwd.clone(),
                extra_writable_paths: sess_sandbox.extra_writable_paths,
                protected_write_paths: sess_sandbox.protected_write_paths,
                extra_env: Vec::new(),
                allowed_localhost_ports: sess_allowed_ports,
            };
            let proc_reg = Arc::clone(proc_registry);
            let checkpoints_clone = sess_cp;
            let sess_clone = Arc::clone(&sess);
            let seq_clone = Arc::clone(&approvals.seq);
            let base_preview = base.clone();
            let run_cancel = term_cancel.clone();
            tokio::spawn(async move {
                let run_res = run_shell_command(
                    &full,
                    &sandbox_cfg,
                    Duration::from_secs(120),
                    &proc_reg,
                    &run_cancel,
                )
                .await;
                let exec_res = match run_res {
                    Ok(out) => {
                        let combined = if out.stderr.is_empty() {
                            out.stdout
                        } else if out.stdout.is_empty() {
                            out.stderr
                        } else {
                            format!("{}\n{}", out.stdout, out.stderr)
                        };
                        TerminalExecResult {
                            output: combined,
                            exit_code: Some(out.exit_code),
                            timed_out: out.timed_out,
                        }
                    }
                    Err(e) => TerminalExecResult {
                        output: format!("terminal error: {e}"),
                        exit_code: Some(1),
                        timed_out: false,
                    },
                };
                if track {
                    let (diffs, cp) =
                        checkpoints_clone.record_workspace_mutation(&before_tree, &base_preview);
                    if emit_events {
                        for d in &diffs {
                            seq_clone.emit(run_event::Payload::FileChanged(d.clone()));
                        }
                        if let Some(cp) = cp {
                            seq_clone.emit(run_event::Payload::CheckpointCreated(cp));
                        }
                    }
                    if !diffs.is_empty() {
                        let mut s = sess_clone.lock().unwrap_or_else(|e| e.into_inner());
                        for d in diffs {
                            if !s.files_changed.contains(&d.path) {
                                s.files_changed.push(d.path.clone());
                            }
                            s.file_changes.push(d);
                        }
                    }
                }
                let _ = res_tx.send(exec_res);
            });

            terminals.lock().await.insert(
                term_id.clone(),
                AcpTerminalState {
                    output_byte_limit,
                    cancel: term_cancel,
                    result_rx: Some(res_rx),
                    result: None,
                },
            );
            Ok(json!({ "terminalId": term_id }))
        }

        "terminal/output" => {
            let term_id = params["terminalId"].as_str().unwrap_or("");
            let mut terms = terminals.lock().await;
            let t = terms.get_mut(term_id).ok_or_else(|| AcpError::Rpc {
                code: -32602,
                message: "unknown terminalId".to_string(),
            })?;
            if t.result.is_none() {
                if let Some(rx) = t.result_rx.as_mut() {
                    if let Ok(r) = rx.try_recv() {
                        t.result = Some(r);
                        t.result_rx = None;
                    }
                }
            }
            let (text, truncated) = t.formatted_output();
            let mut out = json!({ "output": text, "truncated": truncated });
            if let Some(ref r) = t.result {
                out["exitStatus"] = json!({
                    "exitCode": r.exit_code,
                    "signal": if r.timed_out { Value::String("SIGTERM".into()) } else { Value::Null },
                });
            }
            Ok(out)
        }

        "terminal/wait_for_exit" => {
            let term_id = params["terminalId"].as_str().unwrap_or("");
            let rx_opt = {
                let mut terms = terminals.lock().await;
                let t = terms.get_mut(term_id).ok_or_else(|| AcpError::Rpc {
                    code: -32602,
                    message: "unknown terminalId".to_string(),
                })?;
                if let Some(ref r) = t.result {
                    return Ok(json!({
                        "exitCode": r.exit_code,
                        "signal": if r.timed_out { Value::String("SIGTERM".into()) } else { Value::Null },
                    }));
                }
                t.result_rx.take()
            };
            let res = match rx_opt {
                Some(rx) => rx.await.ok(),
                None => None,
            };
            if let Some(ref r) = res {
                let mut terms = terminals.lock().await;
                if let Some(t) = terms.get_mut(term_id) {
                    t.result = Some(r.clone());
                }
            }
            match res {
                Some(r) => Ok(json!({
                    "exitCode": r.exit_code,
                    "signal": if r.timed_out { Value::String("SIGTERM".into()) } else { Value::Null },
                })),
                None => Ok(json!({ "exitCode": Value::Null, "signal": Value::Null })),
            }
        }

        "terminal/kill" => {
            let term_id = params["terminalId"].as_str().unwrap_or("");
            let terms = terminals.lock().await;
            let t = terms.get(term_id).ok_or_else(|| AcpError::Rpc {
                code: -32602,
                message: "unknown terminalId".to_string(),
            })?;
            t.cancel.cancel();
            Ok(json!({}))
        }

        "terminal/release" => {
            let term_id = params["terminalId"].as_str().unwrap_or("");
            let mut terms = terminals.lock().await;
            let t = terms.remove(term_id).ok_or_else(|| AcpError::Rpc {
                code: -32602,
                message: "unknown terminalId".to_string(),
            })?;
            t.cancel.cancel();
            Ok(json!({}))
        }

        _ => Err(AcpError::Rpc {
            code: -32601,
            message: format!("Method not found: {method}"),
        }),
    }
}

// ============================================================================
// Run-scoped ACP Manager (pool + delegation + worktree + audit)
// ============================================================================

pub struct AcpManager {
    configs: Vec<AcpAgentConfig>,
    mcp_servers: Vec<McpServerSpec>,
    clients: AsyncMutex<HashMap<String, Arc<AcpClientRuntime>>>,
    grants: Arc<Mutex<AcpGrantState>>,
}

impl AcpManager {
    pub fn new(specs: &[AcpAgentSpec], mcp_servers: &[McpServerSpec]) -> Self {
        let (_tx, rx) = mpsc::unbounded_channel();
        Self::with_session_grants(specs, mcp_servers, "", &[], rx)
    }

    pub fn with_session_grants(
        specs: &[AcpAgentSpec],
        mcp_servers: &[McpServerSpec],
        session_id: &str,
        session_grants: &[SessionGrant],
        revoke_rx: mpsc::UnboundedReceiver<RevokeSessionGrantCommand>,
    ) -> Self {
        let configs = specs
            .iter()
            .map(AcpAgentConfig::from_proto)
            .filter(|c| c.enabled && !c.command.trim().is_empty())
            .collect();
        Self {
            configs,
            mcp_servers: mcp_servers.to_vec(),
            clients: AsyncMutex::new(HashMap::new()),
            grants: Arc::new(Mutex::new(AcpGrantState::new(
                session_id.to_string(),
                session_grants,
                revoke_rx,
            ))),
        }
    }

    pub fn configured_names(&self) -> Vec<String> {
        self.configs.iter().map(|c| c.name.clone()).collect()
    }

    pub fn config_named(&self, name: &str) -> Option<AcpAgentConfig> {
        self.configs
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name.trim()))
            .cloned()
    }

    fn mcp_servers_json(&self, cfg: &AcpAgentConfig) -> Value {
        if !cfg.pass_mcp_servers {
            return Value::Array(Vec::new());
        }
        let mut arr = Vec::new();
        for srv in &self.mcp_servers {
            match srv.transport.as_ref() {
                Some(mcp_server_spec::Transport::Stdio(stdio)) => {
                    let mut env_pairs: Vec<_> = stdio.env.iter().collect();
                    env_pairs.sort_by(|a, b| a.0.cmp(b.0));
                    let env_json: Vec<Value> = env_pairs
                        .into_iter()
                        .map(|(k, v)| json!({ "name": k, "value": v }))
                        .collect();
                    arr.push(json!({
                        "name": srv.name,
                        "command": stdio.command,
                        "args": stdio.args,
                        "env": env_json,
                    }));
                }
                Some(mcp_server_spec::Transport::Http(http)) => {
                    let mut hdr_pairs: Vec<_> = http.headers.iter().collect();
                    hdr_pairs.sort_by(|a, b| a.0.cmp(b.0));
                    let hdr_json: Vec<Value> = hdr_pairs
                        .into_iter()
                        .map(|(k, v)| json!({ "name": k, "value": v }))
                        .collect();
                    arr.push(json!({
                        "type": "http",
                        "name": srv.name,
                        "url": http.url,
                        "headers": hdr_json,
                    }));
                }
                None => {}
            }
        }
        Value::Array(arr)
    }

    pub async fn shutdown(&self) {
        let mut map = self.clients.lock().await;
        for (_, client) in map.drain() {
            client.shutdown().await;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn delegate<S: Fn(RunEvent) + Send + Sync + 'static>(
        &self,
        req: AcpDelegateRequest,
        policy: &ExecutionPolicy,
        tools: &ToolSuite,
        gate: Parent<'_>,
        seq: &Arc<EventSequencer<S>>,
        parent_cancel: &CancellationToken,
        file_changes: &mut Vec<FileChangeDiff>,
    ) -> ToolExecutionOutput {
        let Some(cfg) = self.config_named(&req.agent) else {
            let names = self.configured_names();
            let hint = if names.is_empty() {
                "(none — add one in 设置 → 外部智能体)".to_string()
            } else {
                names.join(", ")
            };
            return ToolExecutionOutput::err(format!(
                "unknown ACP agent '{}'. Configured: {hint}",
                req.agent
            ));
        };

        let mut task = BackgroundTask {
            id: format!("acp_{}", &Uuid::new_v4().simple().to_string()[..12]),
            owner: "main".to_string(),
            kind: "acp".to_string(),
            request_json: json!({
                "agent": cfg.name,
                "prompt": req.prompt,
                "session_id": req.session_id,
                "mode": req.mode,
                "worktree": req.worktree,
                "description": req.title,
            })
            .to_string(),
            ..Default::default()
        };

        let use_worktree = req.worktree.as_deref().and_then(|wt| {
            let trimmed = wt.trim();
            let lower = trimmed.to_lowercase();
            if trimmed.is_empty() || matches!(lower.as_str(), "false" | "no" | "none") {
                None
            } else if matches!(lower.as_str(), "auto" | "true" | "yes") {
                Some(task.id.clone())
            } else {
                Some(trimmed.to_string())
            }
        });
        if let Some(ref wt_name) = use_worktree {
            task.worktree = wt_name.clone();
        }

        let token = parent_cancel.child_token();
        if let Err(e) = tools.tasks.start(&mut task, token.clone()) {
            return ToolExecutionOutput::err(e);
        }

        let tree = if let Some(ref wt_name) = use_worktree {
            if let Some((_, existing_tree)) = seq.trees.remove(wt_name) {
                Ok(Some(existing_tree))
            } else {
                Tree::create(&tools.workspace, "").await.map(Some)
            }
        } else {
            Ok(None)
        };
        let tree = match tree {
            Ok(t) => t,
            Err(e) => {
                task.status = "failed".to_string();
                task.output = format!("Cannot prepare worktree: {e}");
                task.finished_at_ms = now_ms();
                tools.tasks.publish(&task);
                return ToolExecutionOutput::err(task.output);
            }
        };

        let effective_cwd = tree
            .as_ref()
            .map(|t| t.path.clone())
            .unwrap_or_else(|| tools.workspace.clone());
        let emit_workspace_events = tree.is_none();
        let mut turn_sandbox_policy = tools.sandbox_policy.clone();
        if tree.is_some() {
            turn_sandbox_policy.extra_writable_paths.clear();
        }
        let checkpoints = if tree.is_some() {
            CheckpointTracker::new(
                effective_cwd.clone(),
                &tools.runtime_dir,
                task.session_id.clone(),
                task.run_id.clone(),
                format!("acp:{}", cfg.name),
                false,
            )
        } else {
            tools.checkpoints.for_subagent(format!("acp:{}", cfg.name))
        };

        let approvals = Arc::new(AcpApprovalCtx {
            seq: Arc::clone(seq),
            interrupts: Arc::new(gate.interrupts.clone()),
            worker_id: gate.worker_id.to_string(),
            grants: Arc::clone(&self.grants),
        });

        let key = cfg.name.to_lowercase();
        let client = {
            let mut map = self.clients.lock().await;
            let reuse = map.get(&key).filter(|c| c.conn.is_running()).cloned();
            if let Some(c) = reuse {
                c
            } else {
                if let Some(old) = map.remove(&key) {
                    old.shutdown().await;
                }
                match AcpClientRuntime::start(
                    cfg.clone(),
                    &tools.workspace,
                    Arc::clone(&tools.tasks),
                    tools.sandbox_policy.clone(),
                    Arc::clone(&tools.proc_registry),
                    checkpoints.clone(),
                    Arc::clone(&approvals),
                    parent_cancel.clone(),
                )
                .await
                {
                    Ok(c) => {
                        map.insert(key.clone(), Arc::clone(&c));
                        c
                    }
                    Err(e) => {
                        if let Some(t) = tree {
                            let _ = std::fs::remove_dir_all(t.path);
                        }
                        task.status = "failed".to_string();
                        task.output = e.to_string();
                        task.finished_at_ms = now_ms();
                        tools.tasks.publish(&task);
                        return ToolExecutionOutput::err(e.to_string());
                    }
                }
            }
        };

        let mcp_json = self.mcp_servers_json(&cfg);
        let sess_res: Result<Arc<Mutex<AcpTurnState>>, AcpError> = if let Some(ref sid) =
            req.session_id
        {
            let existing = client
                .sessions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(sid)
                .cloned();
            if let Some(s) = existing {
                let busy = s.lock().unwrap_or_else(|e| e.into_inner()).prompting;
                if busy {
                    Err(AcpError::Protocol(format!(
                        "session {sid} is still working; wait for it or cancel it first"
                    )))
                } else {
                    s.lock().unwrap_or_else(|e| e.into_inner()).reset_turn(
                        task.clone(),
                        effective_cwd.clone(),
                        checkpoints.clone(),
                        policy.clone(),
                        turn_sandbox_policy.clone(),
                        tools.allowed_localhost_ports.clone(),
                        token.clone(),
                        gate.round,
                        gate.max_rounds,
                        gate.isolated,
                        emit_workspace_events,
                    );
                    Ok(s)
                }
            } else if !client.supports_load_session {
                Err(AcpError::Protocol(format!(
                    "该智能体不支持 session/load，无法恢复会话 {sid}"
                )))
            } else {
                let state = Arc::new(Mutex::new(AcpTurnState {
                    session_id: sid.clone(),
                    cwd: effective_cwd.clone(),
                    cancelled: false,
                    prompting: false,
                    text: String::new(),
                    thoughts: String::new(),
                    tool_calls: HashMap::new(),
                    tool_call_count: 0,
                    files_changed: Vec::new(),
                    current_mode: None,
                    current_model: None,
                    config_options: Vec::new(),
                    task: task.clone(),
                    file_changes: Vec::new(),
                    checkpoints: checkpoints.clone(),
                    policy: policy.clone(),
                    sandbox_policy: turn_sandbox_policy.clone(),
                    allowed_localhost_ports: tools.allowed_localhost_ports.clone(),
                    turn_cancel: token.clone(),
                    round: gate.round,
                    max_rounds: gate.max_rounds,
                    isolated: gate.isolated,
                    emit_workspace_events,
                }));
                client
                    .sessions
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(sid.clone(), Arc::clone(&state));
                match client
                    .request_with_auth(
                        "session/load",
                        json!({
                            "sessionId": sid,
                            "cwd": effective_cwd.to_string_lossy(),
                            "mcpServers": mcp_json,
                        }),
                        Some(Duration::from_secs(120)),
                    )
                    .await
                {
                    Ok(r) => {
                        let config_options = parse_session_config_options(&r);
                        let current_model = parse_session_current_model(&r, &config_options);
                        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                        guard.text.clear();
                        guard.thoughts.clear();
                        guard.config_options = config_options;
                        guard.current_model = current_model;
                        Ok(Arc::clone(&state))
                    }
                    Err(e) => {
                        client
                            .sessions
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(sid);
                        Err(e)
                    }
                }
            }
        } else {
            match client
                .request_with_auth(
                    "session/new",
                    json!({
                        "cwd": effective_cwd.to_string_lossy(),
                        "mcpServers": mcp_json,
                    }),
                    Some(Duration::from_secs(120)),
                )
                .await
            {
                Ok(r) => match r["sessionId"].as_str() {
                    Some(sid) if !sid.is_empty() => {
                        let mode = r["modes"]["currentModeId"].as_str().map(ToString::to_string);
                        let config_options = parse_session_config_options(&r);
                        let current_model = parse_session_current_model(&r, &config_options);
                        let state = Arc::new(Mutex::new(AcpTurnState {
                            session_id: sid.to_string(),
                            cwd: effective_cwd.clone(),
                            cancelled: false,
                            prompting: false,
                            text: String::new(),
                            thoughts: String::new(),
                            tool_calls: HashMap::new(),
                            tool_call_count: 0,
                            files_changed: Vec::new(),
                            current_mode: mode,
                            current_model,
                            config_options,
                            task: task.clone(),
                            file_changes: Vec::new(),
                            checkpoints: checkpoints.clone(),
                            policy: policy.clone(),
                            sandbox_policy: turn_sandbox_policy.clone(),
                            allowed_localhost_ports: tools.allowed_localhost_ports.clone(),
                            turn_cancel: token.clone(),
                            round: gate.round,
                            max_rounds: gate.max_rounds,
                            isolated: gate.isolated,
                            emit_workspace_events,
                        }));
                        client
                            .sessions
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(sid.to_string(), Arc::clone(&state));
                        Ok(state)
                    }
                    _ => Err(AcpError::Protocol("session/new 未返回 sessionId".to_string())),
                },
                Err(e) => Err(e),
            }
        };

        let sess = match sess_res {
            Ok(s) => s,
            Err(e) => {
                if let Some(t) = tree {
                    let _ = std::fs::remove_dir_all(t.path);
                }
                task.status = "failed".to_string();
                task.output = e.to_string();
                task.finished_at_ms = now_ms();
                tools.tasks.publish(&task);
                return ToolExecutionOutput::err(e.to_string());
            }
        };

        let acp_session_id = sess
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_id
            .clone();
        if let Some(desired_mode) = req.mode.as_deref().or_else(|| {
            if cfg.default_mode.trim().is_empty() {
                None
            } else {
                Some(cfg.default_mode.as_str())
            }
        }) {
            let current = sess
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .current_mode
                .clone();
            if current.as_deref() != Some(desired_mode) {
                match client
                    .conn
                    .request(
                        "session/set_mode",
                        json!({ "sessionId": acp_session_id, "modeId": desired_mode }),
                        Some(Duration::from_secs(30)),
                    )
                    .await
                {
                    Ok(_) => {
                        sess.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .current_mode = Some(desired_mode.to_string());
                    }
                    Err(e) => {
                        let label = format!("acp:{}", cfg.name);
                        seq.emit_activity(
                            ActivityCategory::Subagent,
                            &label,
                            format!("切换模式 {desired_mode} 失败"),
                            e.to_string(),
                        );
                    }
                }
            }
        }

        if !cfg.model_config.is_empty() {
            apply_acp_model_config(&client, &sess, &acp_session_id, &cfg, seq).await;
        }

        let started_ms = now_ms();
        let started_instant = Instant::now();
        {
            let mut s = sess.lock().unwrap_or_else(|e| e.into_inner());
            s.prompting = true;
            let mut req_obj = json!({
                "agent": cfg.name,
                "acp_session_id": acp_session_id,
                "prompt": req.prompt,
                "mode": s.current_mode,
                "worktree": use_worktree,
                "description": req.title,
            });
            if !cfg.model_config.is_empty() {
                req_obj["model_config"] = json!({
                    "main_model": cfg.model_config.main_model,
                    "main_reasoning_effort": cfg.model_config.main_reasoning_effort,
                    "subagent_model": cfg.model_config.subagent_model,
                    "subagent_reasoning_effort": cfg.model_config.subagent_reasoning_effort,
                    "compaction_model": cfg.model_config.compaction_model,
                    "compaction_reasoning_effort": cfg.model_config.compaction_reasoning_effort,
                });
            }
            s.task.request_json = req_obj.to_string();
            task = s.task.clone();
        }
        tools.tasks.publish(&task);

        let timeout_secs = crate::effective_subagent_timeout_secs(policy, req.timeout_seconds);
        let prompt_fut = client.conn.request(
            "session/prompt",
            json!({
                "sessionId": acp_session_id,
                "prompt": [{ "type": "text", "text": req.prompt }],
            }),
            None,
        );
        tokio::pin!(prompt_fut);

        let mut timed_out = false;
        let prompt_res = tokio::select! {
            _ = token.cancelled() => {
                sess.lock().unwrap_or_else(|e| e.into_inner()).cancelled = true;
                client.conn.notify("session/cancel", json!({ "sessionId": acp_session_id }));
                let grace = Duration::from_secs(3);
                match tokio::time::timeout(grace, &mut prompt_fut).await {
                    Ok(r) => r,
                    Err(_) => {
                        client.shutdown().await;
                        Ok(json!({ "stopReason": "cancelled" }))
                    }
                }
            }
            res = tokio::time::timeout(Duration::from_secs(timeout_secs), &mut prompt_fut) => {
                match res {
                    Ok(r) => r,
                    Err(_) => {
                        timed_out = true;
                        sess.lock().unwrap_or_else(|e| e.into_inner()).cancelled = true;
                        client.conn.notify("session/cancel", json!({ "sessionId": acp_session_id }));
                        client.shutdown().await;
                        Err(AcpError::Timeout("session/prompt".to_string()))
                    }
                }
            }
        };

        let duration_ms = started_instant.elapsed().as_millis() as i64;
        let (stop_reason, error_text, is_error) = match prompt_res {
            Ok(v) => {
                let sr = v["stopReason"]
                    .as_str()
                    .unwrap_or("end_turn")
                    .to_string();
                let is_err = sr == "refusal";
                (sr, String::new(), is_err)
            }
            Err(e) => {
                let sr = if timed_out {
                    "timeout".to_string()
                } else {
                    "error".to_string()
                };
                (sr, e.to_string(), true)
            }
        };

        // Collect worktree patch if isolated
        let mut worktree_note = String::new();
        if let Some(tree) = tree {
            match tree.patch().await {
                Ok(patch) => {
                    task.patch = patch;
                    gate.interrupts.captured(&task.run_id, tree.path);
                    if !task.patch.is_empty() {
                        worktree_note = format!(
                            "\n[worktree={} saved patch ({} bytes); use subagent_status(agent_id=\"{}\") to inspect]",
                            task.worktree,
                            task.patch.len(),
                            task.id
                        );
                    }
                }
                Err(e) => {
                    worktree_note = format!(
                        "\n[worktree={} patch capture failed ({e}); retained at {}]",
                        task.worktree,
                        tree.path.display()
                    );
                }
            }
        }

        let (body, tool_calls, files_changed, collected_diffs, cancelled_flag) = {
            let mut s = sess.lock().unwrap_or_else(|e| e.into_inner());
            s.prompting = false;
            task.steps = s.task.steps.clone();
            (
                s.text.trim().to_string(),
                s.tool_call_count,
                s.files_changed.clone(),
                std::mem::take(&mut s.file_changes),
                s.cancelled,
            )
        };
        file_changes.extend(collected_diffs);

        task.finished_at_ms = now_ms();
        task.status = if timed_out {
            "failed".to_string()
        } else if cancelled_flag || stop_reason == "cancelled" {
            "cancelled".to_string()
        } else if is_error {
            "failed".to_string()
        } else {
            "completed".to_string()
        };

        let audit = AcpAuditPayload {
            id: format!("acpaud_{}", &Uuid::new_v4().simple().to_string()[..12]),
            agent: cfg.name.clone(),
            acp_session_id: acp_session_id.clone(),
            started_at_ms: started_ms,
            duration_ms,
            tool_calls,
            files_changed: files_changed.clone(),
            stop_reason: stop_reason.clone(),
            error: error_text.clone(),
            worktree: task.worktree.clone(),
        };
        if let Ok(audit_json) = serde_json::to_string(&audit) {
            let title = if is_error {
                format!("ACP 委派失败：{}", cfg.name)
            } else if cancelled_flag || stop_reason == "cancelled" {
                format!("ACP 委派已取消：{}", cfg.name)
            } else {
                format!("ACP 委派完成：{}", cfg.name)
            };
            let label = format!("acp:{}", cfg.name);
            seq.emit_activity(
                ActivityCategory::Subagent,
                &label,
                title,
                format!("{ACP_AUDIT_ACTIVITY_PREFIX}{audit_json}"),
            );
        }

        let summary = if !error_text.is_empty() {
            format!(
                "Error: {error_text}\n[agent_id={}, acp_session_id={}, stop_reason={stop_reason}, tool_calls={tool_calls}, duration={}s]{worktree_note}",
                task.id,
                acp_session_id,
                duration_ms / 1000
            )
        } else {
            let text = if body.is_empty() {
                "(no text output)".to_string()
            } else {
                body
            };
            let files_part = if files_changed.is_empty() {
                String::new()
            } else {
                let sample: Vec<_> = files_changed.iter().take(20).cloned().collect();
                format!(", files_changed={}", sample.join(", "))
            };
            format!(
                "{text}\n[agent_id={}, acp_session_id={acp_session_id}, stop_reason={stop_reason}, tool_calls={tool_calls}, duration={}s{files_part}]{worktree_note}",
                task.id,
                duration_ms / 1000
            )
        };
        task.output = summary.clone();
        tools.tasks.publish(&task);

        if is_error {
            ToolExecutionOutput::err(summary)
        } else {
            ToolExecutionOutput::ok(summary)
        }
    }
}

async fn apply_acp_model_config<S: Fn(RunEvent) + Send + Sync + 'static>(
    client: &Arc<AcpClientRuntime>,
    sess: &Arc<Mutex<AcpTurnState>>,
    acp_session_id: &str,
    cfg: &AcpAgentConfig,
    seq: &Arc<EventSequencer<S>>,
) {
    let mc = &cfg.model_config;
    let label = format!("acp:{}", cfg.name);

    // 1. Main model: prefer session/set_config_option when advertised, else session/set_model.
    let main_model = mc.main_model.trim();
    if !main_model.is_empty() {
        let (model_opt_id, model_opt_current, current_model) = {
            let s = sess.lock().unwrap_or_else(|e| e.into_inner());
            let opt = s
                .config_options
                .iter()
                .find(|o| o.category == "model" || o.id.eq_ignore_ascii_case("model"));
            (
                opt.map(|o| o.id.clone()),
                opt.map(|o| o.current_value.clone()),
                s.current_model.clone(),
            )
        };
        if let Some(config_id) = model_opt_id {
            if model_opt_current.as_deref() != Some(main_model) {
                match client
                    .conn
                    .request(
                        "session/set_config_option",
                        json!({
                            "sessionId": acp_session_id,
                            "configId": config_id,
                            "value": main_model,
                        }),
                        Some(Duration::from_secs(30)),
                    )
                    .await
                {
                    Ok(_) => {
                        let mut s = sess.lock().unwrap_or_else(|e| e.into_inner());
                        s.current_model = Some(main_model.to_string());
                        if let Some(o) = s.config_options.iter_mut().find(|o| o.id == config_id) {
                            o.current_value = main_model.to_string();
                        }
                    }
                    Err(e) => {
                        seq.emit_activity(
                            ActivityCategory::Subagent,
                            &label,
                            format!("设置主模型 {main_model} 失败"),
                            e.to_string(),
                        );
                    }
                }
            }
        } else if current_model.as_deref() != Some(main_model) {
            match client
                .conn
                .request(
                    "session/set_model",
                    json!({
                        "sessionId": acp_session_id,
                        "modelId": main_model,
                    }),
                    Some(Duration::from_secs(30)),
                )
                .await
            {
                Ok(_) => {
                    sess.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .current_model = Some(main_model.to_string());
                }
                Err(e) => {
                    seq.emit_activity(
                        ActivityCategory::Subagent,
                        &label,
                        format!("设置主模型 {main_model} 失败"),
                        e.to_string(),
                    );
                }
            }
        }
    }

    // 2. Reasoning effort / subagent / compaction options: apply via session/set_config_option when advertised.
    let targets: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "主模型思考强度",
            mc.main_reasoning_effort.trim(),
            &["thought_level", "reasoning_effort", "thinking_level"],
            &["thought_level", "reasoning_effort", "thinking_level", "thinking"],
        ),
        (
            "Subagent 模型",
            mc.subagent_model.trim(),
            &["subagent_model"],
            &["subagent_model", "subagentModel"],
        ),
        (
            "Subagent 思考强度",
            mc.subagent_reasoning_effort.trim(),
            &["subagent_thought_level", "subagent_reasoning_effort"],
            &[
                "subagent_thought_level",
                "subagent_reasoning_effort",
                "subagentThoughtLevel",
                "subagentReasoningEffort",
            ],
        ),
        (
            "压缩上下文模型",
            mc.compaction_model.trim(),
            &["compaction_model"],
            &["compaction_model", "compactionModel"],
        ),
        (
            "压缩上下文思考强度",
            mc.compaction_reasoning_effort.trim(),
            &["compaction_thought_level", "compaction_reasoning_effort"],
            &[
                "compaction_thought_level",
                "compaction_reasoning_effort",
                "compactionThoughtLevel",
                "compactionReasoningEffort",
            ],
        ),
    ];

    for (desc, value, categories, ids) in targets {
        if value.is_empty() {
            continue;
        }
        let matched = {
            let s = sess.lock().unwrap_or_else(|e| e.into_inner());
            s.config_options
                .iter()
                .find(|o| {
                    categories.iter().any(|c| o.category.eq_ignore_ascii_case(c))
                        || ids.iter().any(|id| o.id.eq_ignore_ascii_case(id))
                })
                .map(|o| (o.id.clone(), o.current_value.clone()))
        };
        let Some((config_id, current_value)) = matched else {
            continue;
        };
        if current_value == *value {
            continue;
        }
        match client
            .conn
            .request(
                "session/set_config_option",
                json!({
                    "sessionId": acp_session_id,
                    "configId": config_id,
                    "value": value,
                }),
                Some(Duration::from_secs(30)),
            )
            .await
        {
            Ok(_) => {
                let mut s = sess.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(o) = s.config_options.iter_mut().find(|o| o.id == config_id) {
                    o.current_value = (*value).to_string();
                }
            }
            Err(e) => {
                seq.emit_activity(
                    ActivityCategory::Subagent,
                    &label,
                    format!("设置{desc} {value} 失败"),
                    e.to_string(),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_proto::harness::v1::{SandboxPolicy, StdioMcp};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn discovery_uses_grok_build_stdio_and_skips_gemini() {
        assert!(KNOWN_ACP_AGENTS.contains(&("grok-build", "grok", &["agent", "stdio"])));
        assert!(!KNOWN_ACP_AGENTS
            .iter()
            .any(|(name, binary, _)| *name == "gemini" || *binary == "gemini"));
    }

    #[tokio::test]
    async fn grok_probe_keeps_init_catalog_and_prefers_authenticated_session() {
        let script = r#"
import json, sys
cached = len(sys.argv) > 1
authenticated = False
for line in sys.stdin:
    req = json.loads(line)
    reply = {"jsonrpc":"2.0", "id":req["id"]}
    if req["method"] == "initialize":
        methods = [{"id":"grok.com","name":"Grok Build"}]
        if cached:
            methods.append({"id":"cached_token"})
        reply["result"] = {
            "protocolVersion":1, "authMethods":methods,
            "_meta":{"grokShell":False, "defaultAuthMethodId":"cached_token" if cached else None,
                     "modelState":{"currentModelId":"default",
                                   "availableModels":[{"modelId":"default","name":"Auto"}]}}}
    elif req["method"] == "authenticate":
        assert cached and req["params"] == {"methodId":"cached_token","_meta":{"headless":True}}
        authenticated = True
        reply["result"] = {}
    elif req["method"] == "session/new":
        if not authenticated:
            reply["error"] = {"code":-32000, "message":"Authentication required"}
        else:
            reply["result"] = {"sessionId":"test", "models":{"currentModelId":"m2",
                "availableModels":[{"modelId":"m1","name":"First"},{"modelId":"m2","name":"Second"}]}}
    print(json.dumps(reply), flush=True)
"#;
        let mut cfg: AcpAgentConfig = serde_json::from_value(json!({
            "name": "grok-build", "command": "python3", "args": ["-c", script]
        }))
        .unwrap();
        let guest = test_agent(&cfg).await;
        assert!(
            guest.ok && guest.session_warning.contains("grok login"),
            "{}",
            guest.message
        );
        assert_eq!(guest.default_model_id, "default");
        assert_eq!(guest.available_models.len(), 1);
        assert_eq!(guest.available_models[0].name, "Auto");

        cfg.args.push("cached".into());
        let signed_in = test_agent(&cfg).await;
        assert!(
            signed_in.ok && signed_in.session_warning.is_empty(),
            "{}",
            signed_in.message
        );
        assert_eq!(signed_in.default_model_id, "m2");
        assert_eq!(signed_in.available_models.len(), 2);
        assert_eq!(signed_in.available_models[1].id, "m2");
    }

    #[test]
    fn grok_catalog_fallback_handles_empty_session_and_respects_explicit_auth() {
        let init = json!({
            "authMethods": [{"id":"grok.com"}, {"id":"xai.api_key"}],
            "_meta": {"defaultAuthMethodId":"grok.com", "modelState":{
                "currentModelId":"a", "availableModels":[
                    {"modelId":"a","name":"First"}, {"modelId":"b"}, {"modelId":"b"}
                ]
            }}
        });
        let session = json!({"models":{"currentModelId":"b","availableModels":[]}});
        let (models, _, current) = extract_session_model_options(&session, &init);
        assert_eq!(current, "b");
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].name, "b");
        let mut cfg: AcpAgentConfig = serde_json::from_value(json!({
            "name":"grok-build", "command":"grok"
        }))
        .unwrap();
        assert!(acp_auth_params(&cfg, &init).is_none());
        cfg.auth_method_id = "xai.api_key".into();
        assert_eq!(
            acp_auth_params(&cfg, &init),
            Some(json!({"methodId":"xai.api_key"}))
        );
    }

    fn write_mock_acp_script(dir: &Path) -> PathBuf {
        let script = dir.join("mock_acp.py");
        let code = r#"#!/usr/bin/env python3
import json, os, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

req_id = 1000
pending_responses = {}

def call_client(method, params):
    global req_id
    req_id += 1
    cid = req_id
    send({"jsonrpc": "2.0", "id": cid, "method": method, "params": params})
    while True:
        line = sys.stdin.readline()
        if not line:
            raise EOFError("stdin closed")
        msg = json.loads(line)
        if msg.get("id") == cid and "method" not in msg:
            if "error" in msg:
                return {"_error": msg["error"]}
            return msg.get("result", {})
        if msg.get("method") == "session/cancel":
            return {"_cancelled": True}

sessions = {}
session_counter = 0

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    mid = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {}

    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": mid,
            "result": {
                "protocolVersion": 1,
                "agentCapabilities": {"loadSession": True},
                "agentInfo": {"name": "mock-acp", "version": "1.0.0"},
                "authMethods": [{"id": "tok", "name": "Token"}],
            },
        })
    elif method == "session/new":
        session_counter += 1
        sid = f"acp_sess_{session_counter}"
        sessions[sid] = {
            "cwd": params.get("cwd", ""),
            "mcpServers": params.get("mcpServers", []),
            "mode": "default",
            "model": "default-model",
            "config": {"thought_level": "medium"},
            "turns": 0,
        }
        send({"jsonrpc": "2.0", "id": mid, "result": {
            "sessionId": sid,
            "modes": {"currentModeId": "default"},
            "models": {
                "currentModelId": "default-model",
                "availableModels": [
                    {"modelId": "default-model", "name": "Default Model"},
                    {"modelId": "gemini-3-pro", "name": "Gemini 3 Pro"},
                ],
            },
            "configOptions": [
                {
                    "id": "thought_level",
                    "category": "thought_level",
                    "currentValue": "medium",
                    "options": [
                        {"value": "low", "name": "Low"},
                        {"value": "medium", "name": "Medium"},
                        {"value": "high", "name": "High"},
                    ],
                },
                {"id": "subagent_model", "category": "subagent_model", "currentValue": ""},
                {"id": "compaction_model", "category": "compaction_model", "currentValue": ""},
            ],
        }})
    elif method == "session/load":
        sid = params.get("sessionId")
        sessions[sid] = {
            "cwd": params.get("cwd", ""),
            "mcpServers": params.get("mcpServers", []),
            "mode": "default",
            "model": "default-model",
            "config": {"thought_level": "medium"},
            "turns": 1,
        }
        send({"jsonrpc": "2.0", "id": mid, "result": {"loaded": True}})
    elif method == "session/set_mode":
        sid = params.get("sessionId")
        if sid in sessions:
            sessions[sid]["mode"] = params.get("modeId", "default")
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/set_model":
        sid = params.get("sessionId")
        if sid in sessions:
            sessions[sid]["model"] = params.get("modelId", "")
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/set_config_option":
        sid = params.get("sessionId")
        if sid in sessions:
            sessions[sid]["config"][params.get("configId", "")] = params.get("value", "")
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt":
        sid = params.get("sessionId")
        s = sessions[sid]
        s["turns"] += 1
        text = params.get("prompt", [{}])[0].get("text", "")
        if "SLEEP" in text:
            time.sleep(5)
            send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
            continue
        if "MODEL_CONFIG" in text:
            cfg_out = (
                f"model={s['model']} "
                f"thought={s['config'].get('thought_level', '')} "
                f"sub_opt={s['config'].get('subagent_model', '')} "
                f"cmp_opt={s['config'].get('compaction_model', '')} "
                f"env_main={os.environ.get('HARNESS_ACP_MAIN_MODEL', '')}/{os.environ.get('HARNESS_ACP_MAIN_REASONING_EFFORT', '')} "
                f"env_sub={os.environ.get('HARNESS_ACP_SUBAGENT_MODEL', '')}/{os.environ.get('HARNESS_ACP_SUBAGENT_REASONING_EFFORT', '')} "
                f"env_cmp={os.environ.get('HARNESS_ACP_COMPACTION_MODEL', '')}/{os.environ.get('HARNESS_ACP_COMPACTION_REASONING_EFFORT', '')}"
            )
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": cfg_out}},
            }})
            send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
            continue
        if "PERM_WRITE" in text:
            perm = call_client("session/request_permission", {
                "sessionId": sid,
                "toolCall": {"title": "Write secret", "kind": "edit"},
                "options": [
                    {"optionId": "allow_1", "kind": "allow_once"},
                    {"optionId": "reject_1", "kind": "reject_once"},
                ],
            })
            outcome = perm.get("outcome", {})
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"perm={outcome.get('optionId')}"}},
            }})
            send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
            continue
        if "WRITE_AND_TERM" in text:
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "tool_call", "toolCallId": "tc1", "title": "write note", "kind": "edit", "status": "running"},
            }})
            wres = call_client("fs/write_text_file", {
                "sessionId": sid,
                "path": "acp_note.txt",
                "content": "line1\nline2\nline3\n",
            })
            if "_error" in wres:
                send({"jsonrpc": "2.0", "method": "session/update", "params": {
                    "sessionId": sid,
                    "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"write_err={wres['_error']['message']}"}},
                }})
                send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
                continue
            rres = call_client("fs/read_text_file", {"sessionId": sid, "path": "acp_note.txt", "line": 2, "limit": 1})
            tres = call_client("terminal/create", {"sessionId": sid, "command": "printf", "args": ["abcdef123456"], "outputByteLimit": 6})
            tid = tres.get("terminalId")
            call_client("terminal/wait_for_exit", {"sessionId": sid, "terminalId": tid})
            tout = call_client("terminal/output", {"sessionId": sid, "terminalId": tid})
            call_client("terminal/release", {"sessionId": sid, "terminalId": tid})
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc1", "status": "completed"},
            }})
            mcp_names = [m.get("name") for m in s["mcpServers"]]
            reply = f"mode={s['mode']} read={rres.get('content')} term={tout.get('output')} trunc={tout.get('truncated')} mcp={','.join(mcp_names)} turns={s['turns']}"
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}},
            }})
            send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
            continue
        reply = f"echo:{text} turns={s['turns']}"
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid,
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}},
        }})
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script, code).unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        script
    }

    #[tokio::test]
    async fn acp_test_delegate_governance_worktree_and_cancel() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        let rt = tmp.path().join("rt");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&rt).unwrap();
        let script = write_mock_acp_script(tmp.path());

        let cfg = AcpAgentConfig {
            id: "acp_1".into(),
            name: "mock".into(),
            command: "python3".into(),
            args: vec![script.to_string_lossy().into_owned()],
            env: HashMap::new(),
            default_mode: "plan".into(),
            auth_method_id: String::new(),
            pass_mcp_servers: true,
            enabled: true,
            model_config: AcpModelConfig::default(),
        };

        // 1. Test connection handshake + model discovery
        let test_res = test_agent(&cfg).await;
        assert!(test_res.ok, "test_agent failed: {}", test_res.message);
        assert_eq!(test_res.protocol_version, 1);
        assert!(test_res.supports_load_session);
        assert_eq!(test_res.auth_methods.len(), 1);
        assert_eq!(test_res.available_models.len(), 2);
        assert_eq!(test_res.available_models[1].id, "gemini-3-pro");
        assert_eq!(test_res.available_reasoning_efforts.len(), 3);
        assert_eq!(test_res.default_model_id, "default-model");

        // 2. Delegate with MCP forwarding, mode setting, fs write+checkpoint, fs read slice, terminal output limit
        let spec = AcpAgentSpec {
            id: "acp_1".into(),
            name: "mock".into(),
            command: "python3".into(),
            args: vec![script.to_string_lossy().into_owned()],
            env: HashMap::from([
                (ACP_META_DEFAULT_MODE.into(), "plan".into()),
                (ACP_META_PASS_MCP.into(), "true".into()),
            ]),
        };
        let mcp = McpServerSpec {
            id: "m1".into(),
            name: "demo-mcp".into(),
            transport: Some(mcp_server_spec::Transport::Stdio(StdioMcp {
                command: "echo".into(),
                args: vec!["hi".into()],
                env: HashMap::new(),
                secret_env_keys: vec![],
            })),
            enabled_by_default: true,
        };
        let mgr = AcpManager::new(&[spec], &[mcp]);

        let events = Arc::new(Mutex::new(Vec::<RunEvent>::new()));
        let events_sink = Arc::clone(&events);
        let seq = Arc::new(EventSequencer::new(
            "run_1".into(),
            "sess_1".into(),
            move |ev| {
                events_sink.lock().unwrap().push(ev);
            },
        ));
        let interrupts = InterruptBridge::new();
        let tools = ToolSuite::new(
            ws.clone(),
            rt.clone(),
            SandboxPolicy {
                enabled: false,
                allow_network: false,
                extra_writable_paths: vec![],
                protected_write_paths: vec![],
            },
            vec![],
            vec![],
            harness_tools::mcp::McpHub::default(),
            ProcessRegistry::new(),
        )
        .with_checkpoints(CheckpointTracker::new(
            ws.clone(),
            &rt,
            "sess_1".into(),
            "run_1".into(),
            "main".into(),
            true,
        ));
        let mut policy = ExecutionPolicy {
            permission_mode: PermissionMode::AutoApprove as i32,
            checkpoints_enabled: true,
            ..Default::default()
        };
        let cancel = CancellationToken::new();
        let mut diffs = Vec::new();
        let gate = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 1,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out = mgr
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "WRITE_AND_TERM".into(),
                    session_id: None,
                    mode: None,
                    title: Some("test write".into()),
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(30),
                },
                &policy,
                &tools,
                gate,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(!out.is_error, "delegate failed: {}", out.content);
        assert!(out.content.contains("mode=plan"), "out={}", out.content);
        assert!(out.content.contains("read=line2"), "out={}", out.content);
        assert!(
            out.content.contains("term=123456 trunc=True"),
            "out={}",
            out.content
        );
        assert!(out.content.contains("mcp=demo-mcp"), "out={}", out.content);
        assert!(!diffs.is_empty(), "expected checkpoint file diff");
        assert!(ws.join("acp_note.txt").exists());

        // 3. ReadOnly mode rejects write permission
        policy.permission_mode = PermissionMode::ReadOnly as i32;
        let gate_ro = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 2,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_ro = mgr
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "PERM_WRITE".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(30),
                },
                &policy,
                &tools,
                gate_ro,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(out_ro.content.contains("perm=reject_1"), "out={}", out_ro.content);

        // 4. Isolated worktree delivers patch without touching parent workspace
        std::fs::remove_file(ws.join("acp_note.txt")).unwrap();
        policy.permission_mode = PermissionMode::AutoApprove as i32;
        let gate_wt = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 3,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_wt = mgr
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "WRITE_AND_TERM".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: Some("auto".into()),
                    background: false,
                    timeout_seconds: Some(30),
                },
                &policy,
                &tools,
                gate_wt,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(!out_wt.is_error, "wt delegate failed: {}", out_wt.content);
        assert!(!ws.join("acp_note.txt").exists(), "parent ws must stay clean");
        assert!(out_wt.content.contains("saved patch"), "out={}", out_wt.content);

        // 5. Interactive Ask mode: InterruptRaised -> AllowForSession -> InterruptResolved + grant reuse + revocation
        policy.permission_mode = PermissionMode::Ask as i32;
        let (rev_tx, rev_rx) = mpsc::unbounded_channel();
        let mgr_ask = AcpManager::with_session_grants(
            &[AcpAgentSpec {
                id: "acp_ask".into(),
                name: "mock".into(),
                command: "python3".into(),
                args: vec![script.to_string_lossy().into_owned()],
                env: HashMap::new(),
            }],
            &[],
            "sess_1",
            &[],
            rev_rx,
        );
        let interrupts_resolver = interrupts.clone();
        let events_reader = Arc::clone(&events);
        let approver = tokio::spawn(async move {
            for _ in 0..100 {
                let raised_id = {
                    let evs = events_reader.lock().unwrap();
                    evs.iter().rev().find_map(|ev| match ev.payload.as_ref() {
                        Some(run_event::Payload::InterruptRaised(req))
                            if req.tool_name == "acp:mock:edit" =>
                        {
                            Some(req.interrupt_id.clone())
                        }
                        _ => None,
                    })
                };
                if let Some(id) = raised_id {
                    interrupts_resolver.resolve(InterruptResolution {
                        interrupt_id: id,
                        run_id: "run_1".into(),
                        decision: InterruptDecision::AllowForSession as i32,
                        ..Default::default()
                    });
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("InterruptRaised for acp:mock:edit not observed");
        });
        let gate_ask1 = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 4,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_ask1 = mgr_ask
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "PERM_WRITE".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(15),
                },
                &policy,
                &tools,
                gate_ask1,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        approver.await.unwrap();
        assert!(
            out_ask1.content.contains("perm=allow_1"),
            "out={}",
            out_ask1.content
        );
        let has_resolved = events.lock().unwrap().iter().any(|ev| {
            matches!(
                ev.payload.as_ref(),
                Some(run_event::Payload::InterruptResolved(_))
            )
        });
        assert!(has_resolved, "expected InterruptResolved event to be emitted");

        // Second delegation reuses AllowForSession grant without raising a second interrupt
        let raised_before = events
            .lock()
            .unwrap()
            .iter()
            .filter(|ev| matches!(ev.payload.as_ref(), Some(run_event::Payload::InterruptRaised(_))))
            .count();
        let gate_ask2 = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 5,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_ask2 = mgr_ask
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "PERM_WRITE".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(15),
                },
                &policy,
                &tools,
                gate_ask2,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(
            out_ask2.content.contains("perm=allow_1"),
            "out={}",
            out_ask2.content
        );
        let raised_after = events
            .lock()
            .unwrap()
            .iter()
            .filter(|ev| matches!(ev.payload.as_ref(), Some(run_event::Payload::InterruptRaised(_))))
            .count();
        assert_eq!(raised_before, raised_after, "session grant should avoid re-prompting");

        // Live grant revocation forces re-evaluation (isolated=true denies without prompting)
        rev_tx
            .send(RevokeSessionGrantCommand {
                session_id: "sess_1".into(),
                run_id: "run_1".into(),
                kind: GrantKind::Tool as i32,
                value: "acp:mock:edit".into(),
                revoke_all: false,
            })
            .unwrap();
        let gate_revoked = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 6,
            max_rounds: 10,
            isolated: true,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_revoked = mgr_ask
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "PERM_WRITE".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(15),
                },
                &policy,
                &tools,
                gate_revoked,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(
            out_revoked.content.contains("perm=reject_1"),
            "expected revoked grant to be denied under isolated=true: {}",
            out_revoked.content
        );
        mgr_ask.shutdown().await;

        // 6. Timeout handling
        policy.permission_mode = PermissionMode::AutoApprove as i32;
        let gate_to = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 7,
            max_rounds: 10,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out_to = mgr
            .delegate(
                AcpDelegateRequest {
                    agent: "mock".into(),
                    prompt: "SLEEP".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(1),
                },
                &policy,
                &tools,
                gate_to,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(out_to.is_error, "expected timeout error");
        assert!(
            out_to.content.contains("stop_reason=timeout"),
            "out={}",
            out_to.content
        );

        mgr.shutdown().await;
    }

    #[tokio::test]
    async fn acp_global_model_config_propagation() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        let rt = tmp.path().join("rt");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&rt).unwrap();
        let script = write_mock_acp_script(tmp.path());

        let mut env = HashMap::new();
        env.insert(ACP_META_MAIN_MODEL.to_string(), "gemini-3-pro".to_string());
        env.insert(ACP_META_MAIN_REASONING_EFFORT.to_string(), "high".to_string());
        env.insert(ACP_META_SUBAGENT_MODEL.to_string(), "gemini-3-flash".to_string());
        env.insert(ACP_META_SUBAGENT_REASONING_EFFORT.to_string(), "low".to_string());
        env.insert(ACP_META_COMPACTION_MODEL.to_string(), "gemini-2.5-flash".to_string());
        env.insert(ACP_META_COMPACTION_REASONING_EFFORT.to_string(), "minimal".to_string());

        let spec = AcpAgentSpec {
            id: "acp_ag".into(),
            name: "antigravity".into(),
            command: "python3".into(),
            args: vec![script.to_string_lossy().into_owned()],
            env,
        };
        let parsed = AcpAgentConfig::from_proto(&spec);
        assert!(parsed.env.is_empty(), "internal __HARNESS_ACP_* keys must be stripped");
        assert_eq!(parsed.model_config.main_model, "gemini-3-pro");
        assert_eq!(parsed.model_config.main_reasoning_effort, "high");
        assert_eq!(parsed.model_config.subagent_model, "gemini-3-flash");
        assert_eq!(parsed.model_config.subagent_reasoning_effort, "low");
        assert_eq!(parsed.model_config.compaction_model, "gemini-2.5-flash");
        assert_eq!(parsed.model_config.compaction_reasoning_effort, "minimal");

        let mgr = AcpManager::new(&[spec], &[]);
        let seq = Arc::new(EventSequencer::new(
            "run_mc".into(),
            "sess_mc".into(),
            |_ev| {},
        ));
        let tools = ToolSuite::new(
            ws.clone(),
            rt.clone(),
            SandboxPolicy {
                enabled: false,
                allow_network: false,
                extra_writable_paths: vec![],
                protected_write_paths: vec![],
            },
            vec![],
            vec![],
            harness_tools::mcp::McpHub::default(),
            Arc::new(ProcessRegistry::default()),
        );
        let interrupts = InterruptBridge::new();
        let policy = ExecutionPolicy {
            permission_mode: PermissionMode::AutoApprove as i32,
            ..Default::default()
        };
        let cancel = CancellationToken::new();
        let mut diffs = Vec::new();
        let gate = Parent {
            interrupts: &interrupts,
            worker_id: "w1",
            round: 1,
            max_rounds: 5,
            isolated: false,
            run_approved_tools: Default::default(),
            session_approved_tools: Default::default(),
            run_prefixes: vec![],
            session_prefixes: vec![],
        };
        let out = mgr
            .delegate(
                AcpDelegateRequest {
                    agent: "antigravity".into(),
                    prompt: "MODEL_CONFIG".into(),
                    session_id: None,
                    mode: None,
                    title: None,
                    worktree: None,
                    background: false,
                    timeout_seconds: Some(30),
                },
                &policy,
                &tools,
                gate,
                &seq,
                &cancel,
                &mut diffs,
            )
            .await;
        assert!(!out.is_error, "unexpected error: {}", out.content);
        assert!(out.content.contains("model=gemini-3-pro"), "out={}", out.content);
        assert!(out.content.contains("thought=high"), "out={}", out.content);
        assert!(out.content.contains("sub_opt=gemini-3-flash"), "out={}", out.content);
        assert!(out.content.contains("cmp_opt=gemini-2.5-flash"), "out={}", out.content);
        assert!(out.content.contains("env_main=gemini-3-pro/high"), "out={}", out.content);
        assert!(out.content.contains("env_sub=gemini-3-flash/low"), "out={}", out.content);
        assert!(out.content.contains("env_cmp=gemini-2.5-flash/minimal"), "out={}", out.content);

        mgr.shutdown().await;
    }
}
