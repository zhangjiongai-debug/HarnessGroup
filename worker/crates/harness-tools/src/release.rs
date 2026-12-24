//! Optional, explicit check on a foreground shell invocation. Query GitHub in
//! a fresh sandboxed process; never trust the calling command's stdout.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseFailure {
    Unavailable(&'static str),
    Rejected(&'static str),
}

impl ReleaseFailure {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Unavailable(s) | Self::Rejected(s) => s,
        }
    }
}

use ReleaseFailure::{Rejected, Unavailable};

pub(super) struct Release<'a> {
    repo: &'a str,
    workflow: &'a str,
    tag: &'a str,
    assets: &'a str,
    pub(super) sha: &'a str,
}

fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.starts_with(['-', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}
fn git_dir(s: &str) -> Option<&str> {
    s.strip_prefix('@').filter(|path| {
        !path.is_empty()
            && path.len() <= 512
            && path.split('/').all(|part| part.is_empty() || safe(part))
    })
}
fn valid_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn verify_release_spec(input: &Value) -> Option<Result<&str, &'static str>> {
    match input.get("verify_release") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
                None
            } else {
                Some(Ok(trimmed))
            }
        }
        Some(_) => Some(Err(
            "verify_release expects: owner/repo workflow.yml tag asset1,asset2 [SHA or @repo-dir]",
        )),
    }
}

impl<'a> Release<'a> {
    pub(super) fn parse(spec: &'a str) -> Result<Self, &'static str> {
        let mut args = spec.split_whitespace();
        let repo = args.next().unwrap_or_default();
        let workflow = args.next().unwrap_or_default();
        let tag = args.next().unwrap_or_default();
        let assets = args.next().unwrap_or_default();
        let sha = args.next().unwrap_or("HEAD");
        if spec.len() > 1500
            || !repo
                .split_once('/')
                .is_some_and(|(a, b)| safe(a) && safe(b))
            || !safe(workflow)
            || !safe(tag)
            || !assets.split(',').all(safe)
            || (sha != "HEAD" && !valid_sha(sha) && git_dir(sha).is_none())
            || args.next().is_some()
        {
            return Err("verify_release expects: owner/repo workflow.yml tag asset1,asset2 [SHA or @repo-dir]");
        }
        Ok(Self {
            repo,
            workflow,
            tag,
            assets,
            sha,
        })
    }

    pub(super) fn directory(&self) -> Option<&str> {
        git_dir(self.sha)
    }

    pub(super) fn target(&self, sha: &str) -> String {
        format!(
            "github:{} {} {} {} {}",
            self.repo, self.workflow, self.tag, self.assets, sha
        )
    }

    // Every interpolated value has been restricted to a single safe path
    // component or a full hexadecimal commit ID. No shell input from stdout.
    pub(super) fn command(&self) -> String {
        let Self {
            repo,
            workflow,
            tag,
            sha,
            ..
        } = self;
        let resolve = if let Some(dir) = self.directory() {
            format!("sha=$(cd -- '{dir}' && git rev-parse --verify HEAD)")
        } else if *sha == "HEAD" {
            "sha=$(git rev-parse --verify HEAD)".into()
        } else {
            format!("sha={sha}")
        };
        format!(
            r#"{resolve} &&
printf '%s\n' "$sha" &&
gh api --hostname github.com "repos/{repo}/actions/workflows/{workflow}/runs?head_sha=$sha&per_page=1" --jq '.workflow_runs[0] | {{head_sha,conclusion,status}}' &&
{{ tag_json=$(gh api --hostname github.com 'repos/{repo}/commits/refs%2Ftags%2F{tag}' --jq '{{sha}}' 2>/dev/null) && [ -n "$tag_json" ] || tag_json='{{}}'; printf '%s\n' "$tag_json"; }} &&
{{ rel_json=$(gh api --hostname github.com 'repos/{repo}/releases/tags/{tag}' --jq '{{tag_name,draft,published_at,assets:[.assets[] | {{name,state,size}}]}}' 2>/dev/null) && [ -n "$rel_json" ] || rel_json='{{}}'; printf '%s\n' "$rel_json"; }}"#
        )
    }

    fn validate(&self, stdout: &str) -> Result<String, ReleaseFailure> {
        let (sha, rest) = stdout
            .split_once('\n')
            .ok_or(Unavailable("未获取到提交版本"))?;
        if !valid_sha(sha) || (valid_sha(self.sha) && self.sha != sha) {
            return Err(Unavailable("提交版本无效"));
        }
        let rows = serde_json::Deserializer::from_str(rest)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Unavailable("GitHub 返回格式无效"))?;
        let [run, tag, release] = rows.as_slice() else {
            return Err(Unavailable("GitHub 返回结果不完整"));
        };
        if run["head_sha"] != sha || run["status"] != "completed" {
            return Err(Unavailable(
                "目标提交的工作流尚未完成或未找到，请在工作流完成后重新带 verify_release 核验",
            ));
        }
        if run["conclusion"] != "success" {
            return Err(Rejected("目标提交的工作流未成功"));
        }
        if tag["sha"] != sha
            || release["tag_name"] != self.tag
            || release["draft"] != false
            || !release["published_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        {
            return Err(Rejected("发布未公开或标签与提交不一致"));
        }
        let assets = release["assets"]
            .as_array()
            .ok_or(Rejected("缺少发布附件"))?;
        if !self.assets.split(',').all(|name| {
            assets.iter().any(|a| {
                a["name"] == name
                    && a["state"] == "uploaded"
                    && a["size"].as_u64().is_some_and(|size| size > 0)
            })
        }) {
            return Err(Rejected("所需发布附件缺失或上传未完成"));
        }
        Ok(self.target(sha))
    }

    pub(super) async fn verify(
        &self,
        config: &SandboxConfig,
        registry: &Arc<ProcessRegistry>,
        cancel: &CancellationToken,
    ) -> Result<String, ReleaseFailure> {
        let res = run_shell_command(
            &self.command(),
            config,
            Duration::from_secs(30),
            registry,
            cancel,
        )
        .await
        .map_err(|_| Unavailable("无法启动 GitHub 核验"))?;
        if res.timed_out || res.exit_code != 0 {
            return Err(Unavailable(
                "无法核验发布，请检查 gh 权限、仓库路径、工作流和标签",
            ));
        }
        self.validate(&res.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_revision_workflow_and_every_asset() {
        let sha = "76b44224b014b267aa70355eb729031a2a1a1c17";
        let spec = format!("owner/repo publish.yml v1 app.zip,manifest.json {sha}");
        let check = Release::parse(&spec).unwrap();
        let rows = format!(
            "{sha}\n{}",
            [
                json!({"head_sha":sha,"status":"completed","conclusion":"success"}),
                json!({"sha":sha}),
                json!({"tag_name":"v1","draft":false,"published_at":"2026-12-24","assets":[
                    {"name":"app.zip","state":"uploaded","size":2},
                    {"name":"manifest.json","state":"uploaded","size":3}
                ]})
            ]
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
        );
        assert_eq!(check.validate(&rows), Ok(check.target(sha)));
        for (a, b) in [
            ("success", "failure"),
            ("completed", "in_progress"),
            ("v1", "v0"),
            ("manifest.json", "other"),
            ("uploaded", "pending"),
            ("false", "true"),
            (sha, "wrong"),
        ] {
            assert!(check.validate(&rows.replace(a, b)).is_err());
        }
        assert!(check.validate("published successfully").is_err());
        assert!(matches!(
            check.validate(&rows.replace("completed", "in_progress")),
            Err(Unavailable(_))
        ));
        assert!(matches!(
            check.validate(&rows.replace("manifest.json", "other")),
            Err(Rejected(_))
        ));
        let work = Release::parse("o/r ci.yml v1 app @/tmp/checkout").unwrap();
        assert!(work.command().contains("cd -- '/tmp/checkout'"));
        assert!(Release::parse("o/r ci.yml v1 app @/tmp/../checkout").is_err());
        for bad in [
            "o/r f.yml v1 foo;pwd",
            "o/r f.yml v1 $HOME",
            "o/r f.yml v1",
            "o/r f.yml v1 a 123",
            "x/../r f v a",
        ] {
            assert!(Release::parse(bad).is_err());
        }
    }

    #[test]
    fn verify_release_spec_normalizes_empty_and_none() {
        for empty in [
            json!({"command": "pwd"}),
            json!({"command": "pwd", "verify_release": null}),
            json!({"command": "pwd", "verify_release": false}),
            json!({"command": "pwd", "verify_release": ""}),
            json!({"command": "pwd", "verify_release": "   \t\n "}),
            json!({"command": "pwd", "verify_release": "none"}),
            json!({"command": "pwd", "verify_release": "None"}),
        ] {
            assert_eq!(verify_release_spec(&empty), None, "{empty}");
        }
        assert_eq!(
            verify_release_spec(&json!({"verify_release": "  o/r ci.yml v1 app  "})),
            Some(Ok("o/r ci.yml v1 app"))
        );
        assert!(matches!(
            verify_release_spec(&json!({"verify_release": 123})),
            Some(Err(_))
        ));
    }

    #[test]
    fn missing_tag_and_release_yield_workflow_pending_or_rejected_instead_of_generic_error() {
        let sha = "76b44224b014b267aa70355eb729031a2a1a1c17";
        let spec = format!("owner/repo publish.yml v1 app.zip,manifest.json {sha}");
        let check = Release::parse(&spec).unwrap();
        let in_progress = format!(
            "{sha}\n{}\n{{}}\n{{}}",
            json!({"head_sha": sha, "status": "in_progress", "conclusion": null})
        );
        assert!(matches!(
            check.validate(&in_progress),
            Err(Unavailable(msg)) if msg.contains("verify_release")
        ));
        let missing_tag = format!(
            "{sha}\n{}\n{{}}\n{{}}",
            json!({"head_sha": sha, "status": "completed", "conclusion": "success"})
        );
        assert!(matches!(check.validate(&missing_tag), Err(Rejected(_))));
        assert!(check.command().contains("|| tag_json='{}'"));
        assert!(check.command().contains("|| rel_json='{}'"));
    }
}
