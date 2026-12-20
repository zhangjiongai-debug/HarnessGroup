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
