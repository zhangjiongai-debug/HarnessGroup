use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use harness_llm::ToolDefinition;
use harness_proto::harness::v1::{mcp_server_spec, McpDiscovery, McpServerSpec, McpServerStatus};
use harness_sandbox::ProcessRegistry;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

enum McpTransportClient {
    Stdio(Box<Mutex<StdioSession>>),
    Http {
        client: reqwest::Client,
        url: String,
        headers: HashMap<String, String>,
        next_id: AtomicU64,
    },
}

struct StdioSession {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

#[derive(Clone)]
struct RegisteredMcpTool {
    server_idx: usize,
    remote_name: String,
    definition: ToolDefinition,
}

#[derive(Default)]
pub struct McpHub {
    clients: Vec<McpTransportClient>,
    tools: HashMap<String, RegisteredMcpTool>,
}

impl McpHub {
    pub async fn connect_all(
        specs: &[McpServerSpec],
        proc_registry: &Arc<ProcessRegistry>,
    ) -> (Self, McpDiscovery) {
        let mut hub = Self::default();
        let mut discovery = McpDiscovery::default();
        let mut names = std::collections::HashSet::new();
        for spec in specs {
            let safe_srv = sanitize_mcp_ident(&spec.name);
            let result = if safe_srv.is_empty() || !names.insert(safe_srv.clone()) {
                Err("服务名称为空或与其他服务冲突")
            } else {
                hub.connect_one(spec, &safe_srv, proc_registry).await
            };
            let mut status = McpServerStatus {
                server_id: spec.id.clone(),
                ..Default::default()
            };
            match result {
                Ok(tools) => status.tools = tools,
                Err(reason) => status.error = reason.into(),
            }
            discovery.servers.push(status);
        }
        (hub, discovery)
    }

    async fn connect_one(
        &mut self,
        spec: &McpServerSpec,
        safe_srv: &str,
        registry: &Arc<ProcessRegistry>,
    ) -> Result<Vec<String>, &'static str> {
        // Transport errors may include credentials, request URLs or untrusted server text.
        let (client, discovered) = match &spec.transport {
            Some(mcp_server_spec::Transport::Stdio(cfg)) => {
                let (session, tools) = connect_stdio_server(cfg, registry)
                    .await
                    .map_err(|_| "stdio 启动、握手或工具发现失败")?;
                (
                    McpTransportClient::Stdio(Box::new(Mutex::new(session))),
                    tools,
                )
            }
            Some(mcp_server_spec::Transport::Http(cfg)) => {
                let (client, tools) = connect_http_server(cfg)
                    .await
                    .map_err(|_| "HTTP 连接、握手或工具发现失败")?;
                (
                    McpTransportClient::Http {
                        client,
                        url: cfg.url.clone(),
                        headers: cfg.headers.clone(),
                        next_id: AtomicU64::new(10),
                    },
                    tools,
                )
            }
            None => return Err("缺少连接配置"),
        };
        let mut entries = HashMap::new();
        for (remote_name, description, input_schema) in discovered {
            let name = format!("mcp__{}__{}", safe_srv, sanitize_mcp_ident(&remote_name));
            if entries.contains_key(&name) || self.tools.contains_key(&name) {
                return Err("工具名称冲突");
            }
            entries.insert(
                name.clone(),
                RegisteredMcpTool {
                    server_idx: self.clients.len(),
                    remote_name,
                    definition: ToolDefinition {
                        name,
                        description,
                        input_schema,
                    },
                },
            );
        }
        let mut names: Vec<_> = entries.keys().cloned().collect();
        names.sort();
        self.clients.push(client);
        self.tools.extend(entries);
        Ok(names)
    }

    pub fn tool_definitions(&self) -> Vec<ToolDefinition> {
        let mut list: Vec<ToolDefinition> =
            self.tools.values().map(|t| t.definition.clone()).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    pub async fn call_tool(&self, full_name: &str, args: &Value) -> Result<String, String> {
        let Some(entry) = self.tools.get(full_name) else {
            return Err(format!("unknown MCP tool '{full_name}'"));
        };
        let Some(client) = self.clients.get(entry.server_idx) else {
            return Err("MCP server disconnected".to_string());
        };
        let params = json!({
            "name": entry.remote_name,
            "arguments": args,
        });
        let result = match client {
            McpTransportClient::Stdio(mu) => {
                let mut sess = mu.lock().await;
                stdio_rpc(&mut sess, "tools/call", params).await?
            }
            McpTransportClient::Http {
                client,
                url,
                headers,
                next_id,
            } => {
                let id = next_id.fetch_add(1, Ordering::Relaxed);
                http_rpc(client, url, headers, id, "tools/call", params).await?
            }
        };
        Ok(extract_mcp_text(&result))
    }
}

fn sanitize_mcp_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

async fn connect_stdio_server(
    cfg: &harness_proto::harness::v1::StdioMcp,
    proc_registry: &Arc<ProcessRegistry>,
) -> Result<(StdioSession, Vec<(String, String, Value)>), String> {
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
    if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) {
        proc_registry.register(pid);
    }
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "missing stdio mcp stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdio mcp stdout".to_string())?;

    let mut sess = StdioSession {
        _child: child,
        stdin,
        stdout: BufReader::new(stdout),
        next_id: 1,
    };

    let _ = stdio_rpc(
        &mut sess,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "harnessd", "version": "0.1.0" }
        }),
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

    let tools_res = stdio_rpc(&mut sess, "tools/list", json!({})).await?;
    Ok((sess, parse_mcp_tools(&tools_res)?))
}

async fn stdio_rpc(sess: &mut StdioSession, method: &str, params: Value) -> Result<Value, String> {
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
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
        if v.get("id").and_then(Value::as_u64) == Some(id) {
            if let Some(err) = v.get("error") {
                return Err(err.to_string());
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

async fn connect_http_server(
    cfg: &harness_proto::harness::v1::HttpMcp,
) -> Result<(reqwest::Client, Vec<(String, String, Value)>), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let _ = http_rpc(
        &client,
        &cfg.url,
        &cfg.headers,
        1,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "harnessd", "version": "0.1.0" }
        }),
    )
    .await?;

    let tools_res = http_rpc(&client, &cfg.url, &cfg.headers, 2, "tools/list", json!({})).await?;
    Ok((client, parse_mcp_tools(&tools_res)?))
}

async fn http_rpc(
    client: &reqwest::Client,
    url: &str,
    headers: &HashMap<String, String>,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP MCP returned {}", resp.status()));
    }
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(err) = v.get("error") {
        return Err(err.to_string());
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn parse_mcp_tools(res: &Value) -> Result<Vec<(String, String, Value)>, String> {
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
    Ok(out)
}

fn extract_mcp_text(res: &Value) -> String {
    if let Some(arr) = res.get("content").and_then(Value::as_array) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|c| c.get("text").and_then(Value::as_str).map(ToOwned::to_owned))
            .collect();
        if !parts.is_empty() {
            return parts.join("\n");
        }
    }
    res.to_string()
}
