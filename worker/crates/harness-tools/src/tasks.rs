use super::*;
use harness_proto::harness::v1::BackgroundTask;
use std::collections::BTreeMap;

pub fn timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[derive(Default)]
pub struct Tasks {
    pub session: String,
    pub run: String,
    entries: Mutex<BTreeMap<String, (BackgroundTask, CancellationToken)>>,
    sink: Option<Box<dyn Fn(BackgroundTask) + Send + Sync>>,
}

impl Tasks {
    pub fn new(
        session: String,
        run: String,
        previous: Vec<BackgroundTask>,
        sink: impl Fn(BackgroundTask) + Send + Sync + 'static,
    ) -> Self {
        let entries = previous
            .into_iter()
            .filter(|t| t.session_id == session && t.status != "running")
            .map(|t| (t.id.clone(), (t, CancellationToken::new())))
            .collect();
        Self {
            session,
            run,
            entries: Mutex::new(entries),
            sink: Some(Box::new(sink)),
        }
    }
    pub fn tree_in_use(&self, name: &str) -> bool {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|(t, _)| t.worktree == name)
    }
    pub fn get(&self, id: &str) -> Option<BackgroundTask> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|(t, _)| t.clone())
    }
    pub fn start(&self, t: &mut BackgroundTask, token: CancellationToken) -> Result<(), String> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !t.worktree.is_empty()
            && entries
                .values()
                .any(|(old, _)| old.worktree == t.worktree && old.id != t.id)
        {
            return Err("Worktree already belongs to another agent".into());
        }
        if entries
            .get(&t.id)
            .is_some_and(|(old, _)| old.status == "running")
        {
            return Err("Task already running".into());
        }
        t.session_id = self.session.clone();
        t.run_id = self.run.clone();
        t.started_at_ms = timestamp();
        t.finished_at_ms = 0;
        t.status = "running".into();
        t.output.clear();
        entries.insert(t.id.clone(), (t.clone(), token));
        if let Some(f) = &self.sink {
            f(t.clone())
        }
        Ok(())
    }
    pub fn publish(&self, t: &BackgroundTask) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((current, _)) = entries.get_mut(&t.id) {
            *current = t.clone();
            if let Some(f) = &self.sink {
                f(t.clone())
            }
        }
    }
    pub fn cancel(&self, id: &str) -> bool {
        if let Some((task, token)) = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            if task.status == "running" {
                token.cancel();
                return true;
            }
        }
        false
    }
    pub fn manage(&self, name: &str, input: &Value) -> ToolExecutionOutput {
        let id = input["agent_id"]
            .as_str()
            .or(input["job_id"].as_str())
            .or(input["id"].as_str())
            .unwrap_or("");
        let is_subagent = name.ends_with("subagent") || name == "subagent_status";
        let matches_kind = |k: &str| {
            if is_subagent {
                k == "subagent" || k == "acp"
            } else {
                k == "bash"
            }
        };
        if name.starts_with("cancel") || input["cancel"] == true {
            if self.get(id).is_some_and(|t| matches_kind(&t.kind)) && self.cancel(id) {
                return ToolExecutionOutput::ok(format!("Cancellation requested: {id}"));
            }
            return ToolExecutionOutput::err("Unknown or finished task");
        }
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let rows: Vec<_> = entries
            .values()
            .filter(|(t, _)| matches_kind(&t.kind) && (id.is_empty() || t.id == id))
            .map(|(t, _)| {
                let end = if t.finished_at_ms == 0 {
                    timestamp()
                } else {
                    t.finished_at_ms
                };
                json!({
                    "id":t.id, "kind":t.kind, "owner":t.owner, "status":t.status,
                    "duration_ms":end-t.started_at_ms,
                    "exit_code":(t.kind=="bash" && t.finished_at_ms!=0).then_some(t.exit_code),
                    "output":t.output, "steps":t.steps, "worktree":t.worktree,
                    "patch":if id.is_empty(){""}else{&t.patch}
                })
            })
            .collect();
        if rows.is_empty() && !id.is_empty() {
            return ToolExecutionOutput::err("Unknown task");
        }
        ToolExecutionOutput::ok(json!(rows).to_string())
    }
}
impl ToolSuite {
    pub fn begin_child(&self) {
        self.background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running += 1;
    }
    pub fn finish_child(&self, result: String) {
        let mut jobs = self.background.lock().unwrap_or_else(|e| e.into_inner());
        jobs.ready.push(result);
        jobs.running -= 1;
        self.bg_notify.notify_one()
    }
}
