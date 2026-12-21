use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use harness_proto::harness::v1::{
    ActivityCategory, ExecutionPolicy, HookStage, RunEvent, ShellHookSpec,
};
use regex::Regex;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::EventSequencer;

const MAX_HOOK_IO_BYTES: usize = 200_000;
const MAX_STOP_STREAK: u32 = 3;
const DEFAULT_HOOK_TIMEOUT_SEC: u64 = 30;
const MAX_HOOK_TIMEOUT_SEC: u64 = 600;

#[derive(Debug, Clone, Default)]
pub struct HookDecision {
    pub block: Option<String>,
    pub updated_input: Option<Value>,
    pub updated_output: Option<String>,
    pub additional_context: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone)]
pub enum PreToolHookOutcome {
    Block(String),
    Allow {
        input: Value,
        input_modified: bool,
        additional_context: Vec<String>,
    },
}

pub struct ShellHookRunner {
    hooks: Vec<ShellHookSpec>,
    workspace: PathBuf,
    stop_streak: Mutex<HashMap<String, u32>>,
}

impl ShellHookRunner {
    pub fn new(policy: &ExecutionPolicy, workspace: &Path, chat_only: bool) -> Self {
        let hooks = if chat_only || policy.hooks_disabled {
            Vec::new()
        } else {
            policy
                .hooks
                .iter()
                .filter(|h| !h.disabled && !h.command.trim().is_empty())
                .cloned()
                .collect()
        };
        Self {
            hooks,
            workspace: workspace.to_path_buf(),
            stop_streak: Mutex::new(HashMap::new()),
        }
    }

    pub fn has_tool_hooks(&self, tool_name: &str) -> bool {
        self.hooks.iter().any(|h| {
            (h.stage == HookStage::PreToolUse as i32 || h.stage == HookStage::PostToolUse as i32)
                && matches_tool(&h.matcher, tool_name)
        })
    }

    fn matching_hooks(&self, stage: HookStage, tool: Option<&str>) -> Vec<&ShellHookSpec> {
        let stage_i32 = stage as i32;
        self.hooks
            .iter()
            .filter(|h| {
                h.stage == stage_i32
                    && match tool {
                        None => true,
                        Some(t) => matches_tool(&h.matcher, t),
                    }
            })
            .collect()
    }

    pub async fn run_user_prompt_submit<S: Fn(RunEvent) + Send + Sync>(
        &self,
        prompt: &str,
        agent: &str,
        seq: &EventSequencer<S>,
    ) -> Result<Option<String>, String> {
        let specs = self.matching_hooks(HookStage::UserPromptSubmit, None);
        if specs.is_empty() {
            return Ok(None);
        }
        let mut contexts = Vec::new();
        for spec in specs {
            let payload = json!({
                "hook_event_name": "UserPromptSubmit",
                "agent": agent,
                "cwd": self.workspace.to_string_lossy(),
                "prompt": prompt,
            });
            let dec = self
                .exec_one(
                    spec,
                    "UserPromptSubmit",
                    "",
                    agent,
                    &self.workspace,
                    &payload,
                    seq,
                )
                .await;
            if let Some(reason) = dec.block {
                return Err(reason);
            }
            if let Some(ctx) = dec.additional_context {
                if !ctx.trim().is_empty() {
                    contexts.push(ctx);
                }
            }
        }
        if contexts.is_empty() {
            Ok(None)
        } else {
            Ok(Some(contexts.join("\n")))
        }
    }

    pub async fn run_pre_tool_use<S: Fn(RunEvent) + Send + Sync>(
        &self,
        tool_name: &str,
        tool_use_id: &str,
        initial_input: Value,
        agent: &str,
        cwd: &Path,
        seq: &EventSequencer<S>,
    ) -> PreToolHookOutcome {
        let specs = self.matching_hooks(HookStage::PreToolUse, Some(tool_name));
        if specs.is_empty() {
            return PreToolHookOutcome::Allow {
                input: initial_input,
                input_modified: false,
                additional_context: Vec::new(),
            };
        }
        let mut current = initial_input;
        let mut modified = false;
        let mut contexts = Vec::new();
        for spec in specs {
            let payload = json!({
                "hook_event_name": "PreToolUse",
                "agent": agent,
                "cwd": cwd.to_string_lossy(),
                "tool_name": tool_name,
                "tool_input": current,
                "tool_use_id": tool_use_id,
            });
            let dec = self
                .exec_one(spec, "PreToolUse", tool_name, agent, cwd, &payload, seq)
                .await;
            if let Some(reason) = dec.block {
                return PreToolHookOutcome::Block(reason);
            }
            if let Some(updated) = dec.updated_input {
                if updated.is_object() {
                    current = updated;
                    modified = true;
                }
            }
            if let Some(ctx) = dec.additional_context {
                if !ctx.trim().is_empty() {
                    contexts.push(ctx);
                }
            }
        }
        PreToolHookOutcome::Allow {
            input: current,
            input_modified: modified,
            additional_context: contexts,
        }
    }

    pub async fn run_post_tool_use<S: Fn(RunEvent) + Send + Sync>(
        &self,
        tool_name: &str,
        tool_use_id: &str,
        effective_input: &Value,
        initial_output: String,
        agent: &str,
        cwd: &Path,
        seq: &EventSequencer<S>,
    ) -> String {
        let specs = self.matching_hooks(HookStage::PostToolUse, Some(tool_name));
        if specs.is_empty() {
            return initial_output;
        }
        let mut current = initial_output;
        for spec in specs {
            let capped_output: String = current.chars().take(MAX_HOOK_IO_BYTES).collect();
            let payload = json!({
                "hook_event_name": "PostToolUse",
                "agent": agent,
                "cwd": cwd.to_string_lossy(),
                "tool_name": tool_name,
                "tool_input": effective_input,
                "tool_output": capped_output,
                "tool_use_id": tool_use_id,
            });
            let dec = self
                .exec_one(spec, "PostToolUse", tool_name, agent, cwd, &payload, seq)
                .await;
            if let Some(updated) = dec.updated_output {
                current = updated;
            }
            if let Some(reason) = dec.block {
                // PostToolUse runs after the tool already executed; never claim the action was undone.
                current.push_str(&format!(
                    "\n[钩子反馈] {reason}（注：工具操作已执行，不会被撤销）"
                ));
            }
            if let Some(ctx) = dec.additional_context {
                if !ctx.trim().is_empty() {
                    current.push_str(&format!("\n[钩子] {ctx}"));
                }
            }
        }
        current
    }

    pub async fn run_stop<S: Fn(RunEvent) + Send + Sync>(
        &self,
        last_assistant_message: &str,
        agent: &str,
        seq: &EventSequencer<S>,
    ) -> Option<String> {
        let specs = self.matching_hooks(HookStage::Stop, None);
        if specs.is_empty() {
            return None;
        }
        let streak = {
            let map = self.stop_streak.lock().unwrap_or_else(|e| e.into_inner());
            map.get(agent).copied().unwrap_or(0)
        };
        if streak >= MAX_STOP_STREAK {
            let mut map = self.stop_streak.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(agent.to_string(), 0);
            seq.emit_activity(
                ActivityCategory::Hook,
                "钩子",
                format!("Stop 钩子连续要求继续 {MAX_STOP_STREAK} 次，已放行"),
                "",
            );
            return None;
        }
        let msg_slice: String = last_assistant_message.chars().take(20_000).collect();
        for spec in specs {
            let payload = json!({
                "hook_event_name": "Stop",
                "agent": agent,
                "cwd": self.workspace.to_string_lossy(),
                "stop_hook_active": streak > 0,
                "last_assistant_message": msg_slice,
            });
            let dec = self
                .exec_one(spec, "Stop", "", agent, &self.workspace, &payload, seq)
                .await;
            if let Some(reason) = dec.block {
                let mut map = self.stop_streak.lock().unwrap_or_else(|e| e.into_inner());
                map.insert(agent.to_string(), streak + 1);
                return Some(reason);
            }
        }
        let mut map = self.stop_streak.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(agent.to_string(), 0);
        None
    }

    #[allow(clippy::too_many_arguments)]
    async fn exec_one<S: Fn(RunEvent) + Send + Sync>(
        &self,
        spec: &ShellHookSpec,
        event_name: &str,
        tool_name: &str,
        agent: &str,
        cwd: &Path,
        payload: &Value,
        seq: &EventSequencer<S>,
    ) -> HookDecision {
        let started = Instant::now();
        let timeout_sec = if spec.timeout_sec <= 0 {
            DEFAULT_HOOK_TIMEOUT_SEC
        } else {
            (spec.timeout_sec as u64).clamp(1, MAX_HOOK_TIMEOUT_SEC)
        };
        let stdin_bytes = serde_json::to_vec(payload).unwrap_or_default();
        let (exit_code, timed_out, stdout, stderr) = run_hook_process(
            &spec.command,
            event_name,
            tool_name,
            agent,
            &self.workspace,
            cwd,
            &stdin_bytes,
            Duration::from_secs(timeout_sec),
        )
        .await;
        let dec = interpret_hook_result(exit_code, timed_out, &stdout, &stderr);
        let elapsed_ms = started.elapsed().as_millis();
        let label = if spec.name.trim().is_empty() {
            if tool_name.is_empty() {
                event_name.to_string()
            } else {
                format!("{event_name}({tool_name})")
            }
        } else {
            format!("{} / {event_name}", spec.name.trim())
        };
        let summary = if let Some(ref b) = dec.block {
            format!("钩子 {label} 触发阻止（{elapsed_ms}ms）：{}", clip_str(b, 120))
        } else if let Some(ref w) = dec.warning {
            format!("钩子 {label} 异常忽略（{elapsed_ms}ms）：{w}")
        } else if dec.updated_input.is_some() {
            format!("钩子 {label} 改写了工具参数（{elapsed_ms}ms）")
        } else if dec.updated_output.is_some() {
            format!("钩子 {label} 改写了工具输出（{elapsed_ms}ms）")
        } else if dec.additional_context.is_some() {
            format!("钩子 {label} 补充了上下文（{elapsed_ms}ms）")
        } else {
            format!("钩子 {label} 放行（{elapsed_ms}ms）")
        };
        seq.emit_activity(
            ActivityCategory::Hook,
            "钩子",
            summary,
            clip_str(&spec.command, 200),
        );
        dec
    }
}

pub fn matches_tool(matcher: &str, tool_name: &str) -> bool {
    let trimmed = matcher.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return true;
    }
    let pattern = format!("^(?:{trimmed})$");
    Regex::new(&pattern)
        .map(|re| re.is_match(tool_name))
        .unwrap_or(false)
}

pub fn interpret_hook_result(
    exit_code: i32,
    timed_out: bool,
    stdout: &str,
    stderr: &str,
) -> HookDecision {
    if timed_out {
        return HookDecision {
            warning: Some("超时".to_string()),
            ..Default::default()
        };
    }
    if exit_code == 2 {
        let err_trim = stderr.trim();
        let out_trim = stdout.trim();
        let reason = if !err_trim.is_empty() {
            clip_str(err_trim, 500)
        } else if !out_trim.is_empty() {
            clip_str(out_trim, 500)
        } else {
            "钩子返回退出码 2".to_string()
        };
        return HookDecision {
            block: Some(reason),
            ..Default::default()
        };
    }
    if exit_code != 0 {
        let err_trim = stderr.trim();
        let note = if err_trim.is_empty() {
            format!("退出码 {exit_code}")
        } else {
            format!("退出码 {exit_code}: {}", clip_str(err_trim, 200))
        };
        return HookDecision {
            warning: Some(note),
            ..Default::default()
        };
    }
    let out_trim = stdout.trim();
    if out_trim.is_empty() {
        return HookDecision::default();
    }
    if out_trim.starts_with('{') {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(out_trim) {
            let mut dec = HookDecision::default();
            if obj.get("decision").and_then(Value::as_str) == Some("block") {
                let reason = obj
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("钩子要求阻止")
                    .to_string();
                dec.block = Some(reason);
            }
            if let Some(updated_input) = obj.get("updatedInput") {
                if updated_input.is_object() {
                    dec.updated_input = Some(updated_input.clone());
                }
            }
            if let Some(updated_output) = obj.get("updatedOutput").and_then(Value::as_str) {
                dec.updated_output = Some(updated_output.to_string());
            }
            if let Some(ctx) = obj.get("additionalContext").and_then(Value::as_str) {
                if !ctx.trim().is_empty() {
                    dec.additional_context = Some(ctx.to_string());
                }
            }
            return dec;
        }
    }
    HookDecision {
        additional_context: Some(clip_str(out_trim, 20_000)),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_hook_process(
    command: &str,
    event_name: &str,
    tool_name: &str,
    agent: &str,
    workspace: &Path,
    cwd: &Path,
    stdin_bytes: &[u8],
    timeout: Duration,
) -> (i32, bool, String, String) {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(command)
        .current_dir(cwd)
        .env("HARNESS_HOOK_EVENT", event_name)
        .env("AGENT_STUDIO_EVENT", event_name)
        .env("HARNESS_HOOK_TOOL", tool_name)
        .env("AGENT_STUDIO_TOOL", tool_name)
        .env("HARNESS_HOOK_AGENT", agent)
        .env("AGENT_STUDIO_AGENT", agent)
        .env("HARNESS_WORKSPACE", workspace)
        .env("AGENT_STUDIO_WORKSPACE", workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let Ok(mut child) = cmd.spawn() else {
        return (-1, false, String::new(), "failed to spawn /bin/sh".to_string());
    };

    if let Some(mut stdin) = child.stdin.take() {
        let bytes = stdin_bytes.to_vec();
        tokio::spawn(async move {
            let _ = stdin.write_all(&bytes).await;
            let _ = stdin.shutdown().await;
        });
    }

    let stdout_handle = child.stdout.take().map(|mut out| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = (&mut out)
                .take(MAX_HOOK_IO_BYTES as u64)
                .read_to_end(&mut buf)
                .await;
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let stderr_handle = child.stderr.take().map(|mut err| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = (&mut err)
                .take(MAX_HOOK_IO_BYTES as u64)
                .read_to_end(&mut buf)
                .await;
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let wait_res = tokio::time::timeout(timeout, child.wait()).await;
    match wait_res {
        Ok(Ok(status)) => {
            let stdout = match stdout_handle {
                Some(h) => h.await.unwrap_or_default(),
                None => String::new(),
            };
            let stderr = match stderr_handle {
                Some(h) => h.await.unwrap_or_default(),
                None => String::new(),
            };
            (status.code().unwrap_or(-1), false, stdout, stderr)
        }
        Ok(Err(e)) => (-1, false, String::new(), e.to_string()),
        Err(_) => {
            let _ = child.kill().await;
            (-1, true, String::new(), "hook timed out".to_string())
        }
    }
}

fn clip_str(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matcher_handles_empty_wildcard_and_regex() {
        assert!(matches_tool("", "bash"));
        assert!(matches_tool("*", "read_file"));
        assert!(matches_tool("bash|write_file", "bash"));
        assert!(matches_tool("bash|write_file", "write_file"));
        assert!(!matches_tool("bash|write_file", "read_file"));
        assert!(!matches_tool("bash", "bash_extra"));
    }

    #[test]
    fn interpret_handles_exit_codes_and_json_fields() {
        let d2 = interpret_hook_result(2, false, "", "blocked by policy");
        assert_eq!(d2.block.as_deref(), Some("blocked by policy"));

        let d_block = interpret_hook_result(
            0,
            false,
            r#"{"decision":"block","reason":"nope"}"#,
            "",
        );
        assert_eq!(d_block.block.as_deref(), Some("nope"));

        let d_rewrite = interpret_hook_result(
            0,
            false,
            r#"{"updatedInput":{"path":"safe.txt"},"additionalContext":"checked"}"#,
            "",
        );
        assert_eq!(
            d_rewrite.updated_input,
            Some(json!({"path": "safe.txt"}))
        );
        assert_eq!(d_rewrite.additional_context.as_deref(), Some("checked"));

        let d_out = interpret_hook_result(
            0,
            false,
            r#"{"updatedOutput":"redacted","additionalContext":"audit ok"}"#,
            "",
        );
        assert_eq!(d_out.updated_output.as_deref(), Some("redacted"));
        assert_eq!(d_out.additional_context.as_deref(), Some("audit ok"));

        let d_plain = interpret_hook_result(0, false, "plain context note", "");
        assert_eq!(
            d_plain.additional_context.as_deref(),
            Some("plain context note")
        );

        let d_timeout = interpret_hook_result(-1, true, "", "");
        assert!(d_timeout.block.is_none());
        assert_eq!(d_timeout.warning.as_deref(), Some("超时"));
    }

    #[tokio::test]
    async fn stop_hook_respects_three_time_cap() {
        let dir = tempfile::tempdir().unwrap();
        let policy = ExecutionPolicy {
            hooks: vec![ShellHookSpec {
                stage: HookStage::Stop as i32,
                matcher: String::new(),
                command: "echo 'keep going' >&2; exit 2".to_string(),
                timeout_sec: 5,
                disabled: false,
                name: "always-continue".to_string(),
            }],
            ..Default::default()
        };
        let runner = ShellHookRunner::new(&policy, dir.path(), false);
        let seq = EventSequencer::new("run-1".into(), "sess-1".into(), |_| {});
        assert!(runner.run_stop("done 1", "lead", &seq).await.is_some());
        assert!(runner.run_stop("done 2", "lead", &seq).await.is_some());
        assert!(runner.run_stop("done 3", "lead", &seq).await.is_some());
        // 4th call hits the 3-time cap and allows stopping
        assert!(runner.run_stop("done 4", "lead", &seq).await.is_none());
    }
}
