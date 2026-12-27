use std::path::{Path, PathBuf};
use std::process::Stdio;

pub(crate) mod snapshot;

use harness_proto::harness::v1::{
    workspace_source, GitOutcome, GitWorkspace, SkillBundle, WorkspaceSource,
};
use thiserror::Error;
use tokio::process::Command;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("I/O error preparing workspace: {0}")]
    Io(#[from] std::io::Error),
    #[error("git command failed: {0}")]
    Git(String),
    #[error("Git 工作区冲突：{0}")]
    Conflict(String),
    #[error("Git 工作区快照无效：{0}")]
    InvalidSnapshot(String),
}

pub struct PreparedWorkspace {
    pub workspace_dir: PathBuf,
    pub runtime_dir: PathBuf,
    git: Option<PreparedGit>,
}

pub(crate) struct PreparedGit {
    pub(crate) config: GitWorkspace,
    pub(crate) base: String,
    pub(crate) pushes_source: bool,
}

impl Drop for PreparedWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.runtime_dir);
        let _ = std::fs::remove_dir_all(&self.workspace_dir);
    }
}

pub(crate) struct EphemeralFilesGuard(Vec<PathBuf>);

impl Drop for EphemeralFilesGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl PreparedWorkspace {
    pub fn is_scratch(&self) -> bool {
        self.git.is_none()
    }

    pub(crate) fn git_info(&self) -> Option<&PreparedGit> {
        self.git.as_ref()
    }

    pub(crate) fn set_git_base(&mut self, new_base: String) {
        if let Some(ref mut g) = self.git {
            g.base = new_base;
        }
    }

    pub(crate) fn mark_scratch_git_initialized(&mut self) {
        if self.git.is_none() {
            self.git = Some(PreparedGit {
                config: GitWorkspace::default(),
                base: String::new(),
                pushes_source: false,
            });
        }
    }

    pub async fn materialize(
        run_id: &str,
        source: Option<&WorkspaceSource>,
        skills: &[SkillBundle],
    ) -> Result<Self, WorkspaceError> {
        let base_tmp = std::env::temp_dir().join("harness-group-runs");
        std::fs::create_dir_all(&base_tmp)?;
        let runtime_dir = base_tmp.join(format!("rt-{run_id}"));
        std::fs::create_dir_all(&runtime_dir)?;

        materialize_skills(&runtime_dir, skills)?;

        match source.and_then(|s| s.kind.as_ref()) {
            Some(workspace_source::Kind::Git(git)) if !git.repo_url.trim().is_empty() => {
                let ws_dir = base_tmp.join(format!("ws-{run_id}"));
                std::fs::create_dir_all(&ws_dir)?;
                let mut prepared = Self {
                    workspace_dir: ws_dir,
                    runtime_dir,
                    git: None,
                };
                let base = clone_and_patch_git(&prepared.workspace_dir, &prepared.runtime_dir, git)
                    .await?;
                let target = git
                    .push_target_branch
                    .trim()
                    .trim_start_matches("refs/heads/");
                let pushes_source = !target.is_empty()
                    && git_text(
                        &prepared.workspace_dir,
                        &["rev-parse", "--abbrev-ref", "HEAD"],
                        &[],
                    )
                    .await?
                        == target;
                prepared.git = Some(PreparedGit {
                    config: GitWorkspace {
                        repo_url: git.repo_url.clone(),
                        git_username: git.git_username.clone(),
                        git_secret: git.git_secret.clone(),
                        push_target_branch: git.push_target_branch.clone(),
                        ..Default::default()
                    },
                    base,
                    pushes_source,
                });
                Ok(prepared)
            }
            Some(workspace_source::Kind::Git(git))
                if git.base_diff_patch.starts_with(snapshot::PREFIX) =>
            {
                let ws_dir = base_tmp.join(format!("ws-{run_id}"));
                std::fs::create_dir_all(&ws_dir)?;
                let mut prepared = Self {
                    workspace_dir: ws_dir,
                    runtime_dir,
                    git: None,
                };
                run_git_with_envs(&prepared.workspace_dir, &["init"], &[]).await?;
                snapshot::restore(&prepared.workspace_dir, &prepared.runtime_dir, git, "").await?;
                prepared.git = Some(PreparedGit {
                    config: GitWorkspace::default(),
                    base: String::new(),
                    pushes_source: false,
                });
                Ok(prepared)
            }
            _ => {
                let ws_dir = base_tmp.join(format!("scratch-{run_id}"));
                std::fs::create_dir_all(&ws_dir)?;
                Ok(Self {
                    workspace_dir: ws_dir,
                    runtime_dir,
                    git: None,
                })
            }
        }
    }

    pub async fn capture_git_outcome(&self) -> Result<Option<GitOutcome>, WorkspaceError> {
        let Some(PreparedGit {
            config: git,
            base,
            pushes_source,
        }) = &self.git
        else {
            return Ok(None);
        };
        let dir = &self.workspace_dir;
        if !dir.join(".git").is_dir() {
            return Err(WorkspaceError::Git("工作区缺少 .git 目录".into()));
        }
        let head_sha = snapshot::rev_parse(dir, "HEAD").await.unwrap_or_default();
        let branch = git_text(dir, &["rev-parse", "--abbrev-ref", "HEAD"], &[])
            .await
            .unwrap_or_else(|_| {
                std::fs::read_to_string(dir.join(".git/HEAD"))
                    .ok()
                    .and_then(|s| s.trim().strip_prefix("ref: refs/heads/").map(str::to_string))
                    .unwrap_or_default()
            });
        let target = git.push_target_branch.trim();
        let mut outcome = snapshot::capture(dir, &self.runtime_dir, git, base).await?;
        let mut pushed = false;
        let mut push_error = String::new();
        if !target.is_empty() {
            match push_git_branch(dir, &self.runtime_dir, git, target).await {
                Ok(()) => pushed = true,
                Err(e) => push_error = e.to_string(),
            }
        }
        // If this run advanced the source branch itself, only the remaining
        // uncommitted changes need replaying on the next clone.
        let effective_base = if pushed && *pushes_source && !head_sha.is_empty() && &head_sha != base
        {
            outcome = snapshot::capture(dir, &self.runtime_dir, git, &head_sha).await?;
            head_sha.as_str()
        } else {
            base.as_str()
        };
        let ahead_count = count_ahead_commits(dir, effective_base, &head_sha).await;
        let has_uncommitted_changes = !outcome.1.is_empty();
        Ok(Some(GitOutcome {
            head_sha,
            branch,
            pushed,
            uncommitted_diff_patch: outcome.0,
            changed_files: outcome.1,
            push_error,
            ahead_count,
            has_uncommitted_changes,
        }))
    }
}

pub(crate) async fn count_ahead_commits(dir: &Path, base: &str, head_sha: &str) -> i32 {
    if head_sha.is_empty() || head_sha == base {
        return 0;
    }
    let range = if base.is_empty() {
        "HEAD".to_string()
    } else {
        format!("{base}..HEAD")
    };
    git_text(dir, &["rev-list", "--count", &range], &[])
        .await
        .ok()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0)
}

fn materialize_skills(runtime_dir: &Path, skills: &[SkillBundle]) -> Result<(), std::io::Error> {
    if skills.is_empty() {
        return Ok(());
    }
    let root = runtime_dir.join("skills");
    std::fs::create_dir_all(&root)?;
    for sk in skills {
        if sk.name.trim().is_empty() {
            continue;
        }
        let dir = root.join(sk.name.trim());
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("SKILL.md"), &sk.skill_md)?;
        for bf in &sk.bundled_files {
            let clean_rel = bf.rel_path.trim_start_matches('/').replace("..", "_");
            let target = dir.join(clean_rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, &bf.content)?;
            #[cfg(unix)]
            if bf.executable {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    Ok(())
}

pub(crate) fn prepare_git_cred_envs(
    runtime_dir: &Path,
    git: &GitWorkspace,
) -> Result<(Vec<(String, String)>, EphemeralFilesGuard), std::io::Error> {
    let mut envs = vec![("GIT_TERMINAL_PROMPT".to_string(), "0".to_string())];
    let mut files = Vec::new();
    let secret = git.git_secret.trim();
    if secret.is_empty() {
        return Ok((envs, EphemeralFilesGuard(files)));
    }

    if secret.starts_with("-----BEGIN") {
        let key_path = runtime_dir.join(format!("ssh_{}", Uuid::new_v4().simple()));
        let mut pem = secret.to_string();
        if !pem.ends_with('\n') {
            pem.push('\n');
        }
        std::fs::write(&key_path, pem)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
        }
        envs.push((
            "GIT_SSH_COMMAND".to_string(),
            format!(
                "ssh -i '{}' -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null",
                key_path.display()
            ),
        ));
        files.push(key_path);
    } else {
        let script_path = runtime_dir.join(format!("askpass_{}.sh", Uuid::new_v4().simple()));
        let secret_path = runtime_dir.join(format!("tok_{}", Uuid::new_v4().simple()));
        std::fs::write(&secret_path, secret)?;
        let username = if git.git_username.trim().is_empty() {
            "x-access-token"
        } else {
            git.git_username.trim()
        };
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n*Username*) printf '%s\\n' '{}' ;;\n*) cat '{}' ;;\nesac\n",
            username.replace('\'', ""),
            secret_path.display()
        );
        std::fs::write(&script_path, script)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o600))?;
            std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700))?;
        }
        envs.push((
            "GIT_ASKPASS".to_string(),
            script_path.to_string_lossy().into_owned(),
        ));
        files.push(script_path);
        files.push(secret_path);
    }
    Ok((envs, EphemeralFilesGuard(files)))
}

async fn clone_and_patch_git(
    ws_dir: &Path,
    runtime_dir: &Path,
    git: &GitWorkspace,
) -> Result<String, WorkspaceError> {
    let (envs, guard) = prepare_git_cred_envs(runtime_dir, git)?;
    let clone_res = run_git_with_envs(ws_dir, &["clone", "--", &git.repo_url, "."], &envs).await;
    let git_ref = git.r#ref.trim();
    let checkout_res = if clone_res.is_ok() && !git_ref.is_empty() && git_ref != "HEAD" {
        if git_ref.starts_with('-') {
            Err(WorkspaceError::Git("invalid ref".into()))
        } else {
            run_git_with_envs(ws_dir, &["checkout", git_ref, "--"], &envs).await
        }
    } else {
        Ok(Vec::new())
    };
    // Immediately destroy temporary SSH/askpass credential files as soon as git exits.
    drop(guard);
    clone_res?;
    checkout_res?;
    let base = snapshot::rev_parse(ws_dir, "HEAD").await?;
    snapshot::restore(ws_dir, runtime_dir, git, &base).await?;
    Ok(base)
}

async fn push_git_branch(
    ws_dir: &Path,
    runtime_dir: &Path,
    git: &GitWorkspace,
    target_branch: &str,
) -> Result<(), WorkspaceError> {
    let (envs, guard) = prepare_git_cred_envs(runtime_dir, git)?;
    let res = run_git_with_envs(
        ws_dir,
        &["push", "origin", &format!("HEAD:{target_branch}")],
        &envs,
    )
    .await;
    drop(guard);
    res?;
    Ok(())
}

pub(crate) async fn run_git_with_envs(
    cwd: &Path,
    args: &[&str],
    envs: &[(String, String)],
) -> Result<Vec<u8>, WorkspaceError> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(WorkspaceError::Git(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            stderr.trim()
        )));
    }
    Ok(out.stdout)
}

pub(crate) async fn git_text(
    cwd: &Path,
    args: &[&str],
    envs: &[(String, String)],
) -> Result<String, WorkspaceError> {
    let bytes = run_git_with_envs(cwd, args, envs).await?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

#[cfg(test)]
mod tests;
