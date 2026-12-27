use super::{ToolDefinition, ToolExecutionOutput};
use serde_json::{json, Value};

pub fn definitions() -> Vec<ToolDefinition> {
    let operations = [
        ("Workflow", "List workflows (omit name) or run by name with args. Pass resume_from_run_id (omit args) to retry.", "name args resume_from_run_id", 0),
        ("schedule_cron", "Schedule a 5-field cron prompt (optional IANA timezone; recurring/durable default true; mode: isolated|session).", "cron prompt recurring durable mode timezone", 2),
        ("list_crons", "List project cron rules.", "", 0),
        ("cancel_cron", "Delete a cron rule by id.", "id", 1),
        (
            "create_task",
            "Create a project task (optional worktree).",
            "subject description addBlockedBy worktree",
            1,
        ),
        (
            "update_task",
            "Add dependencies or bind a worktree to an unclaimed task.",
            "task_id addBlockedBy worktree",
            1,
        ),
        (
            "list_tasks",
            "List project tasks with owners, status, and dependencies.",
            "",
            0,
        ),
        (
            "get_task",
            "Get a task by ID.",
            "task_id",
            1,
        ),
        (
            "claim_task",
            "Claim a ready task.",
            "task_id",
            1,
        ),
        (
            "complete_task",
            "Mark your running task complete.",
            "task_id",
            1,
        ),
        (
            "spawn_teammate",
            "Start a persistent teammate (require_plan gates work on approval).",
            "name role prompt require_plan worktree",
            2,
        ),
        (
            "list_teammates",
            "List team status, mailbox, and plan requests.",
            "",
            0,
        ),
        (
            "send_message",
            "Send an async message to a teammate or lead.",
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
            "Request a teammate's plan approval (optional task_id).",
            "teammate task task_id",
            1,
        ),
        (
            "submit_plan",
            "Submit plan for review and wait.",
            "plan",
            1,
        ),
        (
            "review_plan",
            "Approve or reject a plan by request_id.",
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
    async fn ack_mail(&self, receipt: &str) -> bool {
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            self.invoke("lead_inbox_ack", &json!({"request_id":receipt})),
        )
        .await
        .is_ok_and(|out| !out.is_error)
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

// A lost fetch is retried with the same receipt. A lost ACK is retried
// without ever appending the page a second time to this run's messages.
#[derive(Default)]
pub enum LeadInbox {
    #[default]
    Idle,
    Fetching(String),
    Appended(String),
    AwaitingAck(String),
}
impl LeadInbox {
    pub async fn poll(&mut self, client: &ProjectClient) -> Option<String> {
        if matches!(self, Self::AwaitingAck(_)) {
            self.confirm(client).await;
        }
        let id = match self {
            Self::Idle => uuid::Uuid::new_v4().to_string(),
            Self::Fetching(id) => id.clone(),
            Self::Appended(_) | Self::AwaitingAck(_) => return None,
        };
        *self = Self::Fetching(id.clone());
        let mail = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            client.invoke("lead_inbox", &json!({"request_id":id})),
        )
        .await
        .ok()?;
        if mail.is_error {
            return None;
        }
        if mail.content == "[]" {
            *self = Self::Idle;
            return None;
        }
        *self = Self::Appended(id);
        Some(mail.content)
    }
    pub async fn confirm(&mut self, client: &ProjectClient) {
        if let Self::Appended(id) | Self::AwaitingAck(id) = self {
            *self = if client.ack_mail(id).await {
                Self::Idle
            } else {
                Self::AwaitingAck(id.clone())
            };
        }
    }
}
