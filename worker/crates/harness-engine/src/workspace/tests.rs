use super::*;
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn commit(dir: &Path) -> TestResult<String> {
    run_git_with_envs(dir, &["add", "-A"], &[]).await?;
    run_git_with_envs(
        dir,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "test",
        ],
        &[],
    )
    .await?;
    Ok(snapshot::rev_parse(dir, "HEAD").await?)
}

async fn seed() -> TestResult<(TempDir, String)> {
    let repo = tempfile::tempdir()?;
    let dir = repo.path();
    run_git_with_envs(dir, &["init", "-qb", "main"], &[]).await?;
    for (name, bytes) in [
        ("tracked.txt", b"original\n".as_slice()),
        ("before", b"renamed\n"),
        ("delete", b"gone\n"),
        ("tracked.bin", b"old\0bytes"),
        (".gitignore", b"*.ignored\n"),
    ] {
        std::fs::write(dir.join(name), bytes)?;
    }
    let sha = commit(dir).await?;
    Ok((repo, sha))
}

async fn prepare(
    repo: &Path,
    git_ref: &str,
    patch: &str,
) -> Result<PreparedWorkspace, WorkspaceError> {
    let source = WorkspaceSource {
        kind: Some(workspace_source::Kind::Git(GitWorkspace {
            repo_url: repo.to_string_lossy().into_owned(),
            r#ref: git_ref.to_owned(),
            base_diff_patch: patch.to_owned(),
            ..Default::default()
        })),
    };
    PreparedWorkspace::materialize(&Uuid::new_v4().to_string(), Some(&source), &[]).await
}

async fn status(dir: &Path) -> Result<Vec<u8>, WorkspaceError> {
    run_git_with_envs(dir, &["status", "--porcelain=v1", "-z", "-uall"], &[]).await
}

#[tokio::test]
async fn roundtrip_preserves_index_worktree_and_raw_bytes() -> TestResult {
    let (repo, sha) = seed().await?;
    let first = prepare(repo.path(), "main", "").await?;
    let a = &first.workspace_dir;
    std::fs::write(a.join("tracked.txt"), "staged\n")?;
    std::fs::write(a.join("staged.bin"), b"\xff\0\x81")?;
    run_git_with_envs(a, &["add", "tracked.txt", "staged.bin"], &[]).await?;
    run_git_with_envs(a, &["mv", "before", "after name"], &[]).await?;
    std::fs::remove_file(a.join("delete"))?;
    std::fs::create_dir(a.join("new"))?;
    std::fs::write(a.join("private.ignored"), "never transport")?;
    let files = [
        ("new/新增\nfile", b"added".as_slice()),
        ("new/empty", b""),
        ("new/untracked.bin", b"\x80\0\x01"),
        ("new/nonutf8", b"\x80raw\xff\n"),
        ("tracked.bin", b"\xff\0modified\0"),
        ("tracked.txt", b"unstaged\r\n"),
        ("staged.bin", b"\0updated\x81"),
    ];
    for (name, bytes) in files {
        std::fs::write(a.join(name), bytes)?;
    }
    let before = status(a).await?;
    let out = first
        .capture_git_outcome()
        .await?
        .ok_or("missing Git outcome")?;
    assert_eq!(before, status(a).await?);
    let patch = out.uncommitted_diff_patch;
    assert!(patch.contains(&sha) && patch.contains("GIT binary patch"));
    assert!(!patch.contains("never transport"));
    for name in [
        "before",
        "after name",
        "delete",
        "new/新增\nfile",
        "new/empty",
    ] {
        assert!(out.changed_files.iter().any(|path| path == name), "{name}");
    }
    drop(first);

    let second = prepare(repo.path(), "main", &patch).await?;
    let b = &second.workspace_dir;
    assert_eq!(before, status(b).await?);
    for (name, bytes) in files {
        assert_eq!(std::fs::read(b.join(name))?, bytes);
    }
    assert_eq!(std::fs::read(b.join("after name"))?, b"renamed\n");
    assert!(
        !b.join("delete").exists()
            && !b.join("before").exists()
            && !b.join("private.ignored").exists()
    );
    assert_eq!(
        run_git_with_envs(b, &["show", ":tracked.txt"], &[]).await?,
        b"staged\n"
    );
    assert_eq!(
        run_git_with_envs(b, &["show", ":staged.bin"], &[]).await?,
        b"\xff\0\x81"
    );
    assert_eq!(
        patch,
        second
            .capture_git_outcome()
            .await?
            .ok_or("missing second snapshot")?
            .uncommitted_diff_patch
    );
    Ok(())
}

#[tokio::test]
async fn reverting_tracked_text_is_clean_only_after_index_and_worktree_match() -> TestResult {
    let (repo, base) = seed().await?;
    let first = prepare(repo.path(), "main", "").await?;
    std::fs::write(first.workspace_dir.join("tracked.txt"), "edited\n")?;
    let patch = first
        .capture_git_outcome()
        .await?
        .ok_or("missing first capture")?
        .uncommitted_diff_patch;
    drop(first);

    let second = prepare(repo.path(), "main", &patch).await?;
    let file = second.workspace_dir.join("tracked.txt");
    assert_eq!(std::fs::read(&file)?, b"edited\n");
    run_git_with_envs(&second.workspace_dir, &["add", "tracked.txt"], &[]).await?;
    std::fs::write(&file, "original\n")?;
    let staged = second.capture_git_outcome().await?.ok_or("no capture")?;
    assert!(!staged.uncommitted_diff_patch.is_empty());
    assert_eq!(staged.changed_files, ["tracked.txt"]);
    run_git_with_envs(
        &second.workspace_dir,
        &["restore", "--staged", "tracked.txt"],
        &[],
    )
    .await?;
    let clean = second
        .capture_git_outcome()
        .await?
        .ok_or("no clean capture")?;
    assert_eq!(clean.head_sha, base);
    assert!(clean.uncommitted_diff_patch.is_empty() && clean.changed_files.is_empty());
    drop(second);

    let third = prepare(repo.path(), "main", &clean.uncommitted_diff_patch).await?;
    assert_eq!(
        std::fs::read(third.workspace_dir.join("tracked.txt"))?,
        b"original\n"
    );
    assert!(status(&third.workspace_dir).await?.is_empty());
    let scratch = PreparedWorkspace::materialize(&Uuid::new_v4().to_string(), None, &[]).await?;
    assert!(scratch.capture_git_outcome().await?.is_none());
    Ok(())
}

#[tokio::test]
async fn moved_ref_conflicts_even_when_patch_applies_and_original_sha_allows_retry() -> TestResult {
    let (repo, base) = seed().await?;
    let first = prepare(repo.path(), "main", "").await?;
    std::fs::write(first.workspace_dir.join("new.txt"), "snapshot")?;
    let patch = first
        .capture_git_outcome()
        .await?
        .ok_or("missing snapshot")?
        .uncommitted_diff_patch;
    drop(first);
    std::fs::write(repo.path().join("unrelated"), "advance")?;
    let current = commit(repo.path()).await?;
    assert!(matches!(prepare(repo.path(),"main",&patch).await,
        Err(WorkspaceError::Conflict(msg)) if msg.contains(&base) && msg.contains(&current)));
    let retry = prepare(repo.path(), &base, &patch).await?;
    assert_eq!(
        std::fs::read(retry.workspace_dir.join("new.txt"))?,
        b"snapshot"
    );
    std::fs::remove_file(retry.workspace_dir.join("new.txt"))?;
    assert!(retry
        .capture_git_outcome()
        .await?
        .ok_or("missing clean outcome")?
        .uncommitted_diff_patch
        .is_empty());
    let other = tempfile::tempdir()?;
    run_git_with_envs(
        other.path(),
        &["clone", "--", repo.path().to_str().ok_or("path")?, "."],
        &[],
    )
    .await?;
    assert!(matches!(
        prepare(other.path(), &base, &patch).await,
        Err(WorkspaceError::Conflict(_))
    ));
    Ok(())
}

#[tokio::test]
async fn legacy_patch_and_corrupt_snapshot_do_not_silently_lose_changes() -> TestResult {
    let (repo, _) = seed().await?;
    let legacy = "diff --git a/tracked.txt b/tracked.txt\n--- a/tracked.txt\n+++ b/tracked.txt\n@@ -1 +1 @@\n-original\n+changed\n";
    let first = prepare(repo.path(), "main", legacy).await?;
    assert_eq!(
        std::fs::read(first.workspace_dir.join("tracked.txt"))?,
        b"changed\n"
    );
    let patch = first
        .capture_git_outcome()
        .await?
        .ok_or("missing snapshot")?
        .uncommitted_diff_patch;
    let corrupted = patch.replace("+changed", "+tampered");
    assert!(matches!(
        prepare(repo.path(), "main", &corrupted).await,
        Err(WorkspaceError::InvalidSnapshot(_))
    ));
    // A legacy worker must not be able to skip the base check.
    let path = first.runtime_dir.join("legacy.patch");
    std::fs::write(&path, patch)?;
    assert!(run_git_with_envs(
        repo.path(),
        &["apply", "--check", &path.to_string_lossy()],
        &[]
    )
    .await
    .is_err());
    std::fs::rename(
        first.workspace_dir.join(".git"),
        first.runtime_dir.join("lost"),
    )?;
    assert!(first.capture_git_outcome().await.is_err());
    Ok(())
}

#[tokio::test]
async fn unpushed_content_uses_cloned_base_even_when_local_head_changes() -> TestResult {
    let (repo, base) = seed().await?;
    let first = prepare(repo.path(), "main", "").await?;
    std::fs::write(first.workspace_dir.join("local"), b"committed locally")?;
    let local = commit(&first.workspace_dir).await?;
    std::fs::write(first.workspace_dir.join("local"), b"edited after commit")?;
    let out = first
        .capture_git_outcome()
        .await?
        .ok_or("missing outcome")?;
    assert_eq!(out.head_sha, local);
    assert!(out.uncommitted_diff_patch.contains(&base));
    drop(first);
    let next = prepare(repo.path(), "main", &out.uncommitted_diff_patch).await?;
    assert_eq!(
        std::fs::read(next.workspace_dir.join("local"))?,
        b"edited after commit"
    );
    assert_eq!(
        run_git_with_envs(&next.workspace_dir, &["show", ":local"], &[]).await?,
        b"committed locally"
    );
    Ok(())
}

#[tokio::test]
async fn f02_f03_f04_workspace_actions_checkpoint_restore_and_git_lifecycle() -> TestResult {
    use crate::workspace_actions::execute_workspace_action;
    use harness_proto::harness::v1::{
        workspace_source, GitActionKind, GitDeliveryState, RestoreFileTarget, RunGitActionRequest,
        WorkspaceActionKind, WorkspaceActionRequest, WorkspaceSource,
    };

    let (repo, _) = seed().await?;
    let repo_url = repo.path().to_string_lossy().into_owned();
    let make_ws = |patch: String| {
        Some(WorkspaceSource {
            kind: Some(workspace_source::Kind::Git(GitWorkspace {
                repo_url: repo_url.clone(),
                r#ref: "main".into(),
                base_diff_patch: patch,
                ..Default::default()
            })),
        })
    };

    // 1. Capture manual checkpoint of initial repo state.
    let cap_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-cap".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::CaptureCheckpoint as i32,
        workspace: make_ws(String::new()),
        checkpoint_title: "initial".into(),
        ..Default::default()
    })
    .await;
    assert!(cap_resp.ok, "capture failed: {}", cap_resp.error_message);
    let cp = cap_resp.checkpoint.ok_or("missing manual checkpoint")?;
    assert!(cp.workspace_snapshot.contains_key("tracked.txt"));
    assert!(!cap_resp.blobs.is_empty());

    // 2. RestoreFiles writes modified file + creates backup + returns updated R03 patch.
    let edit_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-edit".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::RestoreFiles as i32,
        workspace: make_ws(String::new()),
        restore_targets: vec![RestoreFileTarget {
            relative_path: "tracked.txt".into(),
            delete_file: false,
            content: b"modified via action\n".to_vec(),
            is_executable: false,
        }],
        capture_backup: true,
        checkpoint_title: "before edit".into(),
        ..Default::default()
    })
    .await;
    assert!(edit_resp.ok, "restore failed: {}", edit_resp.error_message);
    assert!(edit_resp.checkpoint.is_some());
    let patch_after_edit = edit_resp
        .git_outcome
        .ok_or("missing git outcome")?
        .uncommitted_diff_patch;
    assert!(!patch_after_edit.is_empty());

    // 3. Git STATUS shows UNCOMMITTED, then STAGE, UNSTAGE, COMMIT -> COMMITTED_UNPUSHED.
    let st_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-st".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::Git as i32,
        workspace: make_ws(patch_after_edit.clone()),
        git_action: Some(RunGitActionRequest {
            session_id: "sess-1".into(),
            action: GitActionKind::Status as i32,
            ..Default::default()
        }),
        ..Default::default()
    })
    .await;
    assert!(st_resp.ok);
    let st = st_resp.git_status.ok_or("missing status")?;
    assert_eq!(st.delivery_state, GitDeliveryState::Uncommitted as i32);
    assert_eq!(st.unstaged.len(), 1);

    let commit_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-commit".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::Git as i32,
        workspace: make_ws(patch_after_edit),
        git_action: Some(RunGitActionRequest {
            session_id: "sess-1".into(),
            action: GitActionKind::Commit as i32,
            commit_message: "feat: f04 commit".into(),
            stage_all_if_empty: true,
            ..Default::default()
        }),
        ..Default::default()
    })
    .await;
    assert!(commit_resp.ok, "commit failed: {}", commit_resp.error_message);
    assert!(!commit_resp.commit_hash.is_empty());
    let st_committed = commit_resp.git_status.ok_or("missing status")?;
    assert_eq!(
        st_committed.delivery_state,
        GitDeliveryState::CommittedUnpushed as i32
    );
    assert_eq!(st_committed.ahead, 1);
    let patch_with_commit = commit_resp
        .git_outcome
        .ok_or("missing outcome")?
        .uncommitted_diff_patch;

    // 4. Commit diff works in a fresh materialized workspace (simulating another worker!).
    let cdiff_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-cdiff".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::Git as i32,
        workspace: make_ws(patch_with_commit.clone()),
        git_action: Some(RunGitActionRequest {
            session_id: "sess-1".into(),
            action: GitActionKind::CommitDiff as i32,
            commit_hash: commit_resp.commit_hash.clone(),
            ..Default::default()
        }),
        ..Default::default()
    })
    .await;
    assert!(cdiff_resp.ok, "commit diff failed: {}", cdiff_resp.error_message);
    assert_eq!(cdiff_resp.diffs.len(), 1);
    assert!(cdiff_resp.diffs[0].unified_diff.contains("+modified via action"));

    // 5. Push to a bare remote succeeds and transitions state to PUSHED with ahead=0.
    let bare = tempfile::tempdir()?;
    run_git_with_envs(bare.path(), &["init", "--bare"], &[]).await?;
    let bare_url = bare.path().to_string_lossy().into_owned();
    run_git_with_envs(repo.path(), &["push", &bare_url, "HEAD:refs/heads/main"], &[]).await?;
    let push_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-push".into(),
        session_id: "sess-1".into(),
        kind: WorkspaceActionKind::Git as i32,
        workspace: Some(WorkspaceSource {
            kind: Some(workspace_source::Kind::Git(GitWorkspace {
                repo_url: bare_url.clone(),
                r#ref: "main".into(),
                base_diff_patch: {
                    // Re-commit on top of bare_url so repo_id matches bare_url
                    let seeded_edit = execute_workspace_action(WorkspaceActionRequest {
                        action_id: "act-re-edit".into(),
                        session_id: "sess-1".into(),
                        kind: WorkspaceActionKind::RestoreFiles as i32,
                        workspace: Some(WorkspaceSource {
                            kind: Some(workspace_source::Kind::Git(GitWorkspace {
                                repo_url: bare_url.clone(),
                                r#ref: "main".into(),
                                ..Default::default()
                            })),
                        }),
                        restore_targets: vec![RestoreFileTarget {
                            relative_path: "tracked.txt".into(),
                            delete_file: false,
                            content: b"pushed content\n".to_vec(),
                            is_executable: false,
                        }],
                        ..Default::default()
                    })
                    .await;
                    let p1 = seeded_edit.git_outcome.ok_or("outcome")?.uncommitted_diff_patch;
                    let seeded_commit = execute_workspace_action(WorkspaceActionRequest {
                        action_id: "act-re-commit".into(),
                        session_id: "sess-1".into(),
                        kind: WorkspaceActionKind::Git as i32,
                        workspace: Some(WorkspaceSource {
                            kind: Some(workspace_source::Kind::Git(GitWorkspace {
                                repo_url: bare_url.clone(),
                                r#ref: "main".into(),
                                base_diff_patch: p1,
                                ..Default::default()
                            })),
                        }),
                        git_action: Some(RunGitActionRequest {
                            session_id: "sess-1".into(),
                            action: GitActionKind::Commit as i32,
                            commit_message: "feat: ready to push".into(),
                            stage_all_if_empty: true,
                            ..Default::default()
                        }),
                        ..Default::default()
                    })
                    .await;
                    seeded_commit.git_outcome.ok_or("outcome")?.uncommitted_diff_patch
                },
                ..Default::default()
            })),
        }),
        git_action: Some(RunGitActionRequest {
            session_id: "sess-1".into(),
            action: GitActionKind::Push as i32,
            target_branch: "main".into(),
            ..Default::default()
        }),
        ..Default::default()
    })
    .await;
    assert!(push_resp.ok, "push failed: {}", push_resp.error_message);
    let st_pushed = push_resp.git_status.ok_or("missing pushed status")?;
    assert_eq!(st_pushed.delivery_state, GitDeliveryState::Pushed as i32);
    assert_eq!(st_pushed.ahead, 0);

    // 6. Scratch git init works when workspace is empty_scratch.
    let init_resp = execute_workspace_action(WorkspaceActionRequest {
        action_id: "act-init".into(),
        session_id: "sess-scratch".into(),
        kind: WorkspaceActionKind::Git as i32,
        workspace: Some(WorkspaceSource {
            kind: Some(workspace_source::Kind::EmptyScratch(true)),
        }),
        git_action: Some(RunGitActionRequest {
            session_id: "sess-scratch".into(),
            action: GitActionKind::Init as i32,
            ..Default::default()
        }),
        ..Default::default()
    })
    .await;
    assert!(init_resp.ok, "init failed: {}", init_resp.error_message);
    assert!(init_resp.git_status.ok_or("status")?.is_repo);
    assert!(init_resp.has_git_update);
    Ok(())
}
