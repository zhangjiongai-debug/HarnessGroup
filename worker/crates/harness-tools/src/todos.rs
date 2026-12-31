//! Evidence is held next to the checklist, never in the model's conversation.
//! A batch is attributed after execution so todo_write can precede or follow its checks.
use super::*;
use std::collections::VecDeque;

const ACTIVE: i32 = TodoStatus::InProgress as i32;
const DONE: i32 = TodoStatus::Completed as i32;
const PENDING: i32 = TodoStatus::Pending as i32;

#[derive(Default)]
pub struct TodoRound {
    initial: Option<String>,
    todo_switched: bool,
    declared: bool,
    background: bool,
    check: Option<Receipt>,
    error: Option<Receipt>,
    release: Option<Receipt>,
}

struct Receipt {
    id: String,
    target: String,
    outcome: &'static str,
    reason: String,
    after_switch: bool,
}

fn is_release_target(target: &str) -> bool {
    target.starts_with("github:") && target != "github:unverified"
}

// Some providers fill optional array parameters with [] even for a check-only call.
// An ordinary todo_write(todos=[]) still clears the list.
fn check_only(input: &Value) -> bool {
    input["complete_on_success"] == true
        && (input["todos"].is_null() || input["todos"].as_array().is_some_and(Vec::is_empty))
}

fn same_tool_kind(a: &str, b: &str) -> bool {
    let (Some((ta, _)), Some((tb, _))) = (a.split_once(':'), b.split_once(':')) else {
        return false;
    };
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    if ta == tb {
        return true;
    }
    // All browser_* tools act on and verify the same live browser session/page.
    if ta.starts_with("browser_") && tb.starts_with("browser_") {
        return true;
    }
    matches!(
        (ta, tb),
        ("edit_file", "write_file") | ("write_file", "edit_file")
    )
}

impl TodoRound {
    pub fn new(items: &[TodoItem]) -> Self {
        Self {
            initial: items
                .iter()
                .find(|t| t.status == ACTIVE)
                .map(|t| t.id.clone()),
            ..Default::default()
        }
    }

    pub fn observe(
        &mut self,
        name: &str,
        input: &Value,
        id: &str,
        error: bool,
        denied: bool,
        release_check: Option<Result<String, ReleaseFailure>>,
    ) {
        if name == "todo_write" {
            if !error {
                if !check_only(input) && input["todos"].is_array() {
                    self.todo_switched = true;
                }
                if input["complete_on_success"] == true {
                    self.declared = true;
                }
            }
            return;
        }
        if matches!(
            name,
            "compact"
                | "load_skill"
                | "save_memory"
                | "read_archive"
                | "subagent_status"
                | "check_background"
                | "list_tasks"
        ) {
            return;
        }
        if input["run_in_background"] == true || input["background"] == true {
            self.background = true;
        }
        // Persist a fingerprint for matching retries, never file contents or shell arguments.
        let key = if let Some(path) = input["path"].as_str() {
            path.to_owned()
        } else if let Some(command) = input["command"].as_str() {
            command.to_owned()
        } else {
            input.to_string()
        };
        let target = format!("{name}:{:x}", Sha256::digest(key.as_bytes()));
        let mut receipt = Receipt {
            id: id.into(),
            target,
            outcome: "verified",
            reason: String::new(),
            after_switch: self.todo_switched,
        };
        if let Some(Ok(release)) = release_check {
            receipt.target = release;
            self.release = Some(receipt);
        } else if error {
            if denied {
                receipt.outcome = "blocked";
                receipt.reason = format!("{name} 未获授权");
            } else {
                receipt.outcome = "failed";
                receipt.reason = format!("{name} 执行失败");
            }
            if let Some(Ok(spec)) = crate::release::verify_release_spec(input) {
                if let Ok(spec) = crate::release::Release::parse(spec) {
                    receipt.target = spec.target(spec.sha);
                    if let Some(Err(failure)) = release_check {
                        receipt.reason = failure.reason().into();
                        if matches!(failure, ReleaseFailure::Unavailable(_)) {
                            receipt.outcome = "unverified";
                        }
                    } else if !denied {
                        receipt.reason = "发布命令执行失败".into();
                    }
                }
            }
            if self.error.is_none() || denied {
                self.error = Some(receipt);
            }
        } else {
            self.check = Some(receipt);
        }
    }

    /// Only an explicit check in this batch, or a trusted release receipt, can
    /// establish success. An unrelated lookup can never clear an older error.
    pub fn apply(self, tools: &ToolSuite) -> Option<Vec<TodoItem>> {
        let mut items = tools.todos.lock().unwrap_or_else(|e| e.into_inner());
        let from_release = self.release.is_some() && self.error.is_none();
        let pending_release = |items: &[TodoItem]| {
            items.iter().position(|t| {
                t.status == PENDING && is_release_target(&t.target) && t.outcome != "verified"
            })
        };
        let pending_recoverable = |items: &[TodoItem], check_target: &str| {
            items.iter().position(|t| {
                t.status == PENDING
                    && matches!(t.outcome.as_str(), "failed" | "unverified")
                    && !is_release_target(&t.target)
                    && same_tool_kind(&t.target, check_target)
            })
        };

        // When a previous round recorded a tool failure on the active (or held-back) step,
        // a clean foreground retry in the same tool family recovers it:
        // - if the step had already declared `complete_on_success=true` (`source == "tool"`),
        //   the passing retry promotes it to `verified`;
        // - if the failure was an undeclared exploratory attempt (`source == "attempt"`),
        //   the passing retry clears the stale `"failed"` taint so the step does not end as failed.
        if self.error.is_none() && !self.background && self.release.is_none() && !self.declared {
            if let Some(ref check) = self.check {
                let candidate_pos = if check.after_switch {
                    items.iter().position(|t| t.status == ACTIVE)
                } else if let Some(init_id) = self.initial.as_ref() {
                    items.iter().position(|t| &t.id == init_id)
                } else {
                    items
                        .iter()
                        .position(|t| t.status == ACTIVE)
                        .or_else(|| pending_recoverable(&items, &check.target))
                };
                if let Some(pos) = candidate_pos {
                    let has_other_active = items
                        .iter()
                        .enumerate()
                        .any(|(i, t)| i != pos && t.status == ACTIVE);
                    let item = &mut items[pos];
                    if item.outcome == "failed"
                        && !is_release_target(&item.target)
                        && same_tool_kind(&item.target, &check.target)
                    {
                        if item.source == "tool" {
                            item.attempt = item.attempt.saturating_add(1);
                            item.tool_use_id = check.id.clone();
                            item.target = check.target.clone();
                            item.outcome = "verified".into();
                            item.reason.clear();
                            if item.status == DONE {
                                item.outcome.clear();
                            } else if item.status == PENDING {
                                if has_other_active {
                                    item.status = DONE;
                                    item.outcome.clear();
                                } else {
                                    item.status = ACTIVE;
                                }
                            }
                            return Some(items.clone());
                        } else if item.source == "attempt" {
                            item.attempt = item.attempt.saturating_add(1);
                            if item.status == PENDING && !has_other_active {
                                item.status = ACTIVE;
                            }
                            item.outcome.clear();
                            item.reason.clear();
                            item.source.clear();
                            item.target.clear();
                            item.tool_use_id.clear();
                            return Some(items.clone());
                        }
                    }
                }
            }
        }

        let result = self.error.or_else(|| {
            if self.background {
                return None;
            }
            self.release
                .or_else(|| self.check.filter(|_| self.declared))
        })?;
        let pos = if result.after_switch || self.declared {
            items
                .iter()
                .position(|t| t.status == ACTIVE)
                .or_else(|| {
                    if from_release {
                        pending_release(&items)
                    } else if result.outcome == "verified" {
                        pending_recoverable(&items, &result.target)
                    } else {
                        None
                    }
                })
        } else if let Some(init_id) = self.initial.as_ref() {
            items
                .iter()
                .position(|t| &t.id == init_id)
                .or_else(|| from_release.then(|| pending_release(&items))?)
        } else if from_release {
            items
                .iter()
                .position(|t| t.status == ACTIVE)
                .or_else(|| pending_release(&items))
        } else {
            None
        }?;
        let has_other_active = items
            .iter()
            .enumerate()
            .any(|(i, t)| i != pos && t.status == ACTIVE);
        let item = &mut items[pos];
        let old_release = is_release_target(&item.target);
        let new_release = is_release_target(&result.target);
        if old_release && !new_release {
            return None;
        }
        if item.outcome == "blocked"
            && result.outcome != "verified"
            && !item.target.is_empty()
            && item.target != result.target
            && !(new_release && old_release)
        {
            return None;
        }
        let same_tool_recovery = item.outcome == "failed"
            && self.declared
            && result.outcome == "verified"
            && same_tool_kind(&item.target, &result.target);
        if matches!(item.outcome.as_str(), "failed" | "blocked")
            && !item.target.is_empty()
            && item.target != result.target
            && item.source != "attempt"
            && !(new_release && old_release)
            && !same_tool_recovery
        {
            return None;
        }
        if old_release && new_release {
            let before: Vec<_> = item.target.split_whitespace().collect();
            let after: Vec<_> = result.target.split_whitespace().collect();
            // A retry can change the tag and SHA, never silently switch
            // repositories, workflows, or omit an expected asset.
            if before.len() != 5
                || after.len() != 5
                || before[..2] != after[..2]
                || !before[3]
                    .split(',')
                    .all(|asset| after[3].split(',').any(|x| x == asset))
            {
                item.outcome = "unverified".into();
                item.reason = "发布核验目标与原步骤不一致".into();
                if item.status == DONE {
                    item.status = if has_other_active { PENDING } else { ACTIVE };
                } else if !has_other_active {
                    item.status = ACTIVE;
                }
                return Some(items.clone());
            }
        }
        item.attempt = item.attempt.saturating_add(1);
        item.tool_use_id = result.id;
        item.target = result.target;
        item.source = if from_release {
            "github"
        } else if !self.declared
            && !new_release
            && matches!(result.outcome, "failed" | "blocked")
        {
            // An exploratory command can fail or be denied without permanently
            // locking the step when a later alternative succeeds. A declared
            // check or release check always requires a retry.
            "attempt"
        } else {
            "tool"
        }
        .into();
        item.outcome = result.outcome.into();
        item.reason = result.reason;
        if result.outcome == "verified" {
            if item.status == DONE {
                item.outcome.clear();
            } else if item.status == PENDING {
                if has_other_active {
                    item.status = DONE;
                    item.outcome.clear();
                } else {
                    item.status = ACTIVE;
                }
            }
        } else if item.status == DONE {
            item.status = if has_other_active { PENDING } else { ACTIVE };
        }
        Some(items.clone())
    }
}

/// Delay transient outcomes in the UI only. Keep the original receipts in ToolSuite
/// for matching retries and for settlement if the run stops before recovery.
pub fn live_progress(items: &mut [TodoItem], previous: &[TodoItem]) {
    let active = items
        .iter()
        .position(|item| item.status == ACTIVE)
        .or_else(|| {
            let last = previous
                .iter()
                .find(|item| item.status == ACTIVE && !item.id.is_empty())?;
            items.iter().position(|item| item.id == last.id)
        });
    for (index, item) in items.iter_mut().enumerate() {
        let current = active == Some(index);
        // A model can report a blocked step in the same batch as a failed attempt.
        // Permission denials and explicit requests for user input stay visible.
        if matches!(item.outcome.as_str(), "failed" | "unverified")
            || (current && item.source == "model" && item.outcome == "blocked")
        {
            // An unchanged, settled result from a previous run is still final.
            if !current && previous.contains(item) {
                continue;
            }
            if current {
                item.status = ACTIVE;
            }
            item.outcome.clear();
            item.reason.clear();
        }
    }
}

/// The same snapshot goes to the event stream and the commit. No model calls.
pub fn settle(items: &mut [TodoItem], stop: &str) -> bool {
    let mut changed = false;
    for t in items.iter_mut().filter(|t| t.status == ACTIVE) {
        changed = true;
        if t.outcome == "verified"
            && !t.tool_use_id.is_empty()
            && !t.target.is_empty()
            && matches!(t.source.as_str(), "tool" | "github")
            && stop.is_empty()
        {
            t.status = DONE;
            t.outcome.clear();
            continue;
        }
        t.status = PENDING;
        if matches!(stop, "paused" | "cancelled")
            || !matches!(
                t.outcome.as_str(),
                "failed" | "blocked" | "waiting" | "unverified"
            )
        {
            t.outcome = if stop.is_empty() { "unverified" } else { stop }.into();
            t.reason = match stop {
                "failed" => "运行异常结束",
                "paused" => "可继续执行",
                "cancelled" => "运行已取消",
                "blocked" => "操作未获授权",
                _ => "缺少本步骤的完成凭据",
            }
            .into();
        }
    }
    changed
}

impl ToolSuite {
    pub(super) fn exec_todo_write(&self, input: &Value) -> ToolExecutionOutput {
        let mut guard = self.todos.lock().unwrap_or_else(|e| e.into_inner());
        if check_only(input) {
            let has_verifiable = guard.iter().any(|item| {
                item.status == ACTIVE
                    || (item.status == PENDING
                        && matches!(item.outcome.as_str(), "failed" | "unverified")
                        && !item.target.is_empty())
            });
            if !has_verifiable {
                return ToolExecutionOutput::err("No active step to verify");
            }
            return ToolExecutionOutput::ok("Checking active step.");
        }
        let Some(arr) = input.get("todos").and_then(Value::as_array) else {
            return ToolExecutionOutput::err("todos array is required");
        };
        // Reordering or inserting a step must not transfer a previous step's evidence.
        let mut previous = std::collections::HashMap::<&str, VecDeque<&TodoItem>>::new();
        for t in guard.iter() {
            previous.entry(t.content.as_str()).or_default().push_back(t);
        }
        let mut items = Vec::with_capacity(arr.len());
        let mut active = false;
        let mut held_back = Vec::new();
        for raw in arr {
            let text = raw["content"].as_str().unwrap_or_default().trim();
            if text.is_empty() {
                return ToolExecutionOutput::err("todo content is required");
            }
            let mut t = previous
                .get_mut(text)
                .and_then(VecDeque::pop_front)
                .cloned()
                .unwrap_or_default();
            if t.id.is_empty() {
                t.id = Uuid::new_v4().to_string();
            }
            t.content = text.into();
            t.active_form = raw["active_form"].as_str().unwrap_or_default().into();
            match raw["status"].as_str().unwrap_or("pending") {
                "in_progress" => {
                    if active {
                        return ToolExecutionOutput::err(
                            "At most one todo item may be 'in_progress' at a time.",
                        );
                    }
                    active = true;
                    if t.status != ACTIVE
                        && !matches!(t.outcome.as_str(), "failed" | "blocked")
                        && !is_release_target(&t.target)
                    {
                        t.outcome.clear();
                        t.reason.clear();
                        t.source.clear();
                        t.tool_use_id.clear();
                        t.target.clear();
                    }
                    t.status = ACTIVE;
                }
                "completed" | "done" => {
                    let needs_release_verify = is_release_target(&t.target)
                        && t.status != DONE
                        && t.outcome != "verified";
                    let locked_error = matches!(t.outcome.as_str(), "failed" | "blocked")
                        && !t.target.is_empty()
                        && t.source != "attempt";
                    if needs_release_verify || locked_error {
                        t.status = PENDING;
                        if needs_release_verify {
                            let spec = t.target.strip_prefix("github:").unwrap_or_default();
                            held_back.push(format!(
                                "「{}」仍未通过 GitHub 发布核验（保持 pending），请在工作流完成后通过前台 bash 携带 verify_release=\"{}\" 完成核验。",
                                t.content, spec
                            ));
                        } else {
                            held_back.push(format!(
                                "「{}」上次校验状态为 {}（保持 pending），请重新执行并通过对应校验后再标记完成。",
                                t.content, t.outcome
                            ));
                        }
                    } else {
                        if t.status != DONE && t.outcome != "verified" {
                            t.source = "model".into();
                            t.target.clear();
                            t.tool_use_id.clear();
                        }
                        t.outcome.clear();
                        t.reason.clear();
                        t.status = DONE;
                    }
                }
                state @ ("blocked" | "failed" | "waiting") => {
                    t.status = PENDING;
                    if t.target.is_empty() || t.source == "attempt" || t.outcome == "verified" {
                        t.source = "model".into();
                        t.outcome = state.into();
                        t.reason = raw["reason"]
                            .as_str()
                            .unwrap_or_default()
                            .chars()
                            .take(160)
                            .collect();
                    }
                }
                "pending" => {
                    t.status = PENDING;
                    if t.outcome == "verified" {
                        t.outcome.clear();
                    }
                }
                _ => return ToolExecutionOutput::err("Invalid todo status"),
            }
            items.push(t);
        }
        if input["complete_on_success"] == true && !active {
            return ToolExecutionOutput::err("complete_on_success requires an in_progress step");
        }
        *guard = items.clone();
        let summary = if held_back.is_empty() {
            format!("Updated {} todo items.", items.len())
        } else {
            format!(
                "Updated {} todo items. Note: {}",
                items.len(),
                held_back.join(" ")
            )
        };
        let mut out = ToolExecutionOutput::ok(summary);
        out.updated_todos = Some(items);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suite(root: &Path) -> ToolSuite {
        let tools = ToolSuite::new(
            root.into(),
            root.into(),
            SandboxPolicy::default(),
            vec![],
            vec![],
            McpHub::default(),
            ProcessRegistry::new(),
        );
        let r = tools.exec_todo_write(&json!({"todos":[
            {"content":"done","status":"completed"},
            {"content":"publish","status":"in_progress"},
            {"content":"later","status":"pending"}
        ]}));
        assert!(!r.is_error);
        tools
    }

    #[test]
    fn release_retry_requires_matching_repo_workflow_and_assets() {
        for (receipt, expected) in [
            ("github:o/r ci.yml v2 app,manifest sha", true),
            ("github:o/other ci.yml v2 app,manifest sha", false),
            ("github:o/r wrong.yml v2 app,manifest sha", false),
            ("github:o/r ci.yml v2 app sha", false),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let tools = suite(tmp.path());
            let mut attempt = TodoRound::new(&tools.current_todos());
            attempt.observe(
                "bash",
                &json!({"command":"exit 1","verify_release":"o/r ci.yml v1 app,manifest"}),
                "first",
                true,
                false,
                None,
            );
            let previous = attempt.apply(&tools).unwrap();
            assert_eq!(previous[1].outcome, "failed");
            let mut unrelated = TodoRound::new(&previous);
            unrelated.observe(
                "todo_write",
                &json!({"complete_on_success":true}),
                "declare",
                false,
                false,
                None,
            );
            unrelated.observe(
                "glob",
                &json!({"pattern":"*.log"}),
                "lookup",
                false,
                false,
                None,
            );
            assert!(unrelated.apply(&tools).is_none());
            let mut retry = TodoRound::new(&tools.current_todos());
            retry.observe(
                "bash",
                &json!({}),
                "second",
                false,
                false,
                Some(Ok(receipt.into())),
            );
            let mut items = retry.apply(&tools).unwrap();
            assert!(settle(&mut items, ""));
            assert_eq!(items[1].status == DONE, expected);
            if expected {
                assert_eq!(items[1].attempt, 2);
                assert_eq!(items[1].source, "github");
                assert_eq!(items[1].tool_use_id, "second");
            }
            assert_eq!(items[0], previous[0]);
            assert_eq!(items[2], previous[2]);
            assert!(!settle(&mut items, ""));
        }
    }

    #[test]
    fn plain_gh_release_view_batched_with_step_switch_does_not_taint_next_step() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let before = tools.current_todos();
        let mut batch = TodoRound::new(&before);
        // Read-only gh release lookup before todo_write transitions to the next step.
        batch.observe(
            "bash",
            &json!({"command": "gh release view --json tagName", "verify_release": ""}),
            "shell_gh",
            false,
            false,
            None,
        );
        let switch_input = json!({"todos": [
            {"content": "new", "status": "pending"},
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]});
        let switch_res = tools.exec_todo_write(&switch_input);
        assert!(!switch_res.is_error);
        batch.observe("todo_write", &switch_input, "switch", false, false, None);
        assert!(batch.apply(&tools).is_none());

        let after = tools.current_todos();
        assert_eq!(after[1].id, before[0].id);
        assert_eq!(after[2].id, before[1].id);
        assert_eq!(after[2].status, DONE);
        assert_eq!(after[3].id, before[2].id);
        assert_eq!(after[3].status, ACTIVE);
        assert!(after[3].outcome.is_empty());
        assert!(after[3].target.is_empty());
        assert!(before.iter().all(|t| t.id != after[0].id));

        // Completing the newly active step later succeeds without being held back.
        let complete = tools.exec_todo_write(&json!({"todos": [
            {"content": "new", "status": "waiting", "reason": "confirm"},
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "completed"}
        ]}));
        assert!(!complete.is_error);
        assert!(!complete.content.contains("Note:"));
        let final_items = complete.updated_todos.unwrap();
        assert_eq!(final_items[0].outcome, "waiting");
        assert_eq!(final_items[0].reason, "confirm");
        assert_eq!(final_items[0].source, "model");
        assert_eq!(final_items[3].status, DONE);
        assert!(final_items[3].outcome.is_empty());
    }

    #[test]
    fn pre_switch_failure_attributes_to_initial_step_not_newly_activated_step() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let mut batch = TodoRound::new(&tools.current_todos());

        // A failing command runs while "publish" is active, before todo_write activates "later".
        batch.observe(
            "bash",
            &json!({"command": "cargo test"}),
            "fail_before_switch",
            true,
            false,
            None,
        );
        let switch_input = json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]});
        let switch_res = tools.exec_todo_write(&switch_input);
        assert!(!switch_res.is_error);
        batch.observe("todo_write", &switch_input, "switch", false, false, None);

        let updated = batch.apply(&tools).unwrap();
        // Failure is attributed to "publish" (demoted to PENDING since "later" is ACTIVE).
        assert_eq!(updated[1].status, PENDING);
        assert_eq!(updated[1].outcome, "failed");
        assert_eq!(updated[1].source, "attempt");
        assert_eq!(updated[1].tool_use_id, "fail_before_switch");
        // "later" remains the sole ACTIVE step and is completely untainted.
        assert_eq!(updated[2].status, ACTIVE);
        assert!(updated[2].outcome.is_empty());
        assert!(updated[2].target.is_empty());
        assert_eq!(updated.iter().filter(|t| t.status == ACTIVE).count(), 1);
    }

    #[test]
    fn post_switch_failure_attributes_to_newly_activated_step() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let mut batch = TodoRound::new(&tools.current_todos());

        // todo_write activates "later" first, then bash fails.
        let switch_input = json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]});
        let switch_res = tools.exec_todo_write(&switch_input);
        assert!(!switch_res.is_error);
        batch.observe("todo_write", &switch_input, "switch", false, false, None);
        batch.observe(
            "bash",
            &json!({"command": "cargo test"}),
            "fail_after_switch",
            true,
            false,
            None,
        );

        let updated = batch.apply(&tools).unwrap();
        assert_eq!(updated[1].status, DONE);
        assert!(updated[1].outcome.is_empty());
        assert_eq!(updated[2].status, ACTIVE);
        assert_eq!(updated[2].outcome, "failed");
        assert_eq!(updated[2].tool_use_id, "fail_after_switch");
    }

    #[test]
    fn legacy_github_unverified_target_does_not_deadlock_completion() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        {
            let mut guard = tools.todos.lock().unwrap();
            guard[1].status = PENDING;
            guard[1].outcome = "unverified".into();
            guard[1].reason = "尚未核对发布版本、提交和附件".into();
            guard[1].target = "github:unverified".into();
            guard[1].source = "tool".into();
        }
        let res = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "pending"}
        ]}));
        assert!(!res.is_error);
        assert!(!res.content.contains("Note:"));
        let items = res.updated_todos.unwrap();
        assert_eq!(items[1].status, DONE);
        assert!(items[1].outcome.is_empty());
        assert!(items[1].target.is_empty());
    }

    #[test]
    fn interrupted_work_is_not_auto_approved_and_successful_retry_can_recover() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let request = json!({"path":"result.txt"});
        for denied in [true, false] {
            let mut batch = TodoRound::new(&tools.current_todos());
            batch.observe(
                "todo_write",
                &json!({"complete_on_success":true}),
                "declare",
                false,
                false,
                None,
            );
            batch.observe("write_file", &request, "write", denied, denied, None);
            let items = batch.apply(&tools).unwrap();
            if denied {
                assert_eq!(items[1].outcome, "blocked");
                continue;
            }
            assert_eq!(items[1].attempt, 2);
            for stop in ["paused", "cancelled", "failed", "unverified", ""] {
                let mut final_items = items.clone();
                settle(&mut final_items, stop);
                assert_eq!(final_items[1].status == DONE, stop.is_empty());
                assert_eq!(final_items[1].outcome, stop);
                assert_eq!(final_items[0], items[0]);
                assert_eq!(final_items[2], items[2]);
            }
        }
    }

    #[test]
    fn empty_list_only_preserves_todos_for_a_check() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        let original = tools.current_todos();
        let check = json!({"complete_on_success":true, "todos":[]});
        assert!(!tools.exec_todo_write(&check).is_error);
        assert_eq!(tools.current_todos(), original);
        let mut batch = TodoRound::new(&original);
        batch.observe("todo_write", &check, "check", false, false, None);
        assert!(batch.apply(&tools).is_none());
        assert!(!tools.exec_todo_write(&json!({"todos":[]})).is_error);
        assert!(tools.current_todos().is_empty());
        assert!(tools.exec_todo_write(&check).is_error);
    }

    #[test]
    fn background_launch_or_empty_declaration_cannot_verify() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());
        for bg in [true, false] {
            let mut batch = TodoRound::new(&tools.current_todos());
            batch.observe(
                "todo_write",
                &json!({"complete_on_success":true}),
                "declare",
                false,
                false,
                None,
            );
            if bg {
                batch.observe(
                    "bash",
                    &json!({"command":"make","run_in_background":true}),
                    "bg",
                    false,
                    false,
                    None,
                );
            }
            assert!(batch.apply(&tools).is_none());
        }
    }

    #[test]
    fn exploratory_denial_can_recover_while_declared_denial_stays_blocked() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());

        // Undeclared exploratory bash denial sets outcome="blocked" with source="attempt".
        let mut explore = TodoRound::new(&tools.current_todos());
        explore.observe(
            "bash",
            &json!({"command": "git status", "verify_release": ""}),
            "call_1",
            true,
            true,
            None,
        );
        let after_explore = explore.apply(&tools).unwrap();
        assert_eq!(after_explore[1].outcome, "blocked");
        assert_eq!(after_explore[1].source, "attempt");

        // If the run ends without recovery, settle() still preserves "blocked".
        let mut unsettled = after_explore.clone();
        assert!(settle(&mut unsettled, ""));
        assert_eq!(unsettled[1].status, PENDING);
        assert_eq!(unsettled[1].outcome, "blocked");

        // When the model completes the step via alternative permitted work, todo_write clears it.
        let done_res = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]}));
        let done_items = done_res.updated_todos.unwrap();
        assert_eq!(done_items[1].status, DONE);
        assert!(done_items[1].outcome.is_empty());

        // By contrast, a declared check denial keeps source="tool" and cannot be bypassed by model claim.
        let mut declared = TodoRound::new(&tools.current_todos());
        declared.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl",
            false,
            false,
            None,
        );
        declared.observe(
            "write_file",
            &json!({"path": "out.txt"}),
            "call_2",
            true,
            true,
            None,
        );
        let after_decl = declared.apply(&tools).unwrap();
        assert_eq!(after_decl[2].outcome, "blocked");
        assert_eq!(after_decl[2].source, "tool");
        let bypass_res = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "completed"}
        ]}));
        let bypass_items = bypass_res.updated_todos.unwrap();
        assert_eq!(bypass_items[2].status, PENDING);
        assert_eq!(bypass_items[2].outcome, "blocked");
        assert!(bypass_res.content.contains("上次校验状态为 blocked"));
    }

    #[test]
    fn unverified_release_completion_returns_hint_and_recovers_from_pending() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());

        // Early verify_release before workflow finishes marks the active step unverified.
        let mut early = TodoRound::new(&tools.current_todos());
        early.observe(
            "bash",
            &json!({"command": "git push", "verify_release": "o/r ci.yml v1 app,manifest @/tmp/repo"}),
            "push_1",
            true,
            false,
            Some(Err(ReleaseFailure::Unavailable(
                "目标提交的工作流尚未完成或未找到，请在工作流完成后重新带 verify_release 核验",
            ))),
        );
        let after_early = early.apply(&tools).unwrap();
        assert_eq!(after_early[1].outcome, "unverified");

        // Model attempts to mark it completed without re-verifying: held back with explicit hint.
        let held = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "pending"}
        ]}));
        assert!(!held.is_error);
        assert!(
            held.content
                .contains("verify_release=\"o/r ci.yml v1 app,manifest @/tmp/repo\""),
            "unexpected content: {}",
            held.content
        );
        let held_items = held.updated_todos.unwrap();
        assert_eq!(held_items[1].status, PENDING);
        assert_eq!(held_items[1].outcome, "unverified");

        // Model follows the hint with a verified release receipt even without setting in_progress again.
        let mut verify = TodoRound::new(&tools.current_todos());
        verify.observe(
            "bash",
            &json!({"command": "true", "verify_release": "o/r ci.yml v1 app,manifest @/tmp/repo"}),
            "verify_2",
            false,
            false,
            Some(Ok(
                "github:o/r ci.yml v1 app,manifest 76b44224b014b267aa70355eb729031a2a1a1c17".into(),
            )),
        );
        let mut recovered = verify.apply(&tools).unwrap();
        assert_eq!(recovered[1].status, ACTIVE);
        assert_eq!(recovered[1].outcome, "verified");
        assert_eq!(recovered[1].source, "github");
        assert!(settle(&mut recovered, ""));
        assert_eq!(recovered[1].status, DONE);
        assert!(recovered[1].outcome.is_empty());
    }

    #[test]
    fn declared_failure_recovers_with_modified_same_tool_check_but_not_unrelated_tool() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());

        // First declared bash verification fails.
        let mut first = TodoRound::new(&tools.current_todos());
        first.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl_1",
            false,
            false,
            None,
        );
        first.observe(
            "bash",
            &json!({"command": "git diff && ./run_tests.sh"}),
            "bash_fail",
            true,
            false,
            None,
        );
        let after_fail = first.apply(&tools).unwrap();
        assert_eq!(after_fail[1].outcome, "failed");
        assert_eq!(after_fail[1].source, "tool");

        // An unrelated tool (glob) with complete_on_success=true cannot clear the bash failure.
        let mut unrelated = TodoRound::new(&tools.current_todos());
        unrelated.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl_2",
            false,
            false,
            None,
        );
        unrelated.observe(
            "glob",
            &json!({"pattern": "*.swift"}),
            "glob_ok",
            false,
            false,
            None,
        );
        assert!(unrelated.apply(&tools).is_none());

        // A modified bash verification command passing with complete_on_success=true recovers it.
        let mut retry = TodoRound::new(&tools.current_todos());
        retry.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl_3",
            false,
            false,
            None,
        );
        retry.observe(
            "bash",
            &json!({"command": "./run_tests.sh && ./build_app.sh"}),
            "bash_pass",
            false,
            false,
            None,
        );
        let after_pass = retry.apply(&tools).unwrap();
        assert_eq!(after_pass[1].outcome, "verified");
        assert_eq!(after_pass[1].tool_use_id, "bash_pass");
        assert!(after_pass[1].reason.is_empty());

        // Advancing to the next step now marks the recovered step completed cleanly.
        let complete = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]}));
        assert!(!complete.is_error);
        assert!(!complete.content.contains("Note:"));
        let final_items = complete.updated_todos.unwrap();
        assert_eq!(final_items[1].status, DONE);
        assert!(final_items[1].outcome.is_empty());
        assert_eq!(final_items[2].status, ACTIVE);
    }

    #[test]
    fn browser_family_failure_recovers_across_handoff_and_snapshot_checks() {
        let tmp = tempfile::tempdir().unwrap();
        let tools = suite(tmp.path());

        // 1. Declared browser_click fails (e.g. blocked by slider captcha), then model
        // attempts to mark completed (held back to PENDING), and recovers via browser_snapshot.
        let mut click_fail = TodoRound::new(&tools.current_todos());
        click_fail.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl_click",
            false,
            false,
            None,
        );
        click_fail.observe(
            "browser_click",
            &json!({"ref": "e12"}),
            "b_click_1",
            true,
            false,
            None,
        );
        let after_fail = click_fail.apply(&tools).unwrap();
        assert_eq!(after_fail[1].outcome, "failed");
        assert_eq!(after_fail[1].source, "tool");

        let held = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "pending"}
        ]}));
        assert_eq!(held.updated_todos.unwrap()[1].status, PENDING);

        // Standalone complete_on_success=true works even after being held back to PENDING,
        // and browser_snapshot matches the browser_* family.
        let check_ack = tools.exec_todo_write(&json!({"complete_on_success": true}));
        assert!(!check_ack.is_error, "{}", check_ack.content);
        let mut snap_recover = TodoRound::new(&tools.current_todos());
        snap_recover.observe(
            "todo_write",
            &json!({"complete_on_success": true}),
            "decl_snap",
            false,
            false,
            None,
        );
        snap_recover.observe(
            "browser_snapshot",
            &json!({}),
            "b_snap_1",
            false,
            false,
            None,
        );
        let mut recovered = snap_recover.apply(&tools).unwrap();
        assert_eq!(recovered[1].status, ACTIVE);
        assert_eq!(recovered[1].outcome, "verified");
        assert!(settle(&mut recovered, ""));
        assert_eq!(recovered[1].status, DONE);
        assert!(recovered[1].outcome.is_empty());

        // 2. Exploratory undeclared browser_click failure is cleared when subsequent browser_* succeeds,
        // while an unrelated lookup (glob) does not clear it.
        let _ = tools.exec_todo_write(&json!({"todos": [
            {"content": "done", "status": "completed"},
            {"content": "publish", "status": "completed"},
            {"content": "later", "status": "in_progress"}
        ]}));
        let mut explore_fail = TodoRound::new(&tools.current_todos());
        explore_fail.observe(
            "browser_click",
            &json!({"ref": "e99"}),
            "b_click_2",
            true,
            false,
            None,
        );
        let tainted = explore_fail.apply(&tools).unwrap();
        assert_eq!(tainted[2].outcome, "failed");
        assert_eq!(tainted[2].source, "attempt");

        let mut unrelated_lookup = TodoRound::new(&tools.current_todos());
        unrelated_lookup.observe("glob", &json!({"pattern": "*.md"}), "g_1", false, false, None);
        assert!(unrelated_lookup.apply(&tools).is_none());
        assert_eq!(tools.current_todos()[2].outcome, "failed");

        let mut handoff_ok = TodoRound::new(&tools.current_todos());
        handoff_ok.observe(
            "browser_handoff",
            &json!({"reason": "请完成滑块验证"}),
            "b_handoff_1",
            false,
            false,
            None,
        );
        let cleared = handoff_ok.apply(&tools).unwrap();
        assert!(cleared[2].outcome.is_empty());
        assert!(cleared[2].reason.is_empty());
    }
}
