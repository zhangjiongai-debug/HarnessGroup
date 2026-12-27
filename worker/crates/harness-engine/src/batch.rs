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
            let tools = tools.clone();
            let cancel = gate.cancel.clone();
            let runtime = tokio::runtime::Handle::current();
            // Diagnostics only: task locals are not inherited by spawn_blocking, so carry the
            // run/session correlation into the blocking task for tool_output_spill logging.
            let diag_ctx = harness_llm::diagnostics::current();
            tokio::task::spawn_blocking(move || {
                if cancel.is_cancelled() {
                    return ToolExecutionOutput::err("Cancelled");
                }
                runtime.block_on(harness_llm::diagnostics::scope(
                    diag_ctx,
                    tools.execute(&tu.name, &input, &cancel),
                ))
            })
            .await
            .unwrap_or_else(|_| ToolExecutionOutput::err("Read task failed"))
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
