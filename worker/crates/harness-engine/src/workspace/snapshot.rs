//! The session already transports a UTF-8 patch. Keep the diff readable, but
//! mark index (S) and worktree (W) lines so a pre-snapshot worker's plain
//! "git apply" fails closed instead of bypassing the base check. Lowercase
//! markers carry base64 for patch lines that aren't UTF-8.
use super::{git_text, run_git_with_envs, EphemeralFilesGuard, GitWorkspace, WorkspaceError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path};
use uuid::Uuid;

const PREFIX: &str = "HarnessGroup-Git-v1 ";
// Leave room for history, images and tool output in the 64 MiB tunnel frame.
const MAX_PATCH_BYTES: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Header {
    base: String,
    repo: String,
    index: String,
    worktree: String,
}

fn repo_id(git: &GitWorkspace) -> String {
    format!("{:x}", Sha256::digest(git.repo_url.trim().as_bytes()))
}

pub(super) async fn rev_parse(dir: &Path, rev: &str) -> Result<String, WorkspaceError> {
    git_text(dir, &["rev-parse", "--verify", rev], &[]).await
}

async fn trees(dir: &Path, runtime: &Path) -> Result<(String, String), WorkspaceError> {
    // Seed from the actual index so even force-added ignored files are tracked.
    // Stage all other changes only in a private index outside the worktree.
    let index = git_text(dir, &["write-tree"], &[]).await?;
    let path = runtime.join(format!("index-{}", Uuid::new_v4().simple()));
    let env = [("GIT_INDEX_FILE".into(), path.to_string_lossy().into_owned())];
    let _guard = EphemeralFilesGuard(vec![path]);
    run_git_with_envs(dir, &["read-tree", &index], &env).await?;
    run_git_with_envs(dir, &["add", "-A", "--", "."], &env).await?;
    let worktree = git_text(dir, &["write-tree"], &env).await?;
    Ok((index, worktree))
}

pub(super) async fn capture(
    dir: &Path,
    runtime: &Path,
    git: &GitWorkspace,
    base: &str,
) -> Result<(String, Vec<String>), WorkspaceError> {
    let (index, worktree) = trees(dir, runtime).await?;
    let header = Header {
        base: base.to_owned(),
        repo: repo_id(git),
        index,
        worktree,
    };
    let base_tree = rev_parse(dir, &format!("{base}^{{tree}}")).await?;
    if base_tree == header.index && header.index == header.worktree {
        return Ok((String::new(), Vec::new()));
    }

    let mut patch = format!(
        "{PREFIX}{}\n",
        serde_json::to_string(&header).map_err(invalid)?
    );
    let mut files = BTreeSet::new();
    for (mark, from, to) in [
        ('S', &base_tree, &header.index),
        ('W', &header.index, &header.worktree),
    ] {
        if from == to {
            continue;
        }
        let names = run_git_with_envs(
            dir,
            &["diff", "--name-only", "--no-renames", "-z", from, to, "--"],
            &[],
        )
        .await?;
        for name in names.split(|b| *b == 0).filter(|name| !name.is_empty()) {
            files.insert(String::from_utf8_lossy(name).into_owned());
        }
        // Check the size before loading a potentially large binary diff into memory.
        let path = runtime.join(format!("diff-{}", Uuid::new_v4().simple()));
        let _guard = EphemeralFilesGuard(vec![path.clone()]);
        run_git_with_envs(
            dir,
            &[
                "diff",
                &format!("--output={}", path.display()),
                "--unified=3",
                "--binary",
                "--full-index",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--find-renames",
                "--ignore-submodules=none",
                from,
                to,
                "--",
            ],
            &[],
        )
        .await?;
        let size = tokio::fs::metadata(&path).await?.len();
        if size == 0 {
            return Err(invalid("两个不同的 Git 树未生成有效补丁"));
        }
        if size > (MAX_PATCH_BYTES - patch.len()) as u64 {
            return Err(invalid("变更集超过 32 MiB，请缩小变更范围"));
        }
        let diff = tokio::fs::read(&path).await?;
        for line in diff.split_inclusive(|b| *b == b'\n') {
            if let Ok(text) = std::str::from_utf8(line) {
                patch.push(mark);
                patch.push(' ');
                patch.push_str(text);
            } else {
                patch.push(mark.to_ascii_lowercase());
                patch.push(' ');
                STANDARD.encode_string(line, &mut patch);
                patch.push('\n');
            }
            if patch.len() > MAX_PATCH_BYTES {
                return Err(invalid("变更集超过 32 MiB，请缩小变更范围"));
            }
        }
    }
    Ok((patch, files.into_iter().collect()))
}

fn invalid(reason: impl ToString) -> WorkspaceError {
    WorkspaceError::InvalidSnapshot(reason.to_string())
}

pub(super) async fn restore(
    dir: &Path,
    runtime: &Path,
    git: &GitWorkspace,
    current: &str,
) -> Result<(), WorkspaceError> {
    let patch = &git.base_diff_patch;
    if patch.trim().is_empty() {
        return Ok(());
    }
    let Some(snapshot) = patch.strip_prefix(PREFIX) else {
        if patch.starts_with("HarnessGroup-Git-") {
            return Err(invalid("不支持的快照版本"));
        }
        // Existing sessions and callers can still supply ordinary Git patches.
        return apply(dir, runtime, patch.as_bytes(), false).await;
    };
    let (first, body) = snapshot
        .split_once('\n')
        .ok_or_else(|| invalid("缺少快照内容"))?;
    let header: Header = serde_json::from_str(first).map_err(invalid)?;
    if header.repo != repo_id(git) {
        return Err(WorkspaceError::Conflict(
            "仓库已更换，未应用原仓库的变更。请切回原仓库或新建会话。".into(),
        ));
    }
    if header.base != current {
        return Err(WorkspaceError::Conflict(format!(
            "基准提交 {} 与当前提交 {current} 不一致，分支可能已移动。未应用变更，请指定原提交重试或新建会话。",
            header.base
        )));
    }
    let (mut staged, mut worktree) = (Vec::new(), Vec::new());
    for line in body.split_inclusive('\n') {
        let (mark, content) = line
            .split_once(' ')
            .ok_or_else(|| invalid("缺少变更类型"))?;
        let target = match mark {
            "S" | "s" => &mut staged,
            "W" | "w" => &mut worktree,
            _ => return Err(invalid("未知变更类型")),
        };
        if matches!(mark, "s" | "w") {
            STANDARD
                .decode_vec(content.trim_end(), target)
                .map_err(invalid)?;
        } else {
            target.extend_from_slice(content.as_bytes());
        }
    }
    apply(dir, runtime, &staged, true).await?;
    apply(dir, runtime, &worktree, false).await?;
    let (index, tree) = trees(dir, runtime).await?;
    if index != header.index || tree != header.worktree {
        return Err(invalid("恢复后的暂存区或工作区与保存的 Git 树不一致"));
    }
    Ok(())
}

async fn apply(
    dir: &Path,
    runtime: &Path,
    bytes: &[u8],
    staged: bool,
) -> Result<(), WorkspaceError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let path = runtime.join(format!("patch-{}", Uuid::new_v4().simple()));
    let _guard = EphemeralFilesGuard(vec![path.clone()]);
    std::fs::write(&path, bytes)?;
    let mut args = vec!["apply", "--whitespace=nowarn"];
    if staged {
        args.push("--index");
    }
    let name = path.to_string_lossy();
    args.push(&name);
    run_git_with_envs(dir, &args, &[]).await?;
    Ok(())
}
