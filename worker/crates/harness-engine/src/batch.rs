use super::*;
use futures_util::{stream, StreamExt};
use harness_tools::ToolExecutionOutput;

const READS: [&str; 5] = ["read_file", "read_image", "glob", "grep", "web_fetch"];

pub(super) fn safe_group(
    calls: &[ToolUse],
    advertised: &[String],
    tools: &ToolSuite,
    policy: &ExecutionPolicy,
) -> bool {
    calls.len() > 1
        && calls.iter().all(|c| {
            let Ok(input) = serde_json::from_str::<Value>(&c.input_json) else {
                return false;
            };
            let read = READS.contains(&c.name.as_str());
            let child = c.name == "subagent" && input["readonly"] == true;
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
            let mut isolated = ApprovalGate {
                seq,
                interrupts: gate.interrupts,
                cancel: gate.cancel,
                worker_id: gate.worker_id,
                workspace: gate.workspace,
                mcp: gate.mcp,
                round: gate.round,
                max_rounds: gate.max_rounds,
                run_approved_tools: Default::default(),
                session_approved_tools: Default::default(),
                run_prefixes: vec![],
                session_prefixes: vec![],
                revoke_rx: tokio::sync::mpsc::unbounded_channel().1,
                isolated: true,
            };
            let model = if input["lightweight"] == true {
                auxiliary.unwrap_or(main)
            } else {
                main
            };
            run_subagent(
                &input,
                policy,
                llm,
                model,
                tools,
                gate.workspace,
                &mut isolated,
                gate.cancel,
                seq,
                &mut records,
                &mut usage,
                &mut vec![],
                &mut pause,
            )
            .await
        } else {
            let tools = tools.clone();
            let cancel = gate.cancel.clone();
            let runtime = tokio::runtime::Handle::current();
            tokio::task::spawn_blocking(move || {
                if cancel.is_cancelled() {
                    return ToolExecutionOutput::err("Cancelled");
                }
                runtime.block_on(tools.execute(&tu.name, &input, &cancel))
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
