pub mod workspace;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dashmap::DashMap;
use harness_llm::{
    detect_leaked_tool_markup, LlmClient, LlmError, LlmRequest, LlmStreamDelta,
};
use harness_proto::harness::v1::{
    content_block, run_event, stream_delta, ChatMessage, ContentBlock, ExecutionPolicy,
    FileChangeDiff, InterruptDecision, InterruptKind, InterruptRequest, InterruptResolution,
    MemoryItem, ModelEndpoint, PermissionMode, RunCompleted, RunEvent, RunFailed,
    RunStatus, RunStatusChanged, SandboxPolicy, SkillBundle, StreamDelta, TaskCommitBundle,
    TaskDispatchBundle, TodosUpdated, TokenUsage, ToolInputDelta, ToolResult, ToolStartDelta,
    ToolUse, UsageCategory, UsageRecord,
};
use harness_sandbox::ProcessRegistry;
use harness_tools::mcp::McpHub;
use harness_tools::permissions::{evaluate_permission, PermissionOutcome};
use harness_tools::ToolSuite;
use serde_json::Value;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::workspace::PreparedWorkspace;

/// Bridges asynchronous human approval resolutions from either the remote Control Plane tunnel
/// or the local daemon RPC server into suspended Run executions.
#[derive(Default, Clone)]
pub struct InterruptBridge {
    waiters: Arc<DashMap<String, oneshot::Sender<InterruptResolution>>>,
}

impl InterruptBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, interrupt_id: String) -> oneshot::Receiver<InterruptResolution> {
        let (tx, rx) = oneshot::channel();
        self.waiters.insert(interrupt_id, tx);
        rx
    }

    pub fn resolve(&self, resolution: InterruptResolution) -> bool {
        if let Some((_, tx)) = self.waiters.remove(&resolution.interrupt_id) {
            tx.send(resolution).is_ok()
        } else {
            false
        }
    }
}

struct EventSequencer<F> {
    run_id: String,
    session_id: String,
    seq: AtomicU64,
    sink: F,
}

impl<F> EventSequencer<F>
where
    F: Fn(RunEvent) + Send + Sync,
{
    fn new(run_id: String, session_id: String, sink: F) -> Self {
        Self {
            run_id,
            session_id,
            seq: AtomicU64::new(0),
            sink,
        }
    }

    fn emit(&self, payload: run_event::Payload) {
        let next = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let ev = RunEvent {
            run_id: self.run_id.clone(),
            session_id: self.session_id.clone(),
            seq: next,
            timestamp_unix_ms: now_ms(),
            payload: Some(payload),
        };
        (self.sink)(ev);
    }
}

pub async fn execute_stateless_run<F>(
    bundle: TaskDispatchBundle,
    worker_id: String,
    llm: LlmClient,
    interrupts: InterruptBridge,
    cancel: CancellationToken,
    event_sink: F,
) -> TaskCommitBundle
where
    F: Fn(RunEvent) + Send + Sync + 'static,
{
    let seq = Arc::new(EventSequencer::new(
        bundle.run_id.clone(),
        bundle.session_id.clone(),
        event_sink,
    ));

    let policy = bundle.policy.clone().unwrap_or_else(default_policy);
    let max_rounds = if policy.max_rounds > 0 {
        policy.max_rounds
    } else {
        40
    };

    seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
        status: RunStatus::Materializing as i32,
        detail: "正在准备工作区与技能沙箱…".to_string(),
        worker_id: worker_id.clone(),
        round: 0,
        max_rounds,
    }));

    // 1. Materialize stateless workspace & skills.
    let prepared = match PreparedWorkspace::materialize(
        &bundle.run_id,
        bundle.workspace.as_ref(),
        &bundle.skills,
    )
    .await
    {
        Ok(ws) => ws,
        Err(e) => {
            let msg = e.to_string();
            seq.emit(run_event::Payload::RunFailed(RunFailed {
                code: "WORKSPACE_ERROR".to_string(),
                message: msg.clone(),
                retryable: true,
            }));
            return TaskCommitBundle {
                run_id: bundle.run_id,
                session_id: bundle.session_id,
                cancelled: false,
                error_message: msg,
                final_messages: bundle.history_messages,
                final_todos: bundle.todos,
                ..Default::default()
            };
        }
    };

    let Some(main_model) = bundle.models.as_ref().and_then(|m| m.main.clone()) else {
        let msg = "未配置主模型 (ModelRouting.main 为空)".to_string();
        seq.emit(run_event::Payload::RunFailed(RunFailed {
            code: "MISSING_MODEL".to_string(),
            message: msg.clone(),
            retryable: false,
        }));
        return TaskCommitBundle {
            run_id: bundle.run_id,
            session_id: bundle.session_id,
            error_message: msg,
            final_messages: bundle.history_messages,
            final_todos: bundle.todos,
            ..Default::default()
        };
    };

    // 2. Connect MCP servers inside a Run-scoped ProcessRegistry (auto-reaped on Drop!).
    let proc_registry = ProcessRegistry::new();
    let mcp_hub = McpHub::connect_all(&bundle.mcp_servers, &proc_registry).await;
    let sandbox_policy = policy.sandbox.clone().unwrap_or(SandboxPolicy {
        enabled: true,
        allow_network: false,
        extra_writable_paths: Vec::new(),
        protected_write_paths: Vec::new(),
    });

    let tools = ToolSuite::new(
        prepared.workspace_dir.clone(),
        prepared.runtime_dir.clone(),
        sandbox_policy,
        bundle.skills.clone(),
        bundle.todos.clone(),
        mcp_hub,
        Arc::clone(&proc_registry),
    );

    let mut messages = bundle.history_messages.clone();
    if let Some(mut user_in) = bundle.user_input.clone() {
        if user_in.id.is_empty() {
            user_in.id = Uuid::new_v4().to_string();
        }
        if user_in.role.is_empty() {
            user_in.role = "user".to_string();
        }
        if user_in.created_at_unix_ms == 0 {
            user_in.created_at_unix_ms = now_ms();
        }
        messages.push(user_in);
    }

    let system_prompt = build_system_prompt(
        &prepared.workspace_dir,
        &policy,
        &bundle.memories,
        &bundle.skills,
    );

    let mut usage_records: Vec<UsageRecord> = Vec::new();
    let mut total_usage = TokenUsage::default();
    let mut file_changes: Vec<FileChangeDiff> = Vec::new();
    let mut session_allowed_prefixes: Vec<String> = Vec::new();
    let mut session_allow_all = false;
    let mut self_heal_used = false;
    let mut error_message = String::new();

    // 3. Main Agent Reasoning & Tool Execution Loop.
    for round in 1..=max_rounds {
        if cancel.is_cancelled() {
            break;
        }

        // Inject any completed background job outputs before the next LLM call.
        let bg_done = tools.drain_background_results();
        if !bg_done.is_empty() {
            let bg_msg = ChatMessage {
                id: Uuid::new_v4().to_string(),
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text(bg_done.join("\n\n"))),
                }],
                created_at_unix_ms: now_ms(),
                synthetic: true,
                ..Default::default()
            };
            seq.emit(run_event::Payload::MessageAppended(bg_msg.clone()));
            messages.push(bg_msg);
        }

        // Progressive micro-compaction of old large tool outputs if conversation grows large.
        maybe_micro_compact_messages(&mut messages);

        seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
            status: RunStatus::Running as i32,
            detail: format!("正在思考与执行 (第 {round}/{max_rounds} 轮)…"),
            worker_id: worker_id.clone(),
            round,
            max_rounds,
        }));

        let assistant_msg_id = Uuid::new_v4().to_string();
        let req = LlmRequest {
            system: system_prompt.clone(),
            messages: messages.clone(),
            tools: tools.definitions(),
        };

        let seq_for_delta = Arc::clone(&seq);
        let msg_id_for_delta = assistant_msg_id.clone();
        let llm_res = llm
            .complete_streaming(&main_model, &req, &cancel, move |delta| {
                let proto_delta = match delta {
                    LlmStreamDelta::Text(t) => StreamDelta {
                        message_id: msg_id_for_delta.clone(),
                        delta: Some(stream_delta::Delta::Text(t)),
                    },
                    LlmStreamDelta::Thinking(t) => StreamDelta {
                        message_id: msg_id_for_delta.clone(),
                        delta: Some(stream_delta::Delta::Thinking(t)),
                    },
                    LlmStreamDelta::ToolStart { id, name } => StreamDelta {
                        message_id: msg_id_for_delta.clone(),
                        delta: Some(stream_delta::Delta::ToolStart(ToolStartDelta {
                            tool_use_id: id,
                            tool_name: name,
                        })),
                    },
                    LlmStreamDelta::ToolInput { id, partial_json } => StreamDelta {
                        message_id: msg_id_for_delta.clone(),
                        delta: Some(stream_delta::Delta::ToolInput(ToolInputDelta {
                            tool_use_id: id,
                            partial_json,
                        })),
                    },
                };
                seq_for_delta.emit(run_event::Payload::StreamDelta(proto_delta));
            })
            .await;

        let resp = match llm_res {
            Ok(r) => r,
            Err(LlmError::Cancelled) => break,
            Err(e) => {
                error_message = e.to_string();
                break;
            }
        };

        accumulate_usage(&mut total_usage, &resp.usage);
        let u_rec = UsageRecord {
            id: Uuid::new_v4().to_string(),
            category: UsageCategory::Main as i32,
            provider_name: main_model.name.clone(),
            model: main_model.model.clone(),
            usage: Some(resp.usage),
            recorded_at_unix_ms: now_ms(),
        };
        seq.emit(run_event::Payload::UsageRecorded(u_rec.clone()));
        usage_records.push(u_rec);

        let mut tool_uses: Vec<ToolUse> = Vec::new();
        let mut plain_texts: Vec<String> = Vec::new();
        for b in &resp.blocks {
            match &b.kind {
                Some(content_block::Kind::ToolUse(tu)) => tool_uses.push(tu.clone()),
                Some(content_block::Kind::Text(t)) => plain_texts.push(t.clone()),
                _ => {}
            }
        }

        let assistant_msg = ChatMessage {
            id: assistant_msg_id,
            role: "assistant".to_string(),
            blocks: resp.blocks,
            created_at_unix_ms: now_ms(),
            ..Default::default()
        };
        seq.emit(run_event::Payload::MessageAppended(assistant_msg.clone()));
        messages.push(assistant_msg);

        // Self-healing retry if model leaked raw XML/DSML tool markup instead of structured tool_calls.
        if tool_uses.is_empty() {
            let joined_text = plain_texts.join("\n");
            if !self_heal_used && detect_leaked_tool_markup(&joined_text) {
                self_heal_used = true;
                let nudge = ChatMessage {
                    id: Uuid::new_v4().to_string(),
                    role: "user".to_string(),
                    blocks: vec![ContentBlock {
                        kind: Some(content_block::Kind::Text(
                            "[System Notice] Raw tool markup was emitted in plain text instead of structured tool calls. Please invoke the tool via the structured tool calling interface.".to_string(),
                        )),
                    }],
                    created_at_unix_ms: now_ms(),
                    synthetic: true,
                    ..Default::default()
                };
                messages.push(nudge);
                continue;
            }

            // Optional /goal evaluator verification when goal_condition is configured.
            if !policy.goal_condition.trim().is_empty() && round < max_rounds {
                let eval_ep = bundle
                    .models
                    .as_ref()
                    .and_then(|m| m.evaluator.as_ref())
                    .unwrap_or(&main_model);
                if let Some(feedback) =
                    evaluate_goal(&llm, eval_ep, &policy.goal_condition, &joined_text, &cancel)
                        .await
                {
                    let goal_msg = ChatMessage {
                        id: Uuid::new_v4().to_string(),
                        role: "user".to_string(),
                        blocks: vec![ContentBlock {
                            kind: Some(content_block::Kind::Text(format!(
                                "[Goal Evaluator Feedback]\nGoal: {}\nFeedback: {}",
                                policy.goal_condition, feedback
                            ))),
                        }],
                        created_at_unix_ms: now_ms(),
                        synthetic: true,
                        ..Default::default()
                    };
                    seq.emit(run_event::Payload::MessageAppended(goal_msg.clone()));
                    messages.push(goal_msg);
                    continue;
                }
            }

            // Normal end of turn!
            break;
        }

        // Execute each requested tool call.
        let mut result_blocks: Vec<ContentBlock> = Vec::with_capacity(tool_uses.len());
        for tu in tool_uses {
            if cancel.is_cancelled() {
                break;
            }
            let parsed_input = serde_json::from_str::<Value>(&tu.input_json)
                .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));

            let perm = evaluate_permission(
                &tu.name,
                &parsed_input,
                &prepared.workspace_dir,
                &policy,
                &session_allowed_prefixes,
                session_allow_all,
            );

            let allowed = match perm {
                PermissionOutcome::Allow => Ok(()),
                PermissionOutcome::Deny(reason) => Err(reason),
                PermissionOutcome::Ask {
                    reason,
                    suggested_prefix,
                } => {
                    let int_id = Uuid::new_v4().to_string();
                    let rx = interrupts.register(int_id.clone());
                    let req_proto = InterruptRequest {
                        interrupt_id: int_id.clone(),
                        run_id: bundle.run_id.clone(),
                        session_id: bundle.session_id.clone(),
                        kind: InterruptKind::ToolApproval as i32,
                        agent_name: "main".to_string(),
                        tool_name: tu.name.clone(),
                        input_json: tu.input_json.clone(),
                        reason,
                        suggested_prefix: suggested_prefix.clone(),
                        created_at_unix_ms: now_ms(),
                    };
                    seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
                        status: RunStatus::WaitingApproval as i32,
                        detail: format!("等待人工审批工具调用: {}", tu.name),
                        worker_id: worker_id.clone(),
                        round,
                        max_rounds,
                    }));
                    seq.emit(run_event::Payload::InterruptRaised(req_proto));

                    let timeout_secs = u64::try_from(policy.interrupt_timeout_sec.max(30))
                        .unwrap_or(1800);
                    let decision_res = tokio::select! {
                        _ = cancel.cancelled() => Err("任务已取消".to_string()),
                        res = tokio::time::timeout(Duration::from_secs(timeout_secs), rx) => {
                            match res {
                                Ok(Ok(resolution)) => Ok(resolution),
                                Ok(Err(_)) => Err("审批通道关闭".to_string()),
                                Err(_) => Err("人工审批超时，已自动拒绝执行".to_string()),
                            }
                        }
                    };

                    match decision_res {
                        Ok(resolution) => {
                            seq.emit(run_event::Payload::InterruptResolved(resolution.clone()));
                            seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
                                status: RunStatus::Running as i32,
                                detail: "审批已响应，继续执行…".to_string(),
                                worker_id: worker_id.clone(),
                                round,
                                max_rounds,
                            }));
                            let dec = InterruptDecision::try_from(resolution.decision)
                                .unwrap_or(InterruptDecision::Deny);
                            match dec {
                                InterruptDecision::AllowOnce => Ok(()),
                                InterruptDecision::AllowAlways => {
                                    session_allow_all = true;
                                    Ok(())
                                }
                                InterruptDecision::AllowPrefix => {
                                    let p = if resolution.allowed_prefix.trim().is_empty() {
                                        suggested_prefix
                                    } else {
                                        resolution.allowed_prefix.trim().to_string()
                                    };
                                    if !p.is_empty() {
                                        session_allowed_prefixes.push(p);
                                    }
                                    Ok(())
                                }
                                _ => Err(if resolution.feedback.trim().is_empty() {
                                    "用户拒绝了该操作".to_string()
                                } else {
                                    format!("用户拒绝了该操作: {}", resolution.feedback)
                                }),
                            }
                        }
                        Err(reason_err) => Err(reason_err),
                    }
                }
            };

            let tool_result = match allowed {
                Ok(()) => {
                    let out = tools.execute(&tu.name, &parsed_input, &cancel).await;
                    if let Some(diff) = out.file_diff {
                        seq.emit(run_event::Payload::FileChanged(diff.clone()));
                        file_changes.push(diff);
                    }
                    if let Some(todos) = out.updated_todos {
                        seq.emit(run_event::Payload::TodosUpdated(TodosUpdated { todos }));
                    }
                    ToolResult {
                        tool_use_id: tu.id,
                        content: out.content,
                        is_error: out.is_error,
                        images: Vec::new(),
                    }
                }
                Err(deny_msg) => ToolResult {
                    tool_use_id: tu.id,
                    content: format!("Permission denied: {deny_msg}"),
                    is_error: true,
                    images: Vec::new(),
                },
            };

            result_blocks.push(ContentBlock {
                kind: Some(content_block::Kind::ToolResult(tool_result)),
            });
        }

        if !result_blocks.is_empty() {
            let tool_msg = ChatMessage {
                id: Uuid::new_v4().to_string(),
                role: "user".to_string(),
                blocks: result_blocks,
                created_at_unix_ms: now_ms(),
                ..Default::default()
            };
            seq.emit(run_event::Payload::MessageAppended(tool_msg.clone()));
            messages.push(tool_msg);
        }
    }

    // 4. Finalizing: extract git diff & clean up process groups via Drop.
    let was_cancelled = cancel.is_cancelled();
    seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
        status: RunStatus::Finalizing as i32,
        detail: "正在汇总变更与回传执行结果…".to_string(),
        worker_id: worker_id.clone(),
        round: 0,
        max_rounds,
    }));

    let git_outcome = prepared.capture_git_outcome().await;
    let final_todos = tools.current_todos();
    proc_registry.kill_all_now();

    if was_cancelled {
        seq.emit(run_event::Payload::StatusChanged(RunStatusChanged {
            status: RunStatus::Cancelled as i32,
            detail: "任务已中止".to_string(),
            worker_id,
            round: 0,
            max_rounds,
        }));
    } else if !error_message.is_empty() {
        seq.emit(run_event::Payload::RunFailed(RunFailed {
            code: "LLM_OR_RUNTIME_ERROR".to_string(),
            message: error_message.clone(),
            retryable: true,
        }));
    } else {
        seq.emit(run_event::Payload::RunCompleted(RunCompleted {
            git_outcome: git_outcome.clone(),
            total_usage: Some(total_usage),
            summary: "Completed".to_string(),
        }));
    }

    TaskCommitBundle {
        run_id: bundle.run_id,
        session_id: bundle.session_id,
        cancelled: was_cancelled,
        error_message,
        final_messages: messages,
        final_todos,
        memory_mutations: Vec::new(),
        git_outcome,
        artifacts: Vec::new(),
        usage_records,
        file_changes,
    }
}

fn default_policy() -> ExecutionPolicy {
    ExecutionPolicy {
        permission_mode: PermissionMode::Ask as i32,
        sandbox: Some(SandboxPolicy {
            enabled: true,
            allow_network: false,
            extra_writable_paths: Vec::new(),
            protected_write_paths: Vec::new(),
        }),
        allowed_command_prefixes: Vec::new(),
        denied_command_prefixes: Vec::new(),
        max_rounds: 40,
        interrupt_timeout_sec: 1800,
        max_artifact_bytes: 512 * 1024 * 1024,
        goal_condition: String::new(),
        checkpoints_enabled: true,
        hooks: Vec::new(),
        custom_system_prompt: String::new(),
    }
}

fn build_system_prompt(
    workspace: &std::path::Path,
    policy: &ExecutionPolicy,
    memories: &[MemoryItem],
    skills: &[SkillBundle],
) -> String {
    let mut parts = vec![format!(
        "You are HarnessGroup Agent, an autonomous software engineering assistant running on {} ({}).\nActive Workspace Directory: {}\n\nGuidelines:\n- Inspect files with `read_file`, `glob`, and `grep` before modifying code.\n- Make targeted edits with `edit_file` or `write_file`.\n- Run shell commands via `bash` (runs inside Seatbelt sandbox by default; set `bypass_sandbox: true` only when network or paths outside workspace are genuinely required).\n- Keep responses clear, concise, and accurate.",
        std::env::consts::OS,
        std::env::consts::ARCH,
        workspace.display()
    )];

    if !policy.custom_system_prompt.trim().is_empty() {
        parts.push(format!(
            "## Custom Instructions\n{}",
            policy.custom_system_prompt.trim()
        ));
    }

    if !skills.is_empty() {
        let mut sk_lines = vec![
            "## Available Skills (call `load_skill` by name when relevant)".to_string(),
        ];
        for s in skills {
            sk_lines.push(format!("- `{}`: {}", s.name, s.description));
        }
        parts.push(sk_lines.join("\n"));
    }

    if !memories.is_empty() {
        let mut mem_lines = vec!["## Project Memories".to_string()];
        for m in memories.iter().take(25) {
            mem_lines.push(format!(
                "- [{}] **{}** (`{}`): {}",
                m.memory_type, m.name, m.slug, m.body
            ));
        }
        parts.push(mem_lines.join("\n"));
    }

    parts.join("\n\n")
}

fn accumulate_usage(total: &mut TokenUsage, delta: &TokenUsage) {
    total.input_tokens += delta.input_tokens;
    total.output_tokens += delta.output_tokens;
    total.cache_read_tokens += delta.cache_read_tokens;
    total.cache_write_tokens += delta.cache_write_tokens;
}

/// Trims oversized old tool result outputs when conversation history grows beyond ~200KB
/// so stateless multi-round execution stays well within context window limits.
fn maybe_micro_compact_messages(messages: &mut [ChatMessage]) {
    let total_chars: usize = messages
        .iter()
        .flat_map(|m| &m.blocks)
        .map(|b| match &b.kind {
            Some(content_block::Kind::Text(t)) => t.len(),
            Some(content_block::Kind::ToolResult(tr)) => tr.content.len(),
            _ => 64,
        })
        .sum();
    if total_chars < 220_000 || messages.len() <= 6 {
        return;
    }
    let cutoff = messages.len().saturating_sub(4);
    for msg in &mut messages[..cutoff] {
        for b in &mut msg.blocks {
            if let Some(content_block::Kind::ToolResult(tr)) = &mut b.kind {
                if tr.content.len() > 3_000 {
                    let preview: String = tr.content.chars().take(1_200).collect();
                    tr.content = format!("{preview}\n... [compacted older tool output]");
                }
            }
        }
    }
}

async fn evaluate_goal(
    llm: &LlmClient,
    endpoint: &ModelEndpoint,
    goal_condition: &str,
    latest_reply: &str,
    cancel: &CancellationToken,
) -> Option<String> {
    let req = LlmRequest {
        system: "You are a strict goal completion evaluator. Reply with exact token `GOAL_MET` if the goal is satisfied, otherwise reply `GOAL_UNMET: <one-sentence actionable feedback>`.".to_string(),
        messages: vec![ChatMessage {
            id: Uuid::new_v4().to_string(),
            role: "user".to_string(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Text(format!(
                    "Goal condition: {goal_condition}\n\nAssistant's latest report:\n{latest_reply}"
                ))),
            }],
            created_at_unix_ms: now_ms(),
            synthetic: true,
            ..Default::default()
        }],
        tools: Vec::new(),
    };
    let Ok(resp) = llm.complete_streaming(endpoint, &req, cancel, |_| {}).await else {
        return None;
    };
    let text: String = resp
        .blocks
        .iter()
        .filter_map(|b| {
            if let Some(content_block::Kind::Text(t)) = &b.kind {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed = text.trim();
    if trimmed.starts_with("GOAL_MET") {
        None
    } else {
        Some(trimmed.trim_start_matches("GOAL_UNMET:").trim().to_string())
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
