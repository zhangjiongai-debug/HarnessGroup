use super::{ToolDefinition, ToolExecutionOutput};
use serde_json::{json, Value};

pub fn definitions() -> Vec<ToolDefinition> {
    let operations = [
        ("Workflow", "Omit name to list project workflows and required parameters. Run by name with args object. Each step has no tools: supply all source text in args. To retry, pass resume_from_run_id and omit args to reuse original inputs.", "name args resume_from_run_id", 0),
        ("schedule_cron", "Schedule a prompt with five cron fields (minute hour day month weekday). Timezone defaults to control server local time, or supply an IANA timezone. recurring and durable default true. isolated starts fresh, session posts to this session.", "cron prompt recurring durable mode timezone", 2),
        ("list_crons", "List scheduled rules in this project.", "", 0),
        ("cancel_cron", "Delete a rule by id without stopping its existing runs.", "id", 1),
        (
            "create_task",
            "Create a project task. Worktree optionally targets a teammate's isolated workspace.",
            "subject description addBlockedBy worktree",
            1,
        ),
        (
            "update_task",
            "Add dependency IDs or bind a worktree to an unclaimed task.",
            "task_id addBlockedBy worktree",
            1,
        ),
        (
            "list_tasks",
            "List project tasks including owners, status and dependencies.",
            "",
            0,
        ),
        (
            "get_task",
            "Get one task by its generated ID.",
            "task_id",
            1,
        ),
        (
            "claim_task",
            "Claim a ready task as this session.",
            "task_id",
            1,
        ),
        (
            "complete_task",
            "Finish your own running task after successful work.",
            "task_id",
            1,
        ),
        (
            "spawn_teammate",
            "Start a persistent teammate. Set require_plan for approval before every task.",
            "name role prompt require_plan worktree",
            2,
        ),
        (
            "list_teammates",
            "Read team status, mailbox history and plan requests.",
            "",
            0,
        ),
        (
            "send_message",
            "Send an asynchronous message to a teammate or lead.",
            "to content",
            2,
        ),
        (
            "request_shutdown",
            "Stop a teammate and release its unfinished task.",
            "teammate",
            1,
        ),
        (
            "request_plan",
            "Require approval from a teammate before work. Optionally assign a ready task ID.",
            "teammate task task_id",
            1,
        ),
        (
            "submit_plan",
            "Submit steps, risks and files for review, then stop and wait.",
            "plan",
            1,
        ),
        (
            "review_plan",
            "Review the current plan using its exact request_id (plan id).",
            "request_id approve feedback",
            2,
        ),
    ];
    operations
        .into_iter()
        .map(|(name, description, keys, n)| {
            let fields: Vec<_> = keys.split_whitespace().collect();
            let mut props = json!({});
            for key in &fields {
                props[*key] = match *key {
                    "args" => json!({"type":"object"}),
                    "addBlockedBy" => json!({"type":"array","items":{"type":"string"}}),
                    "mode" => json!({"type":"string","enum":["isolated","session"]}),
                    "recurring" | "durable" | "require_plan" | "approve" => {
                        json!({"type":"boolean"})
                    }
                    _ => json!({"type":"string"}),
                };
            }
            ToolDefinition {
                name: name.into(),
                description: description.into(),
                input_schema: json!({"type":"object","properties":props,"required":&fields[..n]}),
            }
        })
        .collect()
}

pub struct ProjectClient {
    endpoint: String,
    ticket: String,
    run: String,
}
impl ProjectClient {
    pub fn new(base: &str, ticket: String, run: String) -> Self {
        Self {
            endpoint: format!(
                "{}/api/v1/collaboration",
                base.trim_end_matches("/api/v1/artifacts")
            ),
            ticket,
            run,
        }
    }
    pub async fn invoke(&self, op: &str, input: &Value) -> ToolExecutionOutput {
        let result = async {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(if op == "Workflow" {
                    3610
                } else {
                    20
                }))
                .redirect(reqwest::redirect::Policy::none())
                .build()?;
            let r = client
                .post(&self.endpoint)
                .json(&json!({"run":self.run,"ticket":self.ticket,"operation":op,"input":input}))
                .send()
                .await?;
            let ok = r.status().is_success();
            let body = r.json::<Value>().await?;
            Ok::<_, reqwest::Error>(if ok {
                ToolExecutionOutput::ok(body.to_string())
            } else {
                ToolExecutionOutput::err(body.to_string())
            })
        }
        .await;
        result.unwrap_or_else(|e| ToolExecutionOutput::err(e.to_string()))
    }
}
