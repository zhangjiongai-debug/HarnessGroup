use super::*;
use futures_util::{stream, StreamExt};
use harness_tools::ToolExecutionOutput;

const READS: [&str; 5] = ["read_file", "read_image", "glob", "grep", "web_fetch"];

pub(super) fn safe_group(
    calls: &[ToolUse],
    advertised: &[String],
    tools: &ToolSuite,
    policy: &ExecutionPolicy,
    hooks: &hooks::ShellHookRunner,
) -> bool {
    calls.len() > 1
        && calls.iter().all(|c| {
            if hooks.has_tool_hooks(&c.name) {
                return false;
            }
            let Ok(mut input) = serde_json::from_str::<Value>(&c.input_json) else {
                return false;
            };
            if c.name == "subagent"
                && experiment("09")
                && agents::normalize_role(&mut input).is_err()
            {
                return false;
            }
            let read = READS.contains(&c.name.as_str());
            let child = c.name == "subagent"
                && acp::AcpDelegateRequest::from_subagent_input(&input).is_none()
                && input["run_in_background"] != true
                && (input["readonly"] == true || input["worktree"].as_str().is_some());
            (read || child)
                && input.is_object()
                && advertised.contains(&c.name)
                && tools.check_tool_gate(&c.name, &input).is_ok()
                && matches!(
                    evaluate_permission(&c.name, &input, &tools.workspace, policy, &[], false),
                    PermissionOutcome::Allow
                )
        })
}

pub(super) struct ResultRow {
    pub output: ToolExecutionOutput,
    pub records: Vec<UsageRecord>,
    pub usage: TokenUsage,
    pub pause: Option<(PauseReason, &'static str)>,
}

pub(super) async fn execute<S: Fn(RunEvent) + Send + Sync>(
    calls: &[ToolUse],
    tools: &Arc<ToolSuite>,
    policy: &ExecutionPolicy,
    llm: &LlmClient,
    main: &ModelEndpoint,
    auxiliary: Option<&ModelEndpoint>,
    gate: &ApprovalGate<'_, S>,
    seq: &Arc<EventSequencer<S>>,
) -> Vec<ResultRow> {
    // Bounded concurrency. Buffered returns results in input order even when a later call finishes first.
    stream::iter(calls.iter().cloned().map(|tu| async move {
        let input: Value = serde_json::from_str(&tu.input_json).unwrap_or_default();
        let mut records = vec![];
        let mut usage = TokenUsage::default();
        let mut pause = None;
        let output = if gate.cancel.is_cancelled() {
            ToolExecutionOutput::err("Cancelled")
        } else if tu.name == "subagent" {
            match agents::Child::start(&input, tools, gate.cancel) {
                Err(e) => ToolExecutionOutput::err(e),
                Ok(child) => {
                    let model = if child.light() {
                        auxiliary.unwrap_or(main)
                    } else {
                        main
                    };
                    agents::execute(
                        child,
                        policy,
                        llm,
                        model,
                        tools,
                        agents::Parent {
                            isolated: input["readonly"] == true,
                            ..gate.into()
                        },
                        seq,
                        &mut records,
                        &mut usage,
                        &mut vec![],
                        &mut pause,
                    )
                    .await
                }
            }
        } else {
            // Item C16: run async read tools directly without spawn_blocking+block_on
            // and emit the same tool_call diagnostic record as sequential calls.
            let diag_started = std::time::Instant::now();
            let out = if gate.cancel.is_cancelled() {
                ToolExecutionOutput::err("Cancelled")
            } else {
                tools.execute(&tu.name, &input, gate.cancel).await
            };
            let input_text = tu.input_json.as_str();
            let spilled = out.content.starts_with("<persisted-output>");
            let spill_path = if spilled {
                out.content
                    .lines()
                    .find_map(|l| l.strip_prefix("Full output: "))
                    .map(|p| p.trim().to_string())
            } else {
                None
            };
            harness_llm::diagnostics::log_run(
                "tool_call",
                &seq.session_id,
                &seq.run_id,
                serde_json::json!({
                    "agent": "lead",
                    "gate_round": gate.round,
                    "batch_parallel": true,
                    "tool_use_id": tu.id,
                    "tool_name": tu.name,
                    "duration_ms": diag_started.elapsed().as_millis() as u64,
                    "input_chars": input_text.chars().count(),
                    "input_sha256": harness_llm::diagnostics::sha256_hex(input_text.as_bytes()),
                    "reads_spill_file": input_text.contains("tool-results") || input_text.contains("artifact://"),
                    "output_chars": out.content.chars().count(),
                    "output_bytes": out.content.len(),
                    "output_sha256": harness_llm::diagnostics::sha256_hex(out.content.as_bytes()),
                    "is_error": out.is_error,
                    "error": if out.is_error { Some(out.content.chars().take(500).collect::<String>()) } else { None },
                    "spilled": spilled,
                    "spill_path": spill_path,
                    "images": out.images.len(),
                }),
            );
            out
        };
        ResultRow {
            output,
            records,
            usage,
            pause,
        }
    }))
    .buffered(4)
    .collect()
    .await
}

pub(super) fn isolated_access(cfg: &mut ToolAccessConfig) {
    cfg.allow_browser = false;
    cfg.allow_mcp = false;
    cfg.only_tools = Some(READS.iter().map(|s| s.to_string()).collect());
}
