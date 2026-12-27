//! Stateless worker execution of synchronous workspace actions (F02/F03/F04):
//! - Manual checkpoint capture
//! - Single-file, multi-file, and checkpoint restore with pre-restore backup + R03 snapshot update
//! - User-facing Git operations (init, status, stage, unstage, discard with backup, commit, diff, commit_diff, pull, push)

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use harness_proto::harness::v1::{
    FileUnifiedDiff, GitActionKind, GitCommitItem, GitDeliveryState, GitFileItem, GitWorkspace,
    GitWorkspaceStatus, RestoreFileTarget, RunGitActionRequest, WorkspaceActionKind,
    WorkspaceActionRequest, WorkspaceActionResponse,
};
use harness_tools::checkpoints::{
    checked_workspace_path, compute_unified_diff, is_binary_bytes, CheckpointTracker,
    EXCLUDED_DIRECTORIES,
};
use harness_tools::EphemeralGitHubAuth;
use uuid::Uuid;

use crate::workspace::{
    count_ahead_commits, git_text, prepare_git_cred_envs, run_git_with_envs, snapshot,
    PreparedWorkspace,
};

pub async fn execute_workspace_action(req: WorkspaceActionRequest) -> WorkspaceActionResponse {
    let action_id = req.action_id.clone();
    match execute_inner(req).await {
        Ok(mut resp) => {
            resp.action_id = action_id;
            resp.ok = true;
            resp
        }
        Err(msg) => WorkspaceActionResponse {
            action_id,
            ok: false,
            error_message: msg,
            ..Default::default()
        },
    }
}

async fn execute_inner(req: WorkspaceActionRequest) -> Result<WorkspaceActionResponse, String> {
    if req.session_id == crate::acp::ACP_PROBE_SESSION_ID {
        let json = crate::acp::handle_probe_action(&req.checkpoint_title).await?;
        return Ok(WorkspaceActionResponse {
            git_message: json,
            ..Default::default()
        });
    }
    let run_tag = format!("act-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let mut prepared = PreparedWorkspace::materialize(&run_tag, req.workspace.as_ref(), &[])
        .await
        .map_err(|e| e.to_string())?;

    let gh_auth = EphemeralGitHubAuth::new(
        req.github_access_token.clone(),
        req.github_bot_name.clone(),
        req.github_bot_email.clone(),
    );

    let kind = WorkspaceActionKind::try_from(req.kind).unwrap_or(WorkspaceActionKind::Unspecified);
    match kind {
        WorkspaceActionKind::CaptureCheckpoint => {
            let tracker = CheckpointTracker::new(
                prepared.workspace_dir.clone(),
                &prepared.runtime_dir,
                req.session_id.clone(),
                String::new(),
                "user".to_string(),
                true,
            );
            let (cp, blobs) = tracker.capture_manual_checkpoint(&req.checkpoint_title);
            let uploaded: std::collections::HashSet<&str> = blobs
                .iter()
                .map(|b| b.sha256.as_str())
                .collect();
            let missing = cp
                .workspace_snapshot
                .values()
                .filter(|s| {
                    s.state() == harness_proto::harness::v1::SnapshotState::Captured
                        && !s.sha256.is_empty()
                        && !uploaded.contains(s.sha256.as_str())
                })
                .count();
            if missing > 0 {
                return Err(format!(
                    "手动检查点包含过多未去重文件内容（有 {missing} 个文件因超出单次传输上限被截断），未保存不完整的快照"
                ));
            }
            Ok(WorkspaceActionResponse {
                checkpoint: Some(cp),
                blobs,
                ..Default::default()
            })
        }
        WorkspaceActionKind::RestoreFiles => {
            handle_restore_files(&prepared, &req).await
        }
        WorkspaceActionKind::Git => {
            let git_req = req
                .git_action
                .clone()
                .ok_or_else(|| "missing git_action payload".to_string())?;
            handle_git_action(&mut prepared, &req, &git_req, gh_auth.as_ref()).await
        }
        WorkspaceActionKind::Unspecified => Err("unspecified workspace action kind".to_string()),
    }
}

async fn handle_restore_files(
    prepared: &PreparedWorkspace,
    req: &WorkspaceActionRequest,
) -> Result<WorkspaceActionResponse, String> {
    let tracker = CheckpointTracker::new(
        prepared.workspace_dir.clone(),
        &prepared.runtime_dir,
        req.session_id.clone(),
        String::new(),
        "system".to_string(),
        true,
    );

    // Validate all targets before mutating disk.
    let mut validated: Vec<(PathBuf, &RestoreFileTarget)> = Vec::with_capacity(req.restore_targets.len());
    let mut rel_paths: Vec<String> = Vec::with_capacity(req.restore_targets.len());
    for target in &req.restore_targets {
        let rel = checked_workspace_path(&prepared.workspace_dir, &target.relative_path)?;
        rel_paths.push(target.relative_path.clone());
        validated.push((rel, target));
    }

    let (backup_cp, backup_blobs) = if req.capture_backup && !rel_paths.is_empty() {
        let note = if req.checkpoint_title.trim().is_empty() {
            "回滚前自动备份".to_string()
        } else {
            req.checkpoint_title.clone()
        };
        tracker.capture_backup_checkpoint(&rel_paths, &note)?
    } else {
        (None, Vec::new())
    };

    let mut restored = Vec::new();
    let mut deleted = Vec::new();
    for (rel, target) in validated {
        let dest = prepared.workspace_dir.join(&rel);
        let rel_str = target.relative_path.clone();
        if target.delete_file {
            if dest.exists() {
                std::fs::remove_file(&dest)
                    .map_err(|e| format!("failed to remove '{rel_str}': {e}"))?;
                deleted.push(rel_str);
            }
        } else {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create parent dir for '{rel_str}': {e}"))?;
            }
            std::fs::write(&dest, &target.content)
                .map_err(|e| format!("failed to write '{rel_str}': {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if target.is_executable { 0o755 } else { 0o644 };
                let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(mode));
            }
            restored.push(rel_str);
        }
    }

    let git_outcome = prepared
        .capture_git_outcome()
        .await
        .map_err(|e| e.to_string())?;
    Ok(WorkspaceActionResponse {
        has_git_update: git_outcome.is_some(),
        git_outcome,
        checkpoint: backup_cp,
        blobs: backup_blobs,
        restored_files: restored,
        deleted_files: deleted,
        ..Default::default()
    })
}

async fn handle_git_action(
    prepared: &mut PreparedWorkspace,
    req: &WorkspaceActionRequest,
    git_req: &RunGitActionRequest,
    gh_auth: Option<&EphemeralGitHubAuth>,
) -> Result<WorkspaceActionResponse, String> {
    let dir = prepared.workspace_dir.clone();
    let action = GitActionKind::try_from(git_req.action).unwrap_or(GitActionKind::Unspecified);

    for path in &git_req.paths {
        checked_workspace_path(&dir, path)?;
    }
    match action {
        GitActionKind::Status => {
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                git_status: Some(st),
                ..Default::default()
            })
        }
        GitActionKind::Init => {
            run_git_with_envs(&dir, &["init"], &[])
                .await
                .map_err(|e| e.to_string())?;
            prepared.mark_scratch_git_initialized();
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: "已初始化 Git 仓库".to_string(),
                ..Default::default()
            })
        }
        GitActionKind::Stage => {
            ensure_git_repo(&dir)?;
            if git_req.all || git_req.paths.is_empty() {
                run_git_with_envs(&dir, &["add", "-A"], &[])
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                let mut args: Vec<&str> = vec!["--literal-pathspecs", "add", "--"];
                let safe_paths = git_req.paths.clone();
                for p in &safe_paths {
                    args.push(p.as_str());
                }
                run_git_with_envs(&dir, &args, &[])
                    .await
                    .map_err(|e| e.to_string())?;
            }
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: "已暂存更改".to_string(),
                ..Default::default()
            })
        }
        GitActionKind::Unstage => {
            ensure_git_repo(&dir)?;
            let has_head = snapshot::rev_parse(&dir, "HEAD").await.is_ok();
            if git_req.all || git_req.paths.is_empty() {
                let args: &[&str] = if has_head {
                    &["reset", "HEAD"]
                } else {
                    &["rm", "--cached", "-r", "."]
                };
                run_git_with_envs(&dir, args, &[])
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                let safe_paths = git_req.paths.clone();
                let mut args: Vec<&str> = if has_head {
                    vec!["--literal-pathspecs", "reset", "HEAD", "--"]
                } else {
                    vec!["--literal-pathspecs", "rm", "--cached", "-r", "--"]
                };
                for p in &safe_paths {
                    args.push(p.as_str());
                }
                run_git_with_envs(&dir, &args, &[])
                    .await
                    .map_err(|e| e.to_string())?;
            }
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: "已取消暂存".to_string(),
                ..Default::default()
            })
        }
        GitActionKind::Discard => {
            ensure_git_repo(&dir)?;
            if git_req.paths.is_empty() {
                return Err("请指定要放弃改动的文件路径".to_string());
            }
            let safe_paths = git_req.paths.clone();
            let tracker = CheckpointTracker::new(
                dir.clone(),
                &prepared.runtime_dir,
                req.session_id.clone(),
                String::new(),
                "system".to_string(),
                true,
            );
            let note = if safe_paths.len() == 1 {
                format!("Git 放弃改动（{}）前自动备份", safe_paths[0])
            } else {
                format!("Git 放弃 {} 个文件改动前自动备份", safe_paths.len())
            };
            let (backup_cp, backup_blobs) =
                tracker.capture_backup_checkpoint(&safe_paths, &note)?;

            // Identify untracked paths via porcelain status so untracked files are deleted and tracked files checked out.
            let porcelain = run_git_with_envs(
                &dir,
                &[
                    "-c",
                    "core.quotePath=false",
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--no-renames",
                    "-uall",
                ],
                &[],
            )
            .await
            .map_err(|e| e.to_string())?;
            let porcelain = String::from_utf8(porcelain).map_err(|e| e.to_string())?;
            let mut untracked = HashSet::new();
            for line in porcelain.split('\0') {
                if let Some(rest) = line.strip_prefix("?? ") {
                    untracked.insert(rest.to_string());
                }
            }
            for rel in &safe_paths {
                if untracked.contains(rel) {
                    let full = dir.join(rel);
                    if full.exists() {
                        std::fs::remove_file(&full)
                            .map_err(|e| format!("删除未跟踪文件 '{rel}' 失败: {e}"))?;
                    }
                } else {
                    run_git_with_envs(&dir, &["--literal-pathspecs", "checkout", "--", rel], &[])
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }

            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                checkpoint: backup_cp,
                blobs: backup_blobs,
                git_status: Some(st),
                git_message: format!("已放弃 {} 个文件的改动（已自动保存检查点备份）", safe_paths.len()),
                ..Default::default()
            })
        }
        GitActionKind::Commit => {
            ensure_git_repo(&dir)?;
            let msg = git_req.commit_message.trim();
            if msg.is_empty() {
                return Err("请填写提交说明（Commit Message）".to_string());
            }
            if git_req.stage_all_if_empty {
                let staged = git_text(&dir, &["diff", "--cached", "--name-only"], &[])
                    .await
                    .unwrap_or_default();
                if staged.trim().is_empty() {
                    run_git_with_envs(&dir, &["add", "-A"], &[])
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            let envs = build_git_env(&prepared.runtime_dir, prepared.git_info().map(|g| &g.config), gh_auth)?;
            let has_name = git_text(&dir, &["config", "user.name"], &envs.0)
                .await
                .is_ok_and(|s| !s.is_empty());
            let has_email = git_text(&dir, &["config", "user.email"], &envs.0)
                .await
                .is_ok_and(|s| !s.is_empty());
            let mut args: Vec<&str> = Vec::new();
            if !has_name {
                args.extend(["-c", "user.name=HarnessGroup"]);
            }
            if !has_email {
                args.extend(["-c", "user.email=harness@localhost"]);
            }
            args.extend(["commit", "-m", msg]);
            let out_bytes = run_git_with_envs(&dir, &args, &envs.0)
                .await
                .map_err(|e| redact_err(e.to_string(), gh_auth))?;
            let summary = String::from_utf8_lossy(&out_bytes)
                .lines()
                .next()
                .unwrap_or("提交成功")
                .trim()
                .to_string();
            let commit_hash = snapshot::rev_parse(&dir, "HEAD").await.unwrap_or_default();
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: summary,
                commit_hash,
                ..Default::default()
            })
        }
        GitActionKind::Diff => {
            ensure_git_repo(&dir)?;
            let raw_path = git_req
                .paths
                .first()
                .ok_or_else(|| "path is required for diff".to_string())?;
            let rel = raw_path.clone();
            let mut args = vec![
                "--literal-pathspecs",
                "-c",
                "core.quotePath=false",
                "diff",
                "--no-color",
                "-U3",
            ];
            if git_req.staged {
                args.push("--cached");
            }
            args.extend(["--", rel.as_str()]);
            let out_bytes = run_git_with_envs(&dir, &args, &[])
                .await
                .map_err(|e| e.to_string())?;
            let patch = String::from_utf8_lossy(&out_bytes).to_string();
            let diffs = if patch.trim().is_empty() && !git_req.staged {
                // Only synthesize an empty-baseline diff when git confirms the file is untracked (item 30).
                let untracked_out = run_git_with_envs(
                    &dir,
                    &[
                        "-c",
                        "core.quotePath=false",
                        "ls-files",
                        "--others",
                        "--exclude-standard",
                        "--",
                        rel.as_str(),
                    ],
                    &[],
                )
                .await
                .unwrap_or_default();
                let is_untracked = !String::from_utf8_lossy(&untracked_out).trim().is_empty();
                let full = dir.join(&rel);
                if is_untracked && full.is_file() {
                    let data = std::fs::read(&full).map_err(|e| e.to_string())?;
                    let (unified, added, removed, binary) =
                        compute_unified_diff(&rel, None, Some(&data));
                    vec![FileUnifiedDiff {
                        path: rel,
                        old_path: String::new(),
                        change_kind: "created".to_string(),
                        is_binary: binary,
                        added_lines: added,
                        removed_lines: removed,
                        unified_diff: unified,
                        truncated: false,
                    }]
                } else {
                    Vec::new()
                }
            } else {
                parse_git_patch_to_diffs(&patch, Some(&rel))
            };
            Ok(WorkspaceActionResponse {
                diffs,
                ..Default::default()
            })
        }
        GitActionKind::CommitDiff => {
            ensure_git_repo(&dir)?;
            let hash = git_req.commit_hash.trim();
            if hash.is_empty() || hash.starts_with('-') {
                return Err("invalid commit_hash".to_string());
            }
            let out_bytes = run_git_with_envs(
                &dir,
                &["-c", "core.quotePath=false", "show", "--no-color", "--format=", "-U3", hash],
                &[],
            )
            .await
            .map_err(|e| e.to_string())?;
            let patch = String::from_utf8_lossy(&out_bytes);
            let diffs = parse_git_patch_to_diffs(&patch, None);
            Ok(WorkspaceActionResponse {
                diffs,
                ..Default::default()
            })
        }
        GitActionKind::Pull => {
            ensure_git_repo(&dir)?;
            let envs = build_git_env(&prepared.runtime_dir, prepared.git_info().map(|g| &g.config), gh_auth)?;
            let out_bytes = run_git_with_envs(&dir, &["pull", "--ff-only"], &envs.0)
                .await
                .map_err(|e| redact_err(e.to_string(), gh_auth))?;
            // After a successful fast-forward pull, update base to remote tracking tip if available.
            if let Ok(upstream_sha) = snapshot::rev_parse(&dir, "@{u}").await {
                prepared.set_git_base(upstream_sha);
            } else if let Ok(head_sha) = snapshot::rev_parse(&dir, "HEAD").await {
                prepared.set_git_base(head_sha);
            }
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let st = collect_git_status(prepared).await?;
            let text = String::from_utf8_lossy(&out_bytes).trim().to_string();
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: if text.is_empty() {
                    "已拉取最新提交".to_string()
                } else {
                    text
                },
                ..Default::default()
            })
        }
        GitActionKind::Push => {
            ensure_git_repo(&dir)?;
            let envs = build_git_env(&prepared.runtime_dir, prepared.git_info().map(|g| &g.config), gh_auth)?;
            let target = git_req.target_branch.trim().trim_start_matches("refs/heads/");
            let branch_now = git_text(&dir, &["rev-parse", "--abbrev-ref", "HEAD"], &[])
                .await
                .unwrap_or_default();
            let push_target = if !target.is_empty() {
                target.to_string()
            } else if !branch_now.is_empty() && branch_now != "HEAD" {
                branch_now.clone()
            } else {
                String::new()
            };
            let push_res = if !push_target.is_empty() {
                let refspec = format!("HEAD:{push_target}");
                run_git_with_envs(&dir, &["push", "origin", &refspec], &envs.0).await
            } else {
                run_git_with_envs(&dir, &["push"], &envs.0).await
            };
            let out_bytes = push_res.map_err(|e| redact_err(e.to_string(), gh_auth))?;
            // Push succeeded: advance base to HEAD if we pushed the current branch.
            if let Ok(head_sha) = snapshot::rev_parse(&dir, "HEAD").await {
                if push_target.is_empty() || push_target == branch_now {
                    prepared.set_git_base(head_sha);
                }
            }
            let outcome = prepared
                .capture_git_outcome()
                .await
                .map_err(|e| e.to_string())?;
            let mut st = collect_git_status(prepared).await?;
            if st.ahead == 0 && !st.has_uncommitted_changes {
                st.delivery_state = GitDeliveryState::Pushed as i32;
            }
            let text = String::from_utf8_lossy(&out_bytes).trim().to_string();
            Ok(WorkspaceActionResponse {
                has_git_update: true,
                git_outcome: outcome,
                git_status: Some(st),
                git_message: if text.is_empty() {
                    "推送成功".to_string()
                } else {
                    text
                },
                ..Default::default()
            })
        }
        GitActionKind::Unspecified => Err("unspecified git action".to_string()),
    }
}

fn ensure_git_repo(dir: &Path) -> Result<(), String> {
    if !dir.join(".git").is_dir() {
        return Err("当前工作区尚未初始化 Git 仓库".to_string());
    }
    Ok(())
}

fn build_git_env(
    runtime_dir: &Path,
    git_cfg: Option<&GitWorkspace>,
    gh_auth: Option<&EphemeralGitHubAuth>,
) -> Result<(Vec<(String, String)>, Option<crate::workspace::EphemeralFilesGuard>), String> {
    let mut envs = vec![("GIT_TERMINAL_PROMPT".to_string(), "0".to_string())];
    let mut guard = None;
    if let Some(cfg) = git_cfg {
        let (cred_envs, g) = prepare_git_cred_envs(runtime_dir, cfg).map_err(|e| e.to_string())?;
        envs = cred_envs;
        guard = Some(g);
    }
    if let Some(gh) = gh_auth {
        envs.extend(gh.subprocess_env());
    }
    Ok((envs, guard))
}

fn redact_err(msg: String, gh_auth: Option<&EphemeralGitHubAuth>) -> String {
    gh_auth.map_or(msg.clone(), |g| g.redact(&msg))
}

async fn collect_git_status(prepared: &PreparedWorkspace) -> Result<GitWorkspaceStatus, String> {
    let dir = &prepared.workspace_dir;
    if !dir.join(".git").is_dir() {
        return Ok(GitWorkspaceStatus {
            is_repo: false,
            delivery_state: GitDeliveryState::NotARepo as i32,
            ..Default::default()
        });
    }

    let base_sha = prepared
        .git_info()
        .map(|g| g.base.clone())
        .unwrap_or_default();
    let head_sha = snapshot::rev_parse(dir, "HEAD").await.unwrap_or_default();

    let porcelain = run_git_with_envs(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "status",
            "--porcelain=v1",
            "-z",
            "-b",
            "-uall",
        ],
        &[],
    )
    .await
    .map_err(|e| e.to_string())?;
    let porcelain = String::from_utf8(porcelain).map_err(|e| e.to_string())?;
    let staged_num = git_numstat(dir, true).await?;
    let unstaged_num = git_numstat(dir, false).await?;
    let log_raw = git_text(
        dir,
        &["log", "-n", "15", "--pretty=format:%H%x1f%h%x1f%an%x1f%ar%x1f%s"],
        &[],
    )
    .await
    .unwrap_or_default();

    let mut st = parse_porcelain(&porcelain, &staged_num, &unstaged_num, dir);
    st.is_repo = true;
    st.head_sha = head_sha.clone();
    st.base_sha = base_sha.clone();

    let computed_ahead = count_ahead_commits(dir, &base_sha, &head_sha).await;
    if computed_ahead > st.ahead {
        st.ahead = computed_ahead;
    }

    // Collect unpushed commit hashes so recent_commits can mark each commit clearly.
    let mut unpushed_hashes = HashSet::new();
    if st.ahead > 0 && !head_sha.is_empty() {
        let range = if base_sha.is_empty() {
            "HEAD".to_string()
        } else {
            format!("{base_sha}..HEAD")
        };
        if let Ok(list) = git_text(dir, &["rev-list", &range], &[]).await {
            for h in list.lines() {
                unpushed_hashes.insert(h.trim().to_string());
            }
        }
    }
    st.recent_commits = parse_commits(&log_raw, &unpushed_hashes);
    st.has_uncommitted_changes = !st.staged.is_empty() || !st.unstaged.is_empty();
    st.delivery_state = if st.has_uncommitted_changes {
        GitDeliveryState::Uncommitted as i32
    } else if st.ahead > 0 {
        GitDeliveryState::CommittedUnpushed as i32
    } else if !base_sha.is_empty() && !head_sha.is_empty() && head_sha == base_sha {
        GitDeliveryState::Clean as i32
    } else {
        GitDeliveryState::Clean as i32
    };
    Ok(st)
}

async fn git_numstat(dir: &Path, staged: bool) -> Result<HashMap<String, (i32, i32)>, String> {
    let mut args = vec!["diff", "--numstat", "-z"];
    if staged {
        args.push("--cached");
    }
    let bytes = run_git_with_envs(dir, &args, &[])
        .await
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let mut records = text.split('\0');
    let mut map = HashMap::new();
    while let Some(line) = records.next() {
        let mut cols = line.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        // With -z a rename is encoded as an empty path, old path, new path.
        let path = if path.is_empty() {
            records.nth(1).unwrap_or_default()
        } else {
            path
        };
        map.insert(
            path.to_owned(),
            (a.parse().unwrap_or(0), r.parse().unwrap_or(0)),
        );
    }
    Ok(map)
}

fn parse_porcelain(
    text: &str,
    staged_stats: &HashMap<String, (i32, i32)>,
    unstaged_stats: &HashMap<String, (i32, i32)>,
    repo_root: &Path,
) -> GitWorkspaceStatus {
    let mut st = GitWorkspaceStatus::default();
    let mut records = text.split('\0');
    while let Some(line) = records.next() {
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix("## ") {
            let mut branch_part = header;
            if let Some((left, right)) = header.split_once(" [") {
                branch_part = left;
                let meta = right.trim_end_matches(']');
                for piece in meta.split(',').map(str::trim) {
                    if let Some(v) = piece.strip_prefix("ahead ") {
                        st.ahead = v.parse().unwrap_or(0);
                    } else if let Some(v) = piece.strip_prefix("behind ") {
                        st.behind = v.parse().unwrap_or(0);
                    }
                }
            }
            if let Some((b, u)) = branch_part.split_once("...") {
                st.branch = b.to_string();
                st.upstream = u.to_string();
            } else if let Some(b) = branch_part.strip_prefix("No commits yet on ") {
                st.branch = b.to_string();
            } else {
                st.branch = branch_part.to_string();
            }
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.len() < 4 {
            continue;
        }
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let raw_path = &line[3..];
        let orig_path = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            records.next().unwrap_or_default().to_owned()
        } else {
            String::new()
        };
        let path = raw_path.to_owned();

        if x == '?' && y == '?' {
            let first_comp = path.split('/').next().unwrap_or(&path);
            if EXCLUDED_DIRECTORIES.contains(&first_comp) || first_comp == ".scheduled_tasks.json" {
                continue;
            }
            let full = repo_root.join(&path);
            let added_lines = std::fs::read(&full)
                .ok()
                .filter(|d| d.len() <= 500_000 && !is_binary_bytes(d))
                .and_then(|d| String::from_utf8(d).ok())
                .map(|s| s.lines().count() as i32)
                .unwrap_or(0);
            st.unstaged.push(GitFileItem {
                path,
                orig_path,
                status_code: "?".to_string(),
                staged: false,
                added_lines,
                removed_lines: 0,
            });
            continue;
        }

        if x != ' ' && x != '?' {
            let (a, r) = staged_stats.get(&path).copied().unwrap_or((0, 0));
            st.staged.push(GitFileItem {
                path: path.clone(),
                orig_path: orig_path.clone(),
                status_code: x.to_string(),
                staged: true,
                added_lines: a,
                removed_lines: r,
            });
        }
        if y != ' ' && y != '?' {
            let (a, r) = unstaged_stats.get(&path).copied().unwrap_or((0, 0));
            st.unstaged.push(GitFileItem {
                path,
                orig_path,
                status_code: y.to_string(),
                staged: false,
                added_lines: a,
                removed_lines: r,
            });
        }
    }
    st
}

fn parse_commits(text: &str, unpushed: &HashSet<String>) -> Vec<GitCommitItem> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\u{001f}').collect();
        if parts.len() < 5 {
            continue;
        }
        let hash = parts[0].to_string();
        let is_unpushed = unpushed.contains(&hash);
        out.push(GitCommitItem {
            hash,
            short_hash: parts[1].to_string(),
            author: parts[2].to_string(),
            relative_date: parts[3].to_string(),
            subject: parts[4].to_string(),
            unpushed: is_unpushed,
        });
    }
    out
}

fn parse_git_patch_to_diffs(patch: &str, fallback_path: Option<&str>) -> Vec<FileUnifiedDiff> {
    let trimmed = patch.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut files: Vec<FileUnifiedDiff> = Vec::new();
    let mut current: Option<FileUnifiedDiff> = None;
    let mut buf = String::new();
    let mut in_hunk = false;

    let flush = |cur: &mut Option<FileUnifiedDiff>, buf: &mut String, files: &mut Vec<FileUnifiedDiff>| {
        if let Some(mut f) = cur.take() {
            f.unified_diff = std::mem::take(buf);
            files.push(f);
        }
    };

    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush(&mut current, &mut buf, &mut files);
            in_hunk = false;
            let (old_p, new_p) = parse_diff_git_header(rest);
            let path = fallback_path
                .map(str::to_string)
                .or(new_p)
                .unwrap_or_else(|| "unknown".to_string());
            let old_path = old_p.filter(|o| o != &path).unwrap_or_default();
            current = Some(FileUnifiedDiff {
                path,
                old_path,
                change_kind: "modified".to_string(),
                ..Default::default()
            });
            buf.push_str(line);
            buf.push('\n');
            continue;
        }
        if current.is_none() {
            current = Some(FileUnifiedDiff {
                path: fallback_path.unwrap_or("unknown").to_string(),
                change_kind: "modified".to_string(),
                ..Default::default()
            });
        }
        if let Some(ref mut f) = current {
            if !in_hunk {
                if line.starts_with("new file mode") {
                    f.change_kind = "created".to_string();
                } else if line.starts_with("deleted file mode") {
                    f.change_kind = "deleted".to_string();
                } else if let Some(r) = line.strip_prefix("rename from ") {
                    f.change_kind = "renamed".to_string();
                    f.old_path = r.to_string();
                } else if let Some(r) = line.strip_prefix("rename to ") {
                    f.change_kind = "renamed".to_string();
                    f.path = r.to_string();
                } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch")
                {
                    f.is_binary = true;
                }
            }
            if line.starts_with("@@ ") {
                in_hunk = true;
            } else if in_hunk {
                if line.starts_with('+') && !line.starts_with("+++ ") {
                    f.added_lines += 1;
                } else if line.starts_with('-') && !line.starts_with("--- ") {
                    f.removed_lines += 1;
                }
            }
            if buf.len() < 128 * 1024 {
                buf.push_str(line);
                buf.push('\n');
            } else {
                f.truncated = true;
            }
        }
    }
    flush(&mut current, &mut buf, &mut files);
    files
}

fn parse_diff_git_header(body: &str) -> (Option<String>, Option<String>) {
    if let Some((left, right)) = body.split_once(" b/") {
        let mut l = left.trim_matches('"');
        let r = right.trim_matches('"');
        if let Some(stripped) = l.strip_prefix("a/") {
            l = stripped;
        }
        return (Some(l.to_string()), Some(r.to_string()));
    }
    (None, None)
}

#[cfg(all(test, unix))]
mod path_tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[tokio::test]
    async fn spaces_survive_backup_restore_and_literal_git_actions() -> Result<(), String> {
        let mut prepared = PreparedWorkspace::materialize("paths", None, &[])
            .await
            .map_err(|e| e.to_string())?;
        let dir = prepared.workspace_dir.clone();
        let neighbor = dir.join("notes.txt");
        std::fs::write(&neighbor, "untouched").map_err(|e| e.to_string())?;
        std::fs::set_permissions(&neighbor, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        run_git_with_envs(&dir, &["init"], &[])
            .await
            .map_err(|e| e.to_string())?;
        prepared.mark_scratch_git_initialized();
        for name in [" notes.txt", "notes.txt ", " * "] {
            let file = dir.join(name);
            std::fs::write(&file, "old").map_err(|e| e.to_string())?;
            let req = WorkspaceActionRequest {
                capture_backup: true,
                restore_targets: vec![RestoreFileTarget {
                    relative_path: name.into(),
                    content: b"new".to_vec(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let result = handle_restore_files(&prepared, &req).await?;
            assert_eq!(
                result.checkpoint.ok_or("backup")?.changes[0].relative_path,
                name
            );
            assert_eq!(result.blobs[0].content, b"old");
            assert_eq!(std::fs::read(&file).map_err(|e| e.to_string())?, b"new");
            for action in [
                GitActionKind::Stage,
                GitActionKind::Unstage,
                GitActionKind::Discard,
            ] {
                let result = handle_git_action(
                    &mut prepared,
                    &req,
                    &RunGitActionRequest {
                        action: action as i32,
                        paths: vec![name.into()],
                        ..Default::default()
                    },
                    None,
                )
                .await?;
                if action == GitActionKind::Stage {
                    let staged = result.git_status.ok_or("status")?.staged;
                    assert_eq!(staged.len(), 1);
                    assert_eq!(staged[0].path, name);
                }
            }
            assert!(!file.exists());
        }
        let outside = tempfile::tempdir().map_err(|e| e.to_string())?;
        symlink(outside.path(), dir.join("link")).map_err(|e| e.to_string())?;
        let bad = WorkspaceActionRequest {
            restore_targets: ["notes.txt", "link/escape"]
                .iter()
                .map(|p| RestoreFileTarget {
                    relative_path: p.to_string(),
                    content: vec![0],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        assert!(handle_restore_files(&prepared, &bad).await.is_err());
        assert!(!outside.path().join("escape").exists());
        assert_eq!(
            std::fs::read(&neighbor).map_err(|e| e.to_string())?,
            b"untouched"
        );
        assert_eq!(
            neighbor
                .metadata()
                .map_err(|e| e.to_string())?
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        Ok(())
    }
}
