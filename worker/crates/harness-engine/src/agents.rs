use super::*;
use harness_proto::harness::v1::BackgroundTask;
use harness_tools::ToolExecutionOutput as Output;
use std::path::{Path, PathBuf};
use workspace::{git_text, run_git_with_envs, WorkspaceError};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Profile {
    pub prompt: String,
    pub tools: Option<Vec<String>>,
    pub readonly: bool,
    pub light: bool,
    pub turns: Option<i32>,
    pub budget: Option<i64>,
    pub mcp: Option<bool>,
    pub browser: bool,
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
fn optional_arg<'a>(val: &'a Value, extra_empty: &[&str]) -> Option<&'a str> {
    let raw = val.as_str()?.trim();
    if raw.is_empty()
        || raw.eq_ignore_ascii_case("none")
        || extra_empty.iter().any(|s| raw.eq_ignore_ascii_case(s))
    {
        None
    } else {
        Some(raw)
    }
}

fn profile(root: &Path, name: &str) -> Result<Profile, String> {
    let name = name.trim();
    if name.is_empty()
        || name.eq_ignore_ascii_case("none")
        || name.eq_ignore_ascii_case("default")
    {
        return Ok(Profile {
            browser: true,
            ..Default::default()
        });
    }
    if !valid(name) {
        return Err("Invalid agent role".into());
    }
    let path = root.join("agents").join(format!("{name}.md"));
    if !path
        .canonicalize()
        .is_ok_and(|p| p.starts_with(root.canonicalize().unwrap_or_default().join("agents")))
        || !path.is_file()
        || path.metadata().map_or(true, |m| m.len() > 65536)
    {
        if name.eq_ignore_ascii_case("explore") {
            return Ok(Profile {
                readonly: true,
                light: true,
                ..Default::default()
            });
        }
        return Err(format!("Missing or invalid agents/{name}.md"));
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())?
        .replace("\r\n", "\n");
    let mut p = Profile::default();
    if let Some(rest) = raw.strip_prefix("---\n") {
        let (meta, body) = rest
            .split_once("\n---")
            .ok_or("Invalid agent frontmatter")?;
        p.prompt = body.trim().into();
        let mut list = false;
        for line in meta.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if list && line.starts_with("- ") {
                p.tools
                    .get_or_insert_default()
                    .push(line[2..].trim().trim_matches(['\'', '"']).into());
                continue;
            }
            let (key, v) = line.split_once(':').ok_or("Invalid role field")?;
            let v = v.trim().trim_matches(['\'', '"']);
            let yes = matches!(v, "true" | "yes" | "1" | "on");
            list = false;
            match key.trim() {
                "tools" => {
                    list = true;
                    p.tools = Some(
                        v.trim_matches(['[', ']'])
                            .split(',')
                            .map(|x| x.trim().trim_matches(['\'', '"']).to_string())
                            .filter(|x| !x.is_empty())
                            .collect(),
                    )
                }
                "readonly" | "read_only" => p.readonly = yes,
                "model" => p.light = v == "light",
                "mcp" => p.mcp = Some(yes),
                "browser" => p.browser = yes,
                "max_turns" => p.turns = Some(v.parse().map_err(|_| "Invalid max_turns")?),
                "token_budget" => p.budget = Some(v.parse().map_err(|_| "Invalid token_budget")?),
                _ => {}
            }
        }
    } else {
        p.prompt = raw
    }
    Ok(p)
}

// A private repository also works for scratch sessions. Its index sees the
// parent's current files, including uncommitted edits, without staging them there.
pub(super) struct Tree {
    pub path: PathBuf,
    base: String,
}
impl Tree {
    pub async fn create(root: &Path, patch: &str) -> Result<Self, WorkspaceError> {
        let path = std::env::temp_dir().join(format!("hg-tree-{}", Uuid::new_v4()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        // Creation has not handed the directory to any agent yet.
        let result = Self::initialize(root, patch, path.clone()).await;
        if result.is_err() {
            let _ = std::fs::remove_dir_all(path);
        }
        result
    }
    async fn initialize(root: &Path, patch: &str, path: PathBuf) -> Result<Self, WorkspaceError> {
        run_git_with_envs(&path, &["init", "-q"], &[]).await?;
        let env = [("GIT_WORK_TREE".into(), root.to_string_lossy().into_owned())];
        run_git_with_envs(&path, &["add", "-f", "-A"], &env).await?;
        run_git_with_envs(
            &path,
            &[
                "-c",
                "user.name=HarnessGroup",
                "-c",
                "user.email=worker@localhost",
                "commit",
                "-qm",
                "Base",
                "--allow-empty",
                "--no-gpg-sign",
            ],
            &[],
        )
        .await?;
        let base = git_text(&path, &["rev-parse", "HEAD"], &[]).await?;
        run_git_with_envs(&path, &["reset", "--hard", "HEAD"], &[]).await?;
        if !patch.is_empty() {
            let file = path.join(".git/previous.patch");
            std::fs::write(&file, patch)?;
            run_git_with_envs(&path, &["apply", "--binary", ".git/previous.patch"], &[]).await?;
        }
        Ok(Self { path, base })
    }
    pub async fn patch(&self) -> Result<String, WorkspaceError> {
        run_git_with_envs(&self.path, &["add", "-A", "-f", "--", "."], &[]).await?;
        let raw = run_git_with_envs(
            &self.path,
            &[
                "diff",
                "--cached",
                "--binary",
                "--no-ext-diff",
                "--no-textconv",
                &self.base,
                "--",
            ],
            &[],
        )
        .await?;
        if raw.len() > 2 * 1024 * 1024 {
            return Err(WorkspaceError::InvalidSnapshot(
                "Child patch exceeds 2 MiB".into(),
            ));
        }
        String::from_utf8(raw).map_err(|e| WorkspaceError::InvalidSnapshot(e.to_string()))
    }
}

pub(super) async fn manage_tree<S>(
    seq: &EventSequencer<S>,
    tools: &ToolSuite,
    op: &str,
    input: &Value,
) -> Output {
    let name = input["name"].as_str().unwrap_or_default();
    if !valid(name) || name == "auto" {
        return Output::err("Use a unique worktree name");
    }
    if tools.tasks.tree_in_use(name) {
        return Output::err(
            "Worktree belongs to an agent. Review its saved patch with subagent_status.",
        );
    }
    if op == "create_worktree" {
        if seq.trees.contains_key(name) {
            return Output::err("Worktree already exists");
        }
        match Tree::create(&tools.workspace, "").await {
            Ok(tree) => {
                seq.trees.insert(name.into(), tree);
                Output::ok(format!(
                    "Created {name}. Pass worktree={name} to subagent in this run."
                ))
            }
            Err(e) => Output::err(e.to_string()),
        }
    } else if let Some((_, tree)) = seq.trees.remove(name) {
        if !tree.patch().await.is_ok_and(|p| p.is_empty()) {
            seq.trees.insert(name.into(), tree);
            return Output::err("Refusing to remove a worktree with unsaved or unreadable changes");
        }
        match std::fs::remove_dir_all(tree.path) {
            Ok(()) => Output::ok("Worktree removed"),
            Err(e) => Output::err(e.to_string()),
        }
    } else {
        Output::err("No unused worktree with that name")
    }
}

pub(super) async fn release_clean<S>(seq: &EventSequencer<S>) {
    let keys: Vec<_> = seq.trees.iter().map(|e| e.key().clone()).collect();
    for name in keys {
        if let Some((_, tree)) = seq.trees.remove(&name) {
            if tree.patch().await.is_ok_and(|p| p.is_empty()) {
                let _ = std::fs::remove_dir_all(tree.path);
            }
        }
    }
}

pub(super) fn normalize_role(input: &mut Value) -> Result<(), String> {
    if !input.is_object() {
        return Err("Invalid subagent input".into());
    }
    let mut role = None;
    for key in ["role", "agent"] {
        if input[key].is_null() {
            continue;
        }
        let name = input[key]
            .as_str()
            .ok_or("Invalid subagent role or agent")?
            .trim();
        if name.is_empty() {
            continue;
        }
        if role.is_some_and(|r| r != name) {
            return Err("Conflicting subagent role and agent".into());
        }
        role = Some(name);
    }
    let role = role.map(str::to_owned);
    if let Some(obj) = input.as_object_mut() {
        obj.remove("agent");
        if let Some(name) = role {
            obj.insert("role".into(), Value::String(name));
        }
    }
    Ok(())
}

pub(super) struct Child {
    pub task: BackgroundTask,
    pub input: Value,
    pub profile: Profile,
    pub token: CancellationToken,
    pub background: bool,
}
impl Child {
    pub fn start(
        input: &Value,
        tools: &ToolSuite,
        cancel: &CancellationToken,
    ) -> Result<Self, String> {
        let mut canonical;
        let input = if experiment("09") {
            canonical = input.clone();
            normalize_role(&mut canonical)?;
            &canonical
        } else {
            input
        };
        let mut task = if let Some(id) = optional_arg(&input["agent_id"], &[]) {
            tools
                .tasks
                .get(id)
                .filter(|t| t.kind == "subagent" && t.owner == "main")
                .ok_or("Unknown agent_id in this session")?
        } else {
            BackgroundTask {
                id: format!("agent_{}", Uuid::new_v4().simple()),
                owner: "main".into(),
                kind: "subagent".into(),
                ..Default::default()
            }
        };
        let mut args: Value =
            serde_json::from_str(&task.request_json).unwrap_or_else(|_| serde_json::json!({}));
        let old = args.clone();
        for (k, v) in input.as_object().ok_or("Invalid subagent input")? {
            args[k] = v.clone()
        }
        if !input["prompt"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Err("subagent requires prompt".into());
        }
        if old["readonly"] == true {
            args["readonly"] = true.into()
        }
        if args.get("role").is_some_and(|v| !v.is_null() && !v.is_string())
            || args
                .get("worktree")
                .is_some_and(|v| !v.is_null() && !v.is_string())
        {
            return Err("Invalid role or worktree".into());
        }
        let role_name = optional_arg(&args["role"], &["default"]).map(str::to_owned);
        let old_role = optional_arg(&old["role"], &["default"]);
        let worktree_name = optional_arg(&args["worktree"], &["false", "no"]).map(str::to_owned);
        let old_worktree = optional_arg(&old["worktree"], &["false", "no"]);
        if !task.request_json.is_empty()
            && (role_name.as_deref() != old_role || worktree_name.as_deref() != old_worktree)
        {
            return Err("Cannot change role or worktree on resume".into());
        }
        let profile = if let Some(saved) = old.get("_profile") {
            serde_json::from_value(saved.clone()).map_err(|_| "Invalid saved profile")?
        } else {
            profile(&tools.workspace, role_name.as_deref().unwrap_or(""))?
        };
        args["_profile"] = serde_json::to_value(&profile).map_err(|_| "Cannot record profile")?;
        if profile.readonly {
            args["readonly"] = true.into()
        }
        if let Some(name) = worktree_name.as_deref() {
            if !valid(name) {
                return Err("Invalid worktree name".into());
            }
            task.worktree = if name == "auto" {
                task.id.clone()
            } else {
                name.into()
            };
        }
        let background = input["run_in_background"] == true;
        if background && task.worktree.is_empty() && args["readonly"] != true {
            task.worktree = task.id.clone();
            args["worktree"] = "auto".into()
        }
        if args
            .get("token_budget")
            .is_some_and(|v| !v.is_null() && v.as_i64().unwrap_or(0) < 1)
        {
            return Err("Invalid token_budget".into());
        }
        task.request_json = args.to_string();
        let token = cancel.child_token();
        tools.tasks.start(&mut task, token.clone())?;
        Ok(Self {
            task,
            input: args,
            profile,
            token,
            background,
        })
    }
    pub fn light(&self) -> bool {
        match self.input["model"].as_str().map(str::trim) {
            Some("light") => true,
            Some("main") => false,
            _ => self.input["lightweight"] == true || self.profile.light,
        }
    }
}

pub(super) struct Parent<'a> {
    pub interrupts: &'a InterruptBridge,
    pub worker_id: &'a str,
    pub round: i32,
    pub max_rounds: i32,
    pub isolated: bool,
    pub run_approved_tools: std::collections::HashSet<String>,
    pub session_approved_tools: std::collections::HashSet<(String, String)>,
    pub run_prefixes: Vec<String>,
    pub session_prefixes: Vec<String>,
}
impl<'a, S> From<&ApprovalGate<'a, S>> for Parent<'a> {
    fn from(g: &ApprovalGate<'a, S>) -> Self {
        Self {
            interrupts: g.interrupts,
            worker_id: g.worker_id,
            round: g.round,
            max_rounds: g.max_rounds,
            isolated: g.isolated,
            run_approved_tools: g.run_approved_tools.clone(),
            session_approved_tools: g.session_approved_tools.clone(),
            run_prefixes: g.run_prefixes.clone(),
            session_prefixes: g.session_prefixes.clone(),
        }
    }
}

pub(super) async fn execute<S: Fn(RunEvent) + Send + Sync>(
    child: Child,
    policy: &ExecutionPolicy,
    llm: &LlmClient,
    model: &ModelEndpoint,
    tools: &ToolSuite,
    gate: Parent<'_>,
    seq: &Arc<EventSequencer<S>>,
    records: &mut Vec<UsageRecord>,
    usage: &mut TokenUsage,
    changes: &mut Vec<FileChangeDiff>,
    pause: &mut Option<(PauseReason, &'static str)>,
) -> Output {
    let diag_ctx = harness_llm::diagnostics::DiagCtx::new(
        &seq.session_id,
        &seq.run_id,
        0,
        &format!("subagent:{}", child.task.id),
    );
    harness_llm::diagnostics::scope(diag_ctx, Box::pin(execute_diag_inner(
        child, policy, llm, model, tools, gate, seq, records, usage, changes, pause,
    )))
    .await
}

async fn execute_diag_inner<S: Fn(RunEvent) + Send + Sync>(
    child: Child,
    policy: &ExecutionPolicy,
    llm: &LlmClient,
    model: &ModelEndpoint,
    tools: &ToolSuite,
    gate: Parent<'_>,
    seq: &Arc<EventSequencer<S>>,
    records: &mut Vec<UsageRecord>,
    usage: &mut TokenUsage,
    changes: &mut Vec<FileChangeDiff>,
    pause: &mut Option<(PauseReason, &'static str)>,
) -> Output {
    let usage_before = (
        usage.input_tokens,
        usage.output_tokens,
        usage.cache_read_tokens,
        usage.cache_write_tokens,
    );
    harness_llm::diagnostics::log_here(
        "subagent_start",
        serde_json::json!({
            "agent_id": child.task.id,
            "background": child.background,
            "model": model.model,
            "provider_kind": model.kind,
        }),
    );
    let out = execute_body(
        child, policy, llm, model, tools, gate, seq, usage, changes, pause, records,
    )
    .await;
    harness_llm::diagnostics::log_here(
        "subagent_end",
        serde_json::json!({
            "is_error": out.is_error,
            "output_chars": out.content.chars().count(),
            "output_sha256": harness_llm::diagnostics::sha256_hex(out.content.as_bytes()),
            "usage_delta": {
                "input_tokens": usage.input_tokens - usage_before.0,
                "output_tokens": usage.output_tokens - usage_before.1,
                "cache_read_tokens": usage.cache_read_tokens - usage_before.2,
                "cache_write_tokens": usage.cache_write_tokens - usage_before.3,
            },
        }),
    );
    out
}

async fn execute_body<S: Fn(RunEvent) + Send + Sync>(
    mut child: Child,
    policy: &ExecutionPolicy,
    llm: &LlmClient,
    model: &ModelEndpoint,
    tools: &ToolSuite,
    gate: Parent<'_>,
    seq: &Arc<EventSequencer<S>>,
    usage: &mut TokenUsage,
    changes: &mut Vec<FileChangeDiff>,
    pause: &mut Option<(PauseReason, &'static str)>,
    records: &mut Vec<UsageRecord>,
) -> Output {
    let task = &mut child.task;
    let mut suite = tools.for_subagent().with_model_vision(
        model.model.clone(),
        harness_llm::model_accepts_images(&model.model),
    );
    suite.owner = task.id.clone();
    let tree = if task.worktree.is_empty() {
        Ok(None)
    } else if let Some((_, tree)) = seq.trees.remove(&task.worktree) {
        Ok(Some(tree))
    } else {
        Tree::create(&tools.workspace, &task.patch).await.map(Some)
    };
    let mut out = match tree {
        Err(e) => Output::err(format!("Cannot prepare worktree: {e}")),
        Ok(tree) => {
            if let Some(tree) = &tree {
                suite.workspace = tree.path.clone();
                suite.checkpoints = harness_tools::checkpoints::CheckpointTracker::new(
                    tree.path.clone(),
                    &tools.runtime_dir,
                    task.session_id.clone(),
                    task.run_id.clone(),
                    task.id.clone(),
                    false,
                );
                suite.sandbox_policy.extra_writable_paths.clear();
            }
            let execution = child.token.child_token();
            let mut approvals = ApprovalGate {
                seq,
                interrupts: gate.interrupts,
                cancel: &execution,
                worker_id: gate.worker_id,
                workspace: &suite.workspace,
                mcp: &suite.mcp_hub,
                round: gate.round,
                max_rounds: gate.max_rounds,
                run_approved_tools: gate.run_approved_tools,
                session_approved_tools: gate.session_approved_tools,
                run_prefixes: gate.run_prefixes,
                session_prefixes: gate.session_prefixes,
                isolated: gate.isolated,
                revoke_rx: tokio::sync::mpsc::unbounded_channel().1,
            };
            let timeout = effective_subagent_timeout_secs(
                policy,
                child.input["timeout_seconds"]
                    .as_i64()
                    .and_then(|n| n.try_into().ok()),
            );
            let mut out = tokio::time::timeout(
                Duration::from_secs(timeout),
                run_subagent(
                    &child.input,
                    policy,
                    llm,
                    model,
                    &suite,
                    &suite.workspace,
                    &mut approvals,
                    &execution,
                    seq,
                    records,
                    usage,
                    changes,
                    pause,
                    task,
                    &child.profile,
                ),
            )
            .await
            .unwrap_or_else(|_| {
                task.status = "paused".into();
                Output::err(format!("[Subagent handoff: timed out after {timeout}s]"))
            });
            execution.cancel();
            let leftovers = suite.finish_background().await;
            if !leftovers.is_empty() {
                out.content.push_str(&format!("\n{}", leftovers.join("\n")))
            }
            if let Some(tree) = tree {
                match tree.patch().await {
                    Ok(patch) => {
                        task.patch = patch;
                        if !task.patch.is_empty() {
                            out.content.push_str(
                                "\nIndependent patch available via subagent_status(agent_id).",
                            )
                        }
                        gate.interrupts.captured(&task.run_id, tree.path);
                    }
                    Err(e) => {
                        out = Output::err(format!(
                            "Patch capture failed: {e}. Changes retained at {}",
                            tree.path.display()
                        ))
                    }
                }
            }
            out
        }
    };
    if child.token.is_cancelled() {
        out.is_error = true;
        out.content = format!("subagent cancelled\n{}", out.content)
    }
    if task.status == "paused" && !child.token.is_cancelled() {
        repair_dangling_tool_uses(&mut task.messages);
        let recent = task
            .messages
            .iter()
            .rev()
            .flat_map(|m| m.blocks.iter().rev())
            .find_map(|b| match b.kind.as_ref() {
                Some(content_block::Kind::ToolResult(r)) => {
                    Some(r.content.chars().take(800).collect::<String>())
                }
                _ => None,
            })
            .unwrap_or_default();
        out.content.push_str(&format!(
            "\nTask: {}\nSteps: {}\nLast result: {}\nContinue with agent_id={}",
            child.input["prompt"],
            task.steps.join(" → "),
            recent,
            task.id
        ));
        task.messages.push(ChatMessage {
            id: Uuid::new_v4().to_string(),
            role: "assistant".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Text(out.content.clone())),
            }],
            created_at_unix_ms: now_ms(),
            ..Default::default()
        });
    }
    task.finished_at_ms = now_ms();
    task.status = if child.token.is_cancelled() {
        "cancelled"
    } else if task.status == "paused" {
        "paused"
    } else if out.is_error {
        "failed"
    } else {
        "completed"
    }
    .into();
    task.output = out.content.clone();
    tools.tasks.publish(task);
    out.content = format!(
        "agent_id={} status={}\n{}",
        task.id, task.status, out.content
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a04_parallel_dirty_base_and_resume() {
        let root = tempfile::tempdir().unwrap();
        run_git_with_envs(root.path(), &["init", "-q"], &[])
            .await
            .unwrap();
        let file = root.path().join("same.txt");
        std::fs::write(&file, "dirty base\n").unwrap();
        let (a, b) = tokio::join!(Tree::create(root.path(), ""), Tree::create(root.path(), ""));
        let (a, b) = (a.unwrap(), b.unwrap());
        for (tree, content) in [(&a, "left"), (&b, "right")] {
            assert_eq!(
                std::fs::read_to_string(tree.path.join("same.txt")).unwrap(),
                "dirty base\n"
            );
            std::fs::write(tree.path.join("same.txt"), content).unwrap();
        }
        let (pa, pb) = tokio::join!(a.patch(), b.patch());
        let pa = pa.unwrap();
        assert!(pa.contains("+left") && pb.unwrap().contains("+right"));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "dirty base\n");
        let c = Tree::create(root.path(), &pa).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(c.path.join("same.txt")).unwrap(),
            "left"
        );
        for t in [a, b, c] {
            std::fs::remove_dir_all(t.path).unwrap()
        }
    }

    #[test]
    fn optional_arg_and_profile_sanitize_strict_schema_sentinels() {
        assert_eq!(optional_arg(&serde_json::json!(""), &[]), None);
        assert_eq!(optional_arg(&serde_json::json!("  "), &[]), None);
        assert_eq!(optional_arg(&serde_json::json!("none"), &[]), None);
        assert_eq!(optional_arg(&serde_json::json!("NONE"), &[]), None);
        assert_eq!(optional_arg(&Value::Null, &[]), None);
        assert_eq!(optional_arg(&serde_json::json!("false"), &["false", "no"]), None);
        assert_eq!(optional_arg(&serde_json::json!("default"), &["default"]), None);
        assert_eq!(optional_arg(&serde_json::json!("auto"), &["false", "no"]), Some("auto"));

        let root = tempfile::tempdir().unwrap();
        assert!(profile(root.path(), "").unwrap().browser);
        assert!(profile(root.path(), "none").unwrap().browser);
        assert!(profile(root.path(), "default").unwrap().browser);
        let explore = profile(root.path(), "explore").unwrap();
        assert!(explore.readonly);
        assert!(profile(root.path(), "nonexistent_custom_role").is_err());
    }
}
