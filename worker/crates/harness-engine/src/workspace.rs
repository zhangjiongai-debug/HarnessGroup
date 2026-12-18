use std::path::{Path, PathBuf};
use std::process::Stdio;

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
}

pub struct PreparedWorkspace {
    pub workspace_dir: PathBuf,
    pub runtime_dir: PathBuf,
    is_ephemeral_workspace: bool,
    git_cfg: Option<GitWorkspace>,
}

impl Drop for PreparedWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.runtime_dir);
        if self.is_ephemeral_workspace {
            let _ = std::fs::remove_dir_all(&self.workspace_dir);
        }
    }
}

struct EphemeralFilesGuard(Vec<PathBuf>);

impl Drop for EphemeralFilesGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl PreparedWorkspace {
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
            Some(workspace_source::Kind::LocalDirPath(local_path)) if !local_path.trim().is_empty() => {
                let expanded = expand_tilde(local_path.trim());
                std::fs::create_dir_all(&expanded)?;
                Ok(Self {
                    workspace_dir: expanded,
                    runtime_dir,
                    is_ephemeral_workspace: false,
                    git_cfg: None,
                })
            }
            Some(workspace_source::Kind::Git(git)) if !git.repo_url.trim().is_empty() => {
                let ws_dir = base_tmp.join(format!("ws-{run_id}"));
                std::fs::create_dir_all(&ws_dir)?;
                if let Err(e) = clone_and_patch_git(&ws_dir, &runtime_dir, git).await {
                    let _ = std::fs::remove_dir_all(&ws_dir);
                    let _ = std::fs::remove_dir_all(&runtime_dir);
                    return Err(e);
                }
                Ok(Self {
                    workspace_dir: ws_dir,
                    runtime_dir,
                    is_ephemeral_workspace: true,
                    git_cfg: Some(git.clone()),
                })
            }
            _ => {
                let ws_dir = base_tmp.join(format!("scratch-{run_id}"));
                std::fs::create_dir_all(&ws_dir)?;
                Ok(Self {
                    workspace_dir: ws_dir,
                    runtime_dir,
                    is_ephemeral_workspace: true,
                    git_cfg: None,
                })
            }
        }
    }

    pub async fn capture_git_outcome(&self) -> Option<GitOutcome> {
        if !self.workspace_dir.join(".git").exists() {
            return None;
        }
        let head_sha = run_git_simple(&self.workspace_dir, &["rev-parse", "HEAD"])
            .await
            .unwrap_or_default()
            .trim()
            .to_string();
        let branch = run_git_simple(&self.workspace_dir, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .unwrap_or_default()
            .trim()
            .to_string();
        let status_out = run_git_simple(&self.workspace_dir, &["status", "--porcelain"])
            .await
            .unwrap_or_default();
        let changed_files: Vec<String> = status_out
            .lines()
            .filter_map(|line| {
                if line.len() > 3 {
                    Some(line[3..].trim().to_string())
                } else {
                    None
                }
            })
            .collect();

        let diff_patch = run_git_simple(&self.workspace_dir, &["diff", "HEAD"])
            .await
            .unwrap_or_default();

        let mut pushed = false;
        if let Some(git) = &self.git_cfg {
            let target = git.push_target_branch.trim();
            if !target.is_empty()
                && push_git_branch(&self.workspace_dir, &self.runtime_dir, git, target)
                    .await
                    .is_ok()
            {
                pushed = true;
            }
        }

        Some(GitOutcome {
            head_sha,
            branch,
            pushed,
            uncommitted_diff_patch: diff_patch,
            changed_files,
        })
    }
}

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()))
    } else if let Some(rest) = raw.strip_prefix("~/") {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home).join(rest)
    } else {
        PathBuf::from(raw)
    }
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

fn prepare_git_cred_envs(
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
        envs.push(("GIT_ASKPASS".to_string(), script_path.to_string_lossy().into_owned()));
        files.push(script_path);
        files.push(secret_path);
    }
    Ok((envs, EphemeralFilesGuard(files)))
}

async fn clone_and_patch_git(
    ws_dir: &Path,
    runtime_dir: &Path,
    git: &GitWorkspace,
) -> Result<(), WorkspaceError> {
    let (envs, _guard) = prepare_git_cred_envs(runtime_dir, git)?;
    run_git_with_envs(ws_dir, &["clone", "--", &git.repo_url, "."], &envs).await?;

    let git_ref = git.r#ref.trim();
    if !git_ref.is_empty() && git_ref != "HEAD" {
        run_git_with_envs(ws_dir, &["checkout", git_ref], &envs).await?;
    }

    if !git.base_diff_patch.trim().is_empty() {
        let patch_path = runtime_dir.join("base.patch");
        std::fs::write(&patch_path, &git.base_diff_patch)?;
        let res = run_git_with_envs(
            ws_dir,
            &[
                "apply",
                "--whitespace=nowarn",
                &patch_path.to_string_lossy(),
            ],
            &envs,
        )
        .await;
        let _ = std::fs::remove_file(&patch_path);
        res?;
    }
    Ok(())
}

async fn push_git_branch(
    ws_dir: &Path,
    runtime_dir: &Path,
    git: &GitWorkspace,
    target_branch: &str,
) -> Result<(), WorkspaceError> {
    let (envs, _guard) = prepare_git_cred_envs(runtime_dir, git)?;
    run_git_with_envs(
        ws_dir,
        &["push", "origin", &format!("HEAD:{target_branch}")],
        &envs,
    )
    .await?;
    Ok(())
}

async fn run_git_with_envs(
    cwd: &Path,
    args: &[&str],
    envs: &[(String, String)],
) -> Result<String, WorkspaceError> {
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
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

async fn run_git_simple(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}
