use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine as _;
use harness_llm::ToolDefinition;
use harness_proto::harness::v1::{
    mcp_server_spec, ImageRef, McpConnectionState, McpDiscovery, McpServerSpec, McpServerStatus,
};
use harness_sandbox::ProcessRegistry;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use zeroize::Zeroize;

const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_TOOLS_LIST_PAGES: usize = 100;
const MAX_MCP_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const MCP_TOOL_CALL_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct McpCallOutcome {
    pub content: String,
    pub is_error: bool,
    pub images: Vec<ImageRef>,
}

enum McpTransportClient {
    Stdio(Arc<Mutex<StdioSession>>),
    Http(Arc<HttpSession>),
}

impl Clone for McpTransportClient {
    fn clone(&self) -> Self {
        match self {
            Self::Stdio(s) => Self::Stdio(Arc::clone(s)),
            Self::Http(h) => Self::Http(Arc::clone(h)),
        }
    }
}

struct StdioSession {
    child: Child,
    pgid: i32,
    proc_registry: Arc<ProcessRegistry>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl StdioSession {
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for StdioSession {
    fn drop(&mut self) {
        self.proc_registry.unregister(self.pgid);
        #[cfg(unix)]
        if self.pgid > 1 {
            unsafe {
                let _ = libc::killpg(self.pgid, libc::SIGTERM);
                let _ = libc::killpg(self.pgid, libc::SIGKILL);
            }
        }
        let _ = self.child.start_kill();
    }
}

struct HttpSession {
    client: reqwest::Client,
    url: String,
    headers: HashMap<String, String>,
    session_id: Mutex<Option<String>>,
    next_id: AtomicU64,
}

#[derive(Clone)]
struct RegisteredMcpTool {
    server_id: String,
    remote_name: String,
    definition: ToolDefinition,
}

struct ServerEntry {
    spec: McpServerSpec,
    safe_prefix: String,
    state: McpConnectionState,
    tools: Vec<String>,
    error: String,
    client: Option<McpTransportClient>,
}

struct HubInner {
    revision: u64,
    servers: Vec<ServerEntry>,
    tools: HashMap<String, RegisteredMcpTool>,
}

pub struct McpHub {
    proc_registry: Arc<ProcessRegistry>,
    inner: RwLock<HubInner>,
    /// Prevents concurrent connect/retry races on the same hub.
    connect_lock: Mutex<()>,
    secret_values: Vec<String>,
}

impl Default for McpHub {
    fn default() -> Self {
        Self {
            proc_registry: ProcessRegistry::new(),
            inner: RwLock::new(HubInner {
                revision: 0,
                servers: Vec::new(),
                tools: HashMap::new(),
            }),
            connect_lock: Mutex::new(()),
            secret_values: Vec::new(),
        }
    }
}

impl Drop for McpHub {
    fn drop(&mut self) {
        for s in &mut self.secret_values {
            s.zeroize();
        }
        if let Ok(mut inner) = self.inner.write() {
            for entry in &mut inner.servers {
                zeroize_spec_secrets(&mut entry.spec);
            }
        }
    }
}

fn zeroize_spec_secrets(spec: &mut McpServerSpec) {
    match &mut spec.transport {
        Some(mcp_server_spec::Transport::Stdio(cfg)) => {
            for v in cfg.env.values_mut() {
                v.zeroize();
            }
        }
        Some(mcp_server_spec::Transport::Http(cfg)) => {
            for v in cfg.headers.values_mut() {
                v.zeroize();
            }
        }
        None => {}
    }
}

pub fn is_sensitive_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    const MARKERS: &[&str] = &[
        "token",
        "secret",
        "key",
        "password",
        "passwd",
        "pwd",
        "auth",
        "cookie",
        "credential",
        "private",
        "bearer",
        "session",
        "signature",
        "cert",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

fn collect_secret_values(specs: &[McpServerSpec]) -> Vec<String> {
    let mut vals = Vec::new();
    for spec in specs {
        match &spec.transport {
            Some(mcp_server_spec::Transport::Stdio(cfg)) => {
                let explicit: HashSet<&str> =
                    cfg.secret_env_keys.iter().map(String::as_str).collect();
                for (k, v) in &cfg.env {
                    if v.len() >= 6 && (explicit.contains(k.as_str()) || is_sensitive_key(k)) {
                        vals.push(v.clone());
                    }
                }
            }
            Some(mcp_server_spec::Transport::Http(cfg)) => {
                let explicit: HashSet<&str> =
                    cfg.secret_header_keys.iter().map(String::as_str).collect();
                for (k, v) in &cfg.headers {
                    if v.len() >= 6 && (explicit.contains(k.as_str()) || is_sensitive_key(k)) {
                        vals.push(v.clone());
                    }
                }
            }
            None => {}
        }
    }
    vals
}

impl McpHub {
    pub fn from_specs(specs: &[McpServerSpec], proc_registry: &Arc<ProcessRegistry>) -> Self {
        let mut servers = Vec::with_capacity(specs.len());
        let mut seen_prefixes: HashSet<String> = HashSet::new();
        for spec in specs {
            let safe_prefix = sanitize_mcp_ident(&spec.name);
            let canonical_key = safe_prefix.to_ascii_lowercase();
            let (state, error) = if safe_prefix.is_empty() || safe_prefix.chars().all(|c| c == '_')
            {
                (
                    McpConnectionState::Failed,
                    "服务名称为空或无有效前缀字符".to_string(),
                )
            } else if !seen_prefixes.insert(canonical_key) {
                (
                    McpConnectionState::Failed,
                    format!("服务名称规范化前缀 '{safe_prefix}' 与其他服务冲突"),
                )
            } else {
                (McpConnectionState::Disconnected, String::new())
            };
            servers.push(ServerEntry {
                spec: spec.clone(),
                safe_prefix,
                state,
                tools: Vec::new(),
                error,
                client: None,
            });
        }
        Self {
            proc_registry: Arc::clone(proc_registry),
            inner: RwLock::new(HubInner {
                revision: 0,
                servers,
                tools: HashMap::new(),
            }),
            connect_lock: Mutex::new(()),
            secret_values: collect_secret_values(specs),
        }
    }

    pub async fn connect_all(
        specs: &[McpServerSpec],
        proc_registry: &Arc<ProcessRegistry>,
    ) -> (Self, McpDiscovery) {
        let hub = Self::from_specs(specs, proc_registry);
        let server_ids: Vec<String> = {
            let guard = hub.inner.read().unwrap_or_else(|e| e.into_inner());
            guard
                .servers
                .iter()
                .filter(|s| s.state != McpConnectionState::Failed)
                .map(|s| s.spec.id.clone())
                .collect()
        };
        for id in server_ids {
            let _ = hub.connect_server(&id, |_| {}).await;
        }
        let discovery = hub.discovery_snapshot();
        (hub, discovery)
    }

    pub fn is_empty(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .servers
            .is_empty()
    }

    pub fn configured_servers_summary(
        &self,
    ) -> Vec<(String, String, McpConnectionState, usize, String)> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard
            .servers
            .iter()
            .map(|s| {
                (
                    s.spec.id.clone(),
                    s.spec.name.clone(),
                    s.state,
                    s.tools.len(),
                    s.error.clone(),
                )
            })
            .collect()
    }

    pub fn discovery_snapshot(&self) -> McpDiscovery {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        McpDiscovery {
            servers: guard
                .servers
                .iter()
                .map(|s| McpServerStatus {
                    server_id: s.spec.id.clone(),
                    server_name: s.spec.name.clone(),
                    tools: s.tools.clone(),
                    error: s.error.clone(),
                    state: s.state as i32,
                })
                .collect(),
        }
    }

    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        for secret in &self.secret_values {
            if !secret.is_empty() && out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), "[REDACTED]");
            }
        }
        out
    }

    /// Connects or retries a single authorized MCP server by `id`, `name`, or normalized prefix.
    /// Emits `on_state_change(McpDiscovery)` when transitioning to `Connecting`.
    pub async fn connect_server<F>(
        &self,
        query: &str,
        mut on_state_change: F,
    ) -> Result<(String, McpDiscovery), (String, McpDiscovery)>
    where
        F: FnMut(McpDiscovery),
    {
        let _guard = self.connect_lock.lock().await;
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(("MCP 服务名称不能为空".into(), self.discovery_snapshot()));
        }
        let target_norm = sanitize_mcp_ident(trimmed).to_ascii_lowercase();

        // Find matching authorized server.
        let (
            idx,
            spec,
            safe_prefix,
            existing_client,
            existing_tools,
            existing_error,
            existing_state,
        ) = {
            let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
            let found = inner.servers.iter().position(|s| {
                s.spec.id == trimmed
                    || s.spec.name == trimmed
                    || s.spec.name.eq_ignore_ascii_case(trimmed)
                    || (!target_norm.is_empty() && s.safe_prefix.eq_ignore_ascii_case(&target_norm))
            });
            let Some(idx) = found else {
                let allowed: Vec<String> = inner
                    .servers
                    .iter()
                    .map(|s| format!("{} ({})", s.spec.name, s.spec.id))
                    .collect();
                let hint = if allowed.is_empty() {
                    "当前工作区未启用任何 MCP 服务".to_string()
                } else {
                    format!("当前获准的 MCP 服务：{}", allowed.join("、"))
                };
                return Err((
                    format!("MCP 服务 '{trimmed}' 未获准或未在当前工作区配置。{hint}"),
                    self.discovery_snapshot(),
                ));
            };
            let entry = &inner.servers[idx];
            (
                idx,
                entry.spec.clone(),
                entry.safe_prefix.clone(),
                entry.client.clone(),
                entry.tools.clone(),
                entry.error.clone(),
                entry.state,
            )
        };

        // If the server had a permanent name/prefix collision at startup, refuse to overwrite.
        if existing_state == McpConnectionState::Failed
            && existing_error.contains("冲突")
            && (safe_prefix.is_empty()
                || self
                    .inner
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .servers
                    .iter()
                    .enumerate()
                    .any(|(i, s)| i < idx && s.safe_prefix.eq_ignore_ascii_case(&safe_prefix)))
        {
            return Err((existing_error, self.discovery_snapshot()));
        }

        // If already connected and alive, report existing tools without respawning.
        if existing_state == McpConnectionState::Connected {
            let alive = match &existing_client {
                Some(McpTransportClient::Stdio(mu)) => mu.lock().await.is_alive(),
                Some(McpTransportClient::Http(_)) => true,
                None => false,
            };
            if alive {
                let snap = self.discovery_snapshot();
                return Ok((
                    format!(
                        "MCP 服务 '{}' 已连接（{} 个工具：{}）",
                        spec.name,
                        existing_tools.len(),
                        existing_tools.join(", ")
                    ),
                    snap,
                ));
            }
        }

        // Transition to Connecting and drop stale client/tools for this server.
        let connecting_snap = {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let server_id = inner.servers[idx].spec.id.clone();
            inner.tools.retain(|_, t| t.server_id != server_id);
            inner.servers[idx].client = None;
            inner.servers[idx].tools.clear();
            inner.servers[idx].error.clear();
            inner.servers[idx].state = McpConnectionState::Connecting;
            McpDiscovery {
                servers: inner
                    .servers
                    .iter()
                    .map(|s| McpServerStatus {
                        server_id: s.spec.id.clone(),
                        server_name: s.spec.name.clone(),
                        tools: s.tools.clone(),
                        error: s.error.clone(),
                        state: s.state as i32,
                    })
                    .collect(),
            }
        };
        on_state_change(connecting_snap);

        // Perform network / stdio connection outside the RwLock.
        let connect_res = match &spec.transport {
            Some(mcp_server_spec::Transport::Stdio(cfg)) => {
                connect_stdio_server(cfg, &self.proc_registry)
                    .await
                    .map(|(sess, tools)| {
                        (McpTransportClient::Stdio(Arc::new(Mutex::new(sess))), tools)
                    })
                    .map_err(|e| format!("stdio 连接失败：{}", self.sanitize_error(&e)))
            }
            Some(mcp_server_spec::Transport::Http(cfg)) => connect_http_server(cfg)
                .await
                .map(|(sess, tools)| (McpTransportClient::Http(Arc::new(sess)), tools))
                .map_err(|e| format!("HTTP 连接失败：{}", self.sanitize_error(&e))),
            None => Err("缺少连接配置".to_string()),
        };

        match connect_res {
            Ok((client, discovered)) => {
                let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
                let server_id = inner.servers[idx].spec.id.clone();
                let mut entries: HashMap<String, RegisteredMcpTool> = HashMap::new();
                for (remote_name, description, input_schema) in discovered {
                    let name = mcp_tool_name(&safe_prefix, &remote_name);
                    if entries.contains_key(&name) || inner.tools.contains_key(&name) {
                        inner.servers[idx].state = McpConnectionState::Failed;
                        inner.servers[idx].error = format!("工具名称 '{name}' 冲突");
                        drop(client);
                        let err = inner.servers[idx].error.clone();
                        drop(inner);
                        return Err((err, self.discovery_snapshot()));
                    }
                    entries.insert(
                        name.clone(),
                        RegisteredMcpTool {
                            server_id: server_id.clone(),
                            remote_name,
                            definition: ToolDefinition {
                                name,
                                description,
                                input_schema,
                            },
                        },
                    );
                }
                let mut tool_names: Vec<String> = entries.keys().cloned().collect();
                tool_names.sort();
                inner.tools.extend(entries);
                inner.revision += 1;
                inner.servers[idx].client = Some(client);
                inner.servers[idx].tools = tool_names.clone();
                inner.servers[idx].error.clear();
                inner.servers[idx].state = McpConnectionState::Connected;
                let server_name = inner.servers[idx].spec.name.clone();
                drop(inner);
                let snap = self.discovery_snapshot();
                let msg = if tool_names.is_empty() {
                    format!("已连接 MCP 服务 '{server_name}'，但该服务未公开任何工具。")
                } else {
                    format!(
                        "已连接 MCP 服务 '{server_name}'，发现 {} 个工具：{}",
                        tool_names.len(),
                        tool_names.join(", ")
                    )
                };
                Ok((msg, snap))
            }
            Err(err_msg) => {
                let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
                inner.servers[idx].state = McpConnectionState::Failed;
                inner.servers[idx].error = err_msg.clone();
                inner.servers[idx].client = None;
                inner.servers[idx].tools.clear();
                drop(inner);
                Err((err_msg, self.discovery_snapshot()))
            }
        }
    }

    fn sanitize_error(&self, raw: &str) -> String {
        let redacted = self.redact(raw);
        let trimmed = redacted.trim();
        if trimmed.chars().count() > 240 {
            let cut: String = trimmed.chars().take(240).collect();
            format!("{cut}…")
        } else {
            trimmed.to_string()
        }
    }

    pub fn revision(&self) -> u64 {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .revision
    }

    pub fn tool_definitions(&self) -> Vec<ToolDefinition> {
        let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<ToolDefinition> =
            inner.tools.values().map(|t| t.definition.clone()).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .tools
            .contains_key(name)
    }

    /// Calls a registered MCP tool.
    /// - Returns `Err(protocol_error)` for transport / JSON-RPC protocol errors.
    /// - Returns `Ok(McpCallOutcome { is_error: true, .. })` when the tool itself returns `isError: true`.
    pub async fn call_tool(&self, full_name: &str, args: &Value) -> Result<McpCallOutcome, String> {
        let (remote_name, client) = {
            let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = inner.tools.get(full_name) else {
                return Err(format!("unknown MCP tool '{full_name}'"));
            };
            let Some(server) = inner.servers.iter().find(|s| s.spec.id == entry.server_id) else {
                return Err("MCP server not registered".to_string());
            };
            let Some(client) = server.client.clone() else {
                return Err(format!("MCP server '{}' is disconnected", server.spec.name));
            };
            (entry.remote_name.clone(), client)
        };

        let normalized_args = if args.is_object() {
            args.clone()
        } else {
            json!({})
        };
        let params = json!({
            "name": remote_name,
            "arguments": normalized_args,
        });

        let result = match client {
            McpTransportClient::Stdio(mu) => {
                let mut sess = mu.lock().await;
                stdio_rpc(&mut sess, "tools/call", params, MCP_TOOL_CALL_TIMEOUT)
                    .await
                    .map_err(|e| format!("MCP protocol error: {}", self.sanitize_error(&e)))?
            }
            McpTransportClient::Http(http) => {
                http_rpc(&http, "tools/call", params, MCP_TOOL_CALL_TIMEOUT)
                    .await
                    .map_err(|e| format!("MCP protocol error: {}", self.sanitize_error(&e)))?
            }
        };

        let mut outcome = parse_mcp_call_result(&result);
        outcome.content = self.redact(&outcome.content);
        Ok(outcome)
    }
}

pub fn sanitize_mcp_ident(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn mcp_tool_name(safe_srv: &str, remote_name: &str) -> String {
    format!("mcp__{}__{}", safe_srv, sanitize_mcp_ident(remote_name))
}

async fn connect_stdio_server(
    cfg: &harness_proto::harness::v1::StdioMcp,
    proc_registry: &Arc<ProcessRegistry>,
) -> Result<(StdioSession, Vec<(String, String, Value)>), String> {
    if cfg.command.trim().is_empty() {
        return Err("stdio command is empty".into());
    }
    let mut cmd = Command::new(&cfg.command);
    cmd.args(&cfg.args)
        .envs(&cfg.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let pgid = child
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .unwrap_or(0);
    proc_registry.register(pgid);
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "missing stdio mcp stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdio mcp stdout".to_string())?;

    let mut sess = StdioSession {
        child,
        pgid,
        proc_registry: Arc::clone(proc_registry),
        stdin,
        stdout: BufReader::new(stdout),
        next_id: 1,
    };

    let _ = stdio_rpc(
        &mut sess,
        "initialize",
        json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "harnessd", "version": "0.1.0" }
        }),
        MCP_CONNECT_TIMEOUT,
    )
    .await?;

    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized",
    });
    let mut line = notif.to_string();
    line.push('\n');
    sess.stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    sess.stdin.flush().await.map_err(|e| e.to_string())?;

    let mut tools = Vec::new();
    let mut seen_tool_names: HashSet<String> = HashSet::new();
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;
    for _page in 0..MAX_TOOLS_LIST_PAGES {
        let params = match cursor.as_deref() {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let res = stdio_rpc(&mut sess, "tools/list", params, MCP_CONNECT_TIMEOUT).await?;
        let (page_tools, next_cursor) = parse_mcp_tools_page(&res)?;
        for tool in page_tools {
            if seen_tool_names.insert(tool.0.clone()) {
                tools.push(tool);
            }
        }
        match next_cursor {
            Some(next) if !next.is_empty() => {
                if !seen_cursors.insert(next.clone()) {
                    tracing::warn!("stdio MCP tools/list returned duplicate nextCursor '{next}'; stopping pagination");
                    break;
                }
                cursor = Some(next);
            }
            _ => break,
        }
    }

    Ok((sess, tools))
}

async fn stdio_rpc(
    sess: &mut StdioSession,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    let id = sess.next_id;
    sess.next_id += 1;
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    let mut payload = req.to_string();
    payload.push('\n');
    sess.stdin
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    sess.stdin.flush().await.map_err(|e| e.to_string())?;

    let mut line = String::new();
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        line.clear();
        let read_res = tokio::time::timeout_at(deadline, sess.stdout.read_line(&mut line))
            .await
            .map_err(|_| format!("MCP {method} timed out"))?
            .map_err(|e| e.to_string())?;
        if read_res == 0 {
            return Err(format!("MCP server closed stdout during {method}"));
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        // Handle server-initiated JSON-RPC requests (e.g. ping, roots/list) without deadlocking.
        if let (Some(req_id), Some(req_method)) =
            (v.get("id"), v.get("method").and_then(Value::as_str))
        {
            let reply = match req_method {
                "ping" => json!({ "jsonrpc": "2.0", "id": req_id, "result": {} }),
                "roots/list" => {
                    json!({ "jsonrpc": "2.0", "id": req_id, "result": { "roots": [] } })
                }
                _ => json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": { "code": -32601, "message": format!("method not supported: {req_method}") }
                }),
            };
            let mut reply_line = reply.to_string();
            reply_line.push('\n');
            let _ = sess.stdin.write_all(reply_line.as_bytes()).await;
            let _ = sess.stdin.flush().await;
            continue;
        }
        if v.get("id").and_then(Value::as_u64) == Some(id) {
            if let Some(err) = v.get("error") {
                return Err(format_jsonrpc_error(err));
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

async fn connect_http_server(
    cfg: &harness_proto::harness::v1::HttpMcp,
) -> Result<(HttpSession, Vec<(String, String, Value)>), String> {
    if cfg.url.trim().is_empty() {
        return Err("HTTP MCP url is empty".into());
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let sess = HttpSession {
        client,
        url: cfg.url.clone(),
        headers: cfg.headers.clone(),
        session_id: Mutex::new(None),
        next_id: AtomicU64::new(1),
    };

    let _ = http_rpc(
        &sess,
        "initialize",
        json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "harnessd", "version": "0.1.0" }
        }),
        MCP_CONNECT_TIMEOUT,
    )
    .await?;

    // Send notifications/initialized (best-effort; Streamable HTTP servers may return 202/204).
    let _ = http_notify(&sess, "notifications/initialized", MCP_CONNECT_TIMEOUT).await;

    let mut tools = Vec::new();
    let mut seen_tool_names: HashSet<String> = HashSet::new();
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;
    for _page in 0..MAX_TOOLS_LIST_PAGES {
        let params = match cursor.as_deref() {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let res = http_rpc(&sess, "tools/list", params, MCP_CONNECT_TIMEOUT).await?;
        let (page_tools, next_cursor) = parse_mcp_tools_page(&res)?;
        for tool in page_tools {
            if seen_tool_names.insert(tool.0.clone()) {
                tools.push(tool);
            }
        }
        match next_cursor {
            Some(next) if !next.is_empty() => {
                if !seen_cursors.insert(next.clone()) {
                    tracing::warn!("HTTP MCP tools/list returned duplicate nextCursor '{next}'; stopping pagination");
                    break;
                }
                cursor = Some(next);
            }
            _ => break,
        }
    }

    Ok((sess, tools))
}

async fn http_notify(sess: &HttpSession, method: &str, timeout: Duration) -> Result<(), String> {
    let mut req = sess
        .client
        .post(&sess.url)
        .timeout(timeout)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "method": method,
        }));
    if let Some(sid) = sess.session_id.lock().await.as_deref() {
        req = req.header("Mcp-Session-Id", sid);
    }
    for (k, v) in &sess.headers {
        req = req.header(k, v);
    }
    let _ = req.send().await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn http_rpc(
    sess: &HttpSession,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    let id = sess.next_id.fetch_add(1, Ordering::Relaxed);
    let mut req = sess
        .client
        .post(&sess.url)
        .timeout(timeout)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
    if let Some(sid) = sess.session_id.lock().await.as_deref() {
        req = req.header("Mcp-Session-Id", sid);
    }
    for (k, v) in &sess.headers {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if let Some(sid) = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
    {
        if !sid.is_empty() {
            *sess.session_id.lock().await = Some(sid.to_string());
        }
    }
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP MCP returned {status}"));
    }

    let v = if content_type.contains("text/event-stream") {
        parse_sse_jsonrpc(&body, id)?
    } else {
        serde_json::from_str::<Value>(&body).map_err(|e| format!("invalid JSON response: {e}"))?
    };

    if let Some(err) = v.get("error") {
        return Err(format_jsonrpc_error(err));
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn parse_sse_jsonrpc(body: &str, expected_id: u64) -> Result<Value, String> {
    let mut fallback: Option<Value> = None;
    let mut data_lines: Vec<&str> = Vec::new();
    let flush = |lines: &mut Vec<&str>, fallback: &mut Option<Value>| -> Option<Value> {
        if lines.is_empty() {
            return None;
        }
        let joined = lines.join("\n");
        lines.clear();
        let Ok(v) = serde_json::from_str::<Value>(joined.trim()) else {
            return None;
        };
        if v.get("id").and_then(Value::as_u64) == Some(expected_id) {
            return Some(v);
        }
        if v.get("result").is_some() || v.get("error").is_some() {
            *fallback = Some(v);
        }
        None
    };

    for raw_line in body.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            if let Some(matched) = flush(&mut data_lines, &mut fallback) {
                return Ok(matched);
            }
        } else if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.trim_start());
        }
    }
    if let Some(matched) = flush(&mut data_lines, &mut fallback) {
        return Ok(matched);
    }
    fallback.ok_or_else(|| "empty SSE JSON-RPC response".to_string())
}

fn format_jsonrpc_error(err: &Value) -> String {
    let code = err.get("code").and_then(Value::as_i64);
    let msg = err.get("message").and_then(Value::as_str);
    match (code, msg) {
        (Some(c), Some(m)) => format!("JSON-RPC error {c}: {m}"),
        (None, Some(m)) => m.to_string(),
        _ => err.to_string(),
    }
}

fn parse_mcp_tools_page(
    res: &Value,
) -> Result<(Vec<(String, String, Value)>, Option<String>), String> {
    let mut out = Vec::new();
    if let Some(arr) = res.get("tools").and_then(Value::as_array) {
        for item in arr {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                return Err("invalid tool name".into());
            }
            let desc = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let schema = item
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
            out.push((name, desc, schema));
        }
    } else {
        return Err("invalid tools/list response".into());
    }
    let next_cursor = res
        .get("nextCursor")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Ok((out, next_cursor))
}

/// Parses an MCP `tools/call` JSON-RPC result preserving `isError`, text, base64 images,
/// embedded resources, and `structuredContent` / raw JSON fallbacks.
pub fn parse_mcp_call_result(res: &Value) -> McpCallOutcome {
    let is_error = res.get("isError").and_then(Value::as_bool).unwrap_or(false);

    let mut parts: Vec<String> = Vec::new();
    let mut images: Vec<ImageRef> = Vec::new();

    if let Some(arr) = res.get("content").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            match kind {
                "text" => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    }
                }
                "image" => {
                    let mime = item
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("image/png");
                    if let Some(b64) = item.get("data").and_then(Value::as_str) {
                        if let Some(img) = decode_mcp_image(b64, mime, format!("mcp-image-{idx}")) {
                            let dim = if img.width > 0 && img.height > 0 {
                                format!(" {}x{}", img.width, img.height)
                            } else {
                                String::new()
                            };
                            parts.push(format!("[image {}{dim}]", img.mime_type));
                            if !is_error {
                                images.push(img);
                            }
                        } else {
                            parts.push(format!("[image {mime} (invalid or oversized payload)]"));
                        }
                    } else {
                        parts.push(format!("[image {mime}]"));
                    }
                }
                "resource" => {
                    if let Some(resource) = item.get("resource") {
                        let uri = resource.get("uri").and_then(Value::as_str).unwrap_or("");
                        let mime = resource
                            .get("mimeType")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some(text) = resource.get("text").and_then(Value::as_str) {
                            if uri.is_empty() {
                                parts.push(text.to_string());
                            } else {
                                parts.push(format!("[resource {uri}]\n{text}"));
                            }
                        } else if let Some(blob) = resource.get("blob").and_then(Value::as_str) {
                            if mime.starts_with("image/") {
                                if let Some(img) = decode_mcp_image(
                                    blob,
                                    mime,
                                    if uri.is_empty() {
                                        format!("mcp-resource-{idx}")
                                    } else {
                                        uri.to_string()
                                    },
                                ) {
                                    parts.push(format!("[resource {uri} ({mime})]"));
                                    if !is_error {
                                        images.push(img);
                                    }
                                    continue;
                                }
                            }
                            parts.push(format!(
                                "[resource {uri}{}]",
                                if mime.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({mime})")
                                }
                            ));
                        } else {
                            parts.push(format!("[resource {uri}]"));
                        }
                    } else {
                        parts.push(item.to_string());
                    }
                }
                _ => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    } else {
                        parts.push(item.to_string());
                    }
                }
            }
        }
    }

    if parts.is_empty() {
        if let Some(structured) = res.get("structuredContent").filter(|v| !v.is_null()) {
            parts.push(
                serde_json::to_string_pretty(structured).unwrap_or_else(|_| structured.to_string()),
            );
        } else if let Some(obj) = res.as_object() {
            let has_other_fields = obj
                .keys()
                .any(|k| k != "content" && k != "isError" && k != "structuredContent");
            if has_other_fields {
                parts.push(serde_json::to_string_pretty(res).unwrap_or_else(|_| res.to_string()));
            }
        } else if !res.is_null() {
            parts.push(res.to_string());
        }
    }

    let raw_text = if parts.is_empty() {
        "(no content)".to_string()
    } else {
        parts.join("\n")
    };
    let content = if is_error && !raw_text.starts_with("Error:") {
        format!("Error: {raw_text}")
    } else {
        raw_text
    };

    McpCallOutcome {
        content,
        is_error,
        images: if is_error { Vec::new() } else { images },
    }
}

fn decode_mcp_image(b64: &str, mime: &str, filename: String) -> Option<ImageRef> {
    let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .ok()?;
    if decoded.is_empty() || decoded.len() > MAX_MCP_IMAGE_BYTES {
        return None;
    }
    if let Ok(normalized) = crate::images::ingest_image_bytes(&decoded, filename.clone()) {
        return Some(normalized);
    }
    // Fallback for synthetic/minimal test payloads or unknown raster formats within size limit.
    let (width, height) = crate::images::sniff_dimensions(&decoded)
        .map(|(w, h)| (w as i32, h as i32))
        .unwrap_or((0, 0));
    Some(ImageRef {
        artifact_id: String::new(),
        mime_type: mime.to_string(),
        download_url: String::new(),
        inline_bytes: decoded,
        width,
        height,
        filename,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use harness_proto::harness::v1::{HttpMcp, StdioMcp};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parse_mcp_call_result_handles_is_error_images_resources_and_structured_fallback() {
        // 1. isError = true preserved and suppresses images
        let err_res = json!({
            "isError": true,
            "content": [
                { "type": "text", "text": "tool failed: invalid query" }
            ]
        });
        let out = parse_mcp_call_result(&err_res);
        assert!(out.is_error);
        assert!(out.content.contains("tool failed: invalid query"));
        assert!(out.images.is_empty());

        // 2. Rich text + PNG image + embedded resource
        // Minimal 1x1 PNG header + bytes
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        let rich_res = json!({
            "content": [
                { "type": "text", "text": "screenshot captured" },
                { "type": "image", "mimeType": "image/png", "data": png_b64 },
                { "type": "resource", "resource": { "uri": "file:///doc.txt", "text": "embedded body" } }
            ]
        });
        let out = parse_mcp_call_result(&rich_res);
        assert!(!out.is_error);
        assert!(out.content.contains("screenshot captured"));
        assert!(out.content.contains("[image image/png 1x1]"));
        assert!(out
            .content
            .contains("[resource file:///doc.txt]\nembedded body"));
        assert_eq!(out.images.len(), 1);
        assert_eq!(out.images[0].mime_type, "image/png");
        assert_eq!(out.images[0].width, 1);
        assert_eq!(out.images[0].height, 1);

        // 3. structuredContent fallback
        let structured = json!({
            "content": [],
            "structuredContent": { "status": "ok", "count": 42 }
        });
        let out = parse_mcp_call_result(&structured);
        assert!(!out.is_error);
        assert!(out.content.contains("\"count\": 42"));

        // 4. Empty content fallback
        let empty = json!({ "content": [] });
        let out = parse_mcp_call_result(&empty);
        assert!(!out.is_error);
        assert_eq!(out.content, "(no content)");
    }

    #[tokio::test]
    async fn http_mcp_paginates_handles_duplicate_cursor_and_is_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            let mut list_calls = 0usize;
            for _ in 0..8 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
                let req: Value = serde_json::from_str(body).unwrap_or(json!({}));
                let method = req["method"].as_str().unwrap_or("");
                let id = req.get("id").cloned();

                let resp_body = match method {
                    "initialize" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {} }
                    })
                    .to_string(),
                    "notifications/initialized" => {
                        let _ = sock
                            .write_all(b"HTTP/1.1 202 Accepted\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        continue;
                    }
                    "tools/list" => {
                        list_calls += 1;
                        let cursor = req["params"].get("cursor").and_then(Value::as_str);
                        let result = match cursor {
                            None => json!({
                                "tools": [{ "name": "page_one_tool", "inputSchema": { "type": "object" } }],
                                "nextCursor": "c2"
                            }),
                            Some("c2") => json!({
                                "tools": [{ "name": "page_two_tool", "inputSchema": { "type": "object" } }],
                                // Duplicate cursor intentionally returned to verify loop guard!
                                "nextCursor": "c2"
                            }),
                            _ => json!({ "tools": [] }),
                        };
                        json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
                    }
                    "tools/call" => {
                        let name = req["params"]["name"].as_str().unwrap_or("");
                        if name == "page_one_tool" {
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "isError": true,
                                    "content": [{ "type": "text", "text": "bad input from tool" }]
                                }
                            })
                            .to_string()
                        } else {
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": { "code": -32602, "message": "protocol failure" }
                            })
                            .to_string()
                        }
                    }
                    _ => json!({ "jsonrpc": "2.0", "id": id, "result": {} }).to_string(),
                };
                let http_resp = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = sock.write_all(http_resp.as_bytes()).await;
            }
            list_calls
        });

        let spec = McpServerSpec {
            id: "srv1".into(),
            name: "demo-http".into(),
            transport: Some(mcp_server_spec::Transport::Http(HttpMcp {
                url: format!("http://{addr}/mcp"),
                headers: HashMap::from([(
                    "Authorization".into(),
                    "Bearer super-secret-token-123".into(),
                )]),
                secret_header_keys: vec!["Authorization".into()],
            })),
            enabled_by_default: true,
        };

        let reg = ProcessRegistry::new();
        let (hub, discovery) = McpHub::connect_all(&[spec], &reg).await;
        assert_eq!(discovery.servers.len(), 1);
        assert_eq!(
            discovery.servers[0].state,
            McpConnectionState::Connected as i32,
            "unexpected HTTP MCP connect error: {}",
            discovery.servers[0].error
        );
        assert_eq!(
            discovery.servers[0].tools,
            vec![
                "mcp__demo-http__page_one_tool",
                "mcp__demo-http__page_two_tool"
            ]
        );

        // Tool error (isError=true)
        let tool_err = hub
            .call_tool("mcp__demo-http__page_one_tool", &json!({}))
            .await
            .unwrap();
        assert!(tool_err.is_error);
        assert!(tool_err.content.contains("bad input from tool"));

        // Protocol error (JSON-RPC error)
        let proto_err = hub
            .call_tool("mcp__demo-http__page_two_tool", &json!({}))
            .await
            .unwrap_err();
        assert!(proto_err.contains("MCP protocol error"));
        assert!(proto_err.contains("protocol failure"));

        // Secret redaction
        assert_eq!(
            hub.redact("leaked Bearer super-secret-token-123 here"),
            "leaked [REDACTED] here"
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn stdio_mcp_paginates_retries_on_demand_and_blocks_unauthorized() {
        let script = r#"
import json, os, sys
flag = sys.argv[1]
if not os.path.exists(flag):
    sys.exit(1)
for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg:
        continue
    m = msg["method"]
    if m == "initialize":
        res = {"protocolVersion": "2025-06-18", "capabilities": {}}
    elif m == "tools/list":
        cur = msg.get("params", {}).get("cursor")
        if not cur:
            res = {"tools": [{"name": "t1", "inputSchema": {"type": "object"}}], "nextCursor": "p2"}
        elif cur == "p2":
            res = {"tools": [{"name": "t2", "inputSchema": {"type": "object"}}], "nextCursor": "p2"}
        else:
            res = {"tools": []}
    elif m == "tools/call":
        res = {"content": [{"type": "text", "text": "ok:" + msg["params"]["name"]}]}
    else:
        res = {}
    print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": res}), flush=True)
"#;
        let tmp = tempfile::tempdir().unwrap();
        let flag = tmp.path().join("ready");
        let spec = McpServerSpec {
            id: "s-stdio".into(),
            name: "my stdio".into(),
            transport: Some(mcp_server_spec::Transport::Stdio(StdioMcp {
                command: "python3".into(),
                args: vec!["-c".into(), script.into(), flag.to_string_lossy().into()],
                env: HashMap::new(),
                secret_env_keys: Vec::new(),
            })),
            enabled_by_default: true,
        };
        let collision = McpServerSpec {
            id: "s-dup".into(),
            name: "my_stdio".into(), // normalizes to identical prefix `my_stdio`
            transport: spec.transport.clone(),
            enabled_by_default: true,
        };

        let reg = ProcessRegistry::new();
        // Initial connect fails because flag file doesn't exist yet; collision fails permanently.
        let (hub, disc) = McpHub::connect_all(&[spec, collision], &reg).await;
        assert_eq!(disc.servers[0].state, McpConnectionState::Failed as i32);
        assert_eq!(disc.servers[1].state, McpConnectionState::Failed as i32);
        assert!(disc.servers[1].error.contains("冲突"));

        // Unauthorized server is rejected
        let unauth = hub.connect_server("not-allowed", |_| {}).await;
        assert!(unauth.is_err());

        // Create flag file and connect on-demand via connect_server
        std::fs::write(&flag, "ok").unwrap();
        let mut saw_connecting = false;
        let (msg, snap) = hub
            .connect_server("my stdio", |s| {
                if s.servers[0].state == McpConnectionState::Connecting as i32 {
                    saw_connecting = true;
                }
            })
            .await
            .unwrap();
        assert!(saw_connecting);
        assert!(msg.contains("发现 2 个工具"));
        assert_eq!(snap.servers[0].state, McpConnectionState::Connected as i32);
        assert_eq!(
            snap.servers[0].tools,
            vec!["mcp__my_stdio__t1", "mcp__my_stdio__t2"]
        );

        let call_res = hub
            .call_tool("mcp__my_stdio__t2", &json!({}))
            .await
            .unwrap();
        assert!(!call_res.is_error);
        assert_eq!(call_res.content, "ok:t2");
    }
}
