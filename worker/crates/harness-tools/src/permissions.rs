use std::path::Path;

use harness_proto::harness::v1::{ExecutionPolicy, PermissionMode};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionOutcome {
    Allow,
    Deny(String),
    Ask {
        reason: String,
        suggested_prefix: String,
    },
}

const SUBCOMMAND_BINARIES: &[&str] = &[
    "git", "gh", "npm", "npx", "pnpm", "yarn", "bun", "cargo", "rustup", "swift", "go", "pip",
    "pip3", "uv", "poetry", "brew", "docker", "kubectl", "helm", "buf",
];

const SINGLE_VERB_BINARIES: &[&str] = &[
    "curl",
    "wget",
    "xcodebuild",
    "xcrun",
    "lipo",
    "codesign",
    "make",
    "cmake",
    "ninja",
    "pytest",
    "jest",
    "vitest",
    "eslint",
    "tsc",
    "ruff",
    "mypy",
    "lsof",
    "ps",
];

const UNSAFE_OR_WRAPPER_BINARIES: &[&str] = &[
    "env",
    "sudo",
    "su",
    "eval",
    "exec",
    "xargs",
    "timeout",
    "nohup",
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "osascript",
    "rm",
    "rmdir",
    "mv",
    "dd",
    "mkfs",
    "chmod",
    "chown",
    "kill",
    "killall",
    "pkill",
    "launchctl",
    "shutdown",
    "reboot",
    "find",
];

pub fn normalize_prefix(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_benign_redirects(cmd: &str) -> String {
    cmd.split_whitespace()
        .filter(|t| !matches!(*t, "2>&1" | "2>/dev/null" | ">/dev/null"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_auto_approvable_shape(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return false;
    }
    let cleaned = strip_benign_redirects(trimmed);
    let forbidden = [";", "|", "&", "`", "$(", "${", "<(", ">(", ">", "<"];
    if forbidden.iter().any(|f| cleaned.contains(f)) {
        return false;
    }
    if cleaned.contains('$') {
        return false;
    }
    let norm = normalize_prefix(&cleaned);
    let Some(first) = norm.split(' ').next() else {
        return false;
    };
    if first.is_empty() || first.contains('/') {
        return false;
    }
    let lower = first.to_lowercase();
    !matches!(
        lower.as_str(),
        "env"
            | "sudo"
            | "su"
            | "eval"
            | "exec"
            | "xargs"
            | "timeout"
            | "nohup"
            | "sh"
            | "bash"
            | "zsh"
            | "dash"
            | "ksh"
            | "osascript"
    )
}

pub fn matches_allowed_prefix(command: &str, raw_prefix: &str) -> bool {
    let prefix = normalize_prefix(raw_prefix);
    if prefix.is_empty() || !is_auto_approvable_shape(command) {
        return false;
    }
    let norm = normalize_prefix(&strip_benign_redirects(command));
    norm == prefix || norm.starts_with(&format!("{prefix} "))
}

// Split compound commands before unquoting words. Also check wrapped commands
// (env, variable assignments, absolute executable paths and command wrappers).
fn command_segments(command: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    command
        .split([';', '&', '|', '\n', '\r', '(', ')', '\x60'])
        .map(|seg| {
            let mut words = shlex::split(seg)
                .unwrap_or_else(|| seg.split_whitespace().map(String::from).collect());
            let mut skip = 0;
            let mut wrapper = false;
            while let Some(first) = words.get(skip) {
                let base = Path::new(first)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(first)
                    .to_lowercase();
                if matches!(base.as_str(), "env" | "command" | "exec" | "nohup") {
                    wrapper = true;
                } else if !(first.contains('=') || (wrapper && first.starts_with('-'))) {
                    words[skip] = base;
                    break;
                }
                skip += 1;
            }
            words.drain(..skip);
            words
        })
}

pub fn matches_denied_prefix(command: &str, raw_prefix: &str) -> bool {
    let prefix = normalize_prefix(raw_prefix).to_lowercase();
    !prefix.is_empty()
        && command_segments(command).any(|words| {
            let joined = normalize_prefix(&words.join(" ")).to_lowercase();
            joined == prefix || joined.starts_with(&format!("{prefix} "))
        })
}

pub fn suggested_prefix(command: &str) -> Option<String> {
    if !is_auto_approvable_shape(command) {
        return None;
    }
    let normalized = normalize_prefix(&strip_benign_redirects(command));
    let tokens: Vec<&str> = normalized.split(' ').filter(|s| !s.is_empty()).collect();
    let bin = *tokens.first()?;
    let lower = bin.to_lowercase();
    if UNSAFE_OR_WRAPPER_BINARIES.contains(&lower.as_str()) {
        return None;
    }
    if (lower == "python" || lower == "python3")
        && tokens.len() >= 3
        && tokens[1] == "-m"
        && !tokens[2].starts_with('-')
    {
        return Some(format!("{bin} -m {}", tokens[2]));
    }
    if SUBCOMMAND_BINARIES.contains(&lower.as_str()) {
        if tokens.len() >= 2 && !tokens[1].starts_with('-') {
            return Some(format!("{bin} {}", tokens[1]));
        }
        return None;
    }
    if SINGLE_VERB_BINARIES.contains(&lower.as_str()) {
        return Some(bin.to_string());
    }
    None
}

fn forbidden_shell(cmd: &str) -> bool {
    let compact: String = cmd
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\''))
        .collect();
    if compact.contains(">/dev/sda") || compact.contains(":(){:|:&};:") {
        return true;
    }
    command_segments(cmd).any(|words| {
        let Some((bin, args)) = words.split_first() else {
            return false;
        };
        match bin.as_str() {
            "sudo" | "shutdown" | "reboot" | "mkfs" => true,
            b if b.starts_with("mkfs.") => true,
            "dd" => args.iter().any(|a| a.starts_with("if=")),
            "rm" => {
                let recursive = args.iter().any(|a| {
                    a == "--recursive"
                        || (a.starts_with('-') && !a.starts_with("--") && a.contains(['r', 'R']))
                });
                recursive
                    && args.iter().any(|a| {
                        let path = a.trim_end_matches('/');
                        (!a.is_empty() && path.is_empty())
                            || path.starts_with("/*")
                            || ["~", "$HOME", "${HOME}"].iter().any(|home| {
                                path == *home
                                    || path.starts_with(&format!("{home}/"))
                                    || path.starts_with(&format!("{home}*"))
                            })
                    })
            }
            _ => false,
        }
    })
}

fn risky_shell(cmd: &str) -> bool {
    command_segments(cmd).any(|words| {
        let Some((bin, args)) = words.split_first() else {
            return false;
        };
        match bin.as_str() {
            "rm" | "rmdir" | "mv" | "chmod" | "chown" | "chflags" | "kill" | "killall"
            | "pkill" | "crontab" | "launchctl" | "osascript" | "eval" | "sh" | "zsh" | "bash"
            | "dash" => true,
            "find" => args
                .iter()
                .any(|a| matches!(a.as_str(), "-delete" | "-exec" | "-execdir")),
            "git" => match args.first().map(String::as_str) {
                Some("push") => args.iter().any(|a| a == "-f" || a.starts_with("--force")),
                Some("reset") => args.iter().any(|a| a == "--hard"),
                Some("clean" | "restore") => true,
                Some("checkout") => args.iter().any(|a| a == "--"),
                Some("branch") => args.iter().any(|a| a == "-D"),
                _ => false,
            },
            _ => false,
        }
    })
}

// A narrow grammar for investigation. Never infer safety from just the first
// word of an interpreter, shell expansion, output redirect or background job.
pub fn is_read_only_shell(command: &str) -> bool {
    let cmd = command.trim();
    if cmd.is_empty() || cmd.contains(['$', '\x60', '(', ')', '<', '\\', '{', '}', '\n', '\r', '#'])
    {
        return false;
    }
    let cmd = cmd.replace("&&", ";").replace("||", ";");
    cmd.split([';', '|']).all(|segment| {
        let segment = segment.trim();
        let segment = segment.strip_suffix(" 2>/dev/null").unwrap_or(segment);
        let segment = segment.strip_suffix(" 2>&1").unwrap_or(segment);
        if segment.contains(['>', '&']) {
            return false;
        }
        let Some(words) = shlex::split(segment) else {
            return false;
        };
        let Some((bin, args)) = words.split_first() else {
            return false;
        };
        match bin.as_str() {
            "pwd" | "ls" | "cat" | "head" | "tail" | "grep" | "egrep" | "fgrep" | "wc" | "echo"
            | "which" | "whereis" | "stat" | "du" | "df" | "true" => true,
            "rg" => !args.iter().any(|a| {
                a.starts_with("--pre")
                    || a.starts_with("--hostname-bin")
                    || a.starts_with("--search-zip")
                    || (a.starts_with('-') && a.contains('z'))
            }),
            "find" => args.iter().all(|a| {
                !a.starts_with('-')
                    || matches!(
                        a.as_str(),
                        "-name"
                            | "-iname"
                            | "-type"
                            | "-path"
                            | "-maxdepth"
                            | "-mindepth"
                            | "-print"
                            | "-print0"
                            | "-size"
                            | "-mtime"
                            | "-not"
                            | "-o"
                            | "-a"
                    )
            }),
            "git" => {
                let Some((sub, options)) = args.split_first() else {
                    return false;
                };
                if sub == "branch" {
                    return options.iter().all(|s| {
                        matches!(s.as_str(), "--list" | "--show-current" | "-v" | "-a" | "-r")
                    });
                }
                matches!(
                    sub.as_str(),
                    "status" | "log" | "diff" | "show" | "rev-parse" | "ls-files" | "grep"
                ) && options.iter().all(|s| {
                    !s.starts_with('-')
                        || matches!(
                            s.as_str(),
                            "--" | "-s"
                                | "-b"
                                | "-sb"
                                | "--short"
                                | "--porcelain"
                                | "--branch"
                                | "--oneline"
                                | "-n"
                                | "--stat"
                                | "--cached"
                                | "--staged"
                                | "--name-only"
                                | "--name-status"
                                | "--no-ext-diff"
                                | "--no-textconv"
                                | "--no-color"
                                | "--all"
                                | "--abbrev-ref"
                                | "--show-toplevel"
                                | "--check"
                                | "-p"
                                | "-i"
                        )
                        || s.strip_prefix('-')
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                })
            }
            _ => false,
        }
    })
}

// Resolve through existing ancestors so a missing leaf under a symlink is
// checked against the actual destination. A dangling link is never trusted.
fn resolved_path(path: &Path) -> Option<std::path::PathBuf> {
    let mut out = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => {
                out.push(other.as_os_str());
                match out.symlink_metadata() {
                    Ok(meta) if meta.is_symlink() => out = out.canonicalize().ok()?,
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return None,
                    _ => {}
                }
            }
        }
    }
    Some(out)
}

pub fn path_stays_inside(target: &Path, root: &Path) -> bool {
    match (resolved_path(target), resolved_path(root)) {
        (Some(path), Some(base)) => path.starts_with(base),
        _ => false,
    }
}

fn path_permission(
    raw: &str,
    workspace: &Path,
    policy: &ExecutionPolicy,
    write: bool,
) -> PermissionOutcome {
    let target = workspace.join(raw);
    if write && resolved_path(&target).is_none() {
        return PermissionOutcome::Deny(format!("无法解析写入路径 {raw}"));
    }
    let mut inside = path_stays_inside(&target, workspace);
    if let Some(sandbox) = &policy.sandbox {
        let matches = |root: &String| {
            !root.trim().is_empty() && path_stays_inside(&target, &workspace.join(root))
        };
        if write && sandbox.protected_write_paths.iter().any(matches) {
            return PermissionOutcome::Deny(format!("禁止修改受保护的路径 {raw}"));
        }
        inside |= sandbox.extra_writable_paths.iter().any(matches);
    }
    if inside {
        PermissionOutcome::Allow
    } else {
        let op = if write { "修改" } else { "读取" };
        PermissionOutcome::Ask {
            reason: format!("请求{op}工作区外的路径 {raw}"),
            suggested_prefix: String::new(),
        }
    }
}

pub fn evaluate_permission(
    tool_name: &str,
    input: &Value,
    workspace: &Path,
    policy: &ExecutionPolicy,
    session_allowed_prefixes: &[String],
    tool_approved: bool,
) -> PermissionOutcome {
    use PermissionOutcome::{Allow, Ask, Deny};
    let mode = PermissionMode::try_from(policy.permission_mode).unwrap_or(PermissionMode::Ask);
    let readonly = policy.plan_mode || mode == PermissionMode::ReadOnly;
    let write = matches!(tool_name, "write_file" | "edit_file");
    let mcp = tool_name.starts_with("mcp__") || tool_name == "connect_mcp";
    let browser = tool_name.starts_with("browser_");
    let browser_mutating = matches!(
        tool_name,
        "browser_click" | "browser_type" | "browser_press_key"
    );
    let auto_mode = mode == PermissionMode::AutoApprove;
    let auto = auto_mode || (tool_approved && tool_name != "bash");
    if browser && !policy.tool_features.as_ref().is_some_and(|f| f.browser_enabled) {
        return Deny(format!(
            "工具 {tool_name} 未启用：请在设置中开启「启用 AI 浏览器」"
        ));
    }
    if browser
        && policy
            .sandbox
            .as_ref()
            .is_some_and(|s| s.enabled && !s.allow_network)
    {
        return Deny(
            "当前沙箱策略禁止网络访问，无法执行浏览器工具（请在沙箱设置中开启「允许联网」）"
                .into(),
        );
    }
    if readonly && (write || mcp || browser_mutating) {
        return Deny(format!("只读模式下禁止调用 {tool_name}"));
    }
    if tool_name == "browser_navigate" {
        if let Some(raw_url) = input["url"].as_str() {
            match crate::browser::snapshot::validate_browser_url(raw_url) {
                Err(reason) => return Deny(reason),
                Ok(normalized) => {
                    if crate::browser::snapshot::is_private_or_loopback_host(&normalized) && !auto {
                        return Ask {
                            reason: format!(
                                "浏览器请求访问本地或内网地址 {normalized}，需要授权"
                            ),
                            suggested_prefix: String::new(),
                        };
                    }
                }
            }
        }
    }
    if tool_name == "bash" {
        let cmd = input["command"].as_str().unwrap_or_default();
        let parsed_release = crate::release::verify_release_spec(input)
            .and_then(|spec| spec.and_then(crate::release::Release::parse).ok());
        if let Some(ref check) = parsed_release {
            if readonly
                || input["run_in_background"] == true
                || (policy
                    .sandbox
                    .as_ref()
                    .is_some_and(|s| s.enabled && !s.allow_network)
                    && input["bypass_sandbox"] != true)
            {
                return Deny("发布核验需要已授权的前台联网命令".into());
            }
            if check.directory().is_some_and(|dir| {
                !matches!(path_permission(dir, workspace, policy, false), Allow)
            }) && input["bypass_sandbox"] != true
            {
                return Deny("核验工作区外的仓库需显式请求脱离沙箱".into());
            }
            if policy
                .denied_command_prefixes
                .iter()
                .any(|p| matches_denied_prefix(&check.command(), p))
            {
                return Deny("发布核验命令命中禁止前缀规则".into());
            }
        }
        if forbidden_shell(cmd) {
            return Deny("命令命中内置禁止规则".into());
        }
        for denied in &policy.denied_command_prefixes {
            if matches_denied_prefix(cmd, denied) {
                return Deny(format!("命令命中禁止前缀规则 '{denied}'"));
            }
        }
        let bypass = input["bypass_sandbox"].as_bool().unwrap_or(false);
        if readonly
            && (bypass
                || input["run_in_background"].as_bool().unwrap_or(false)
                || !is_read_only_shell(cmd))
        {
            return Deny("只读模式仅允许前台检查命令".into());
        }
        if auto_mode {
            return Allow;
        }
        if bypass && parsed_release.is_some() {
            return Ask {
                reason: "请求脱离沙箱执行命令，并通过 gh 核验 GitHub 发布".into(),
                suggested_prefix: String::new(),
            };
        }
        if risky_shell(cmd) {
            return Ask {
                reason: "命令有破坏风险".into(),
                suggested_prefix: String::new(),
            };
        }
        // Inspect redirects and option values as well as positional arguments.
        let paths = cmd.replace(['>', '<'], " ");
        for words in command_segments(&paths) {
            for arg in words.iter().skip(1) {
                let raw = arg.split_once('=').map_or(arg.as_str(), |(_, value)| value);
                if raw == "/dev/null" || raw.is_empty() {
                    continue;
                }
                if raw.starts_with(['~', '$'])
                    || !matches!(path_permission(raw, workspace, policy, false), Allow)
                {
                    return Ask {
                        reason: format!("命令可能访问工作区外的路径 {raw}"),
                        suggested_prefix: String::new(),
                    };
                }
            }
        }
        if bypass
            && !policy
                .allowed_command_prefixes
                .iter()
                .chain(session_allowed_prefixes)
                .any(|p| matches_allowed_prefix(cmd, p))
        {
            return Ask {
                reason: "请求脱离终端沙箱执行命令".into(),
                suggested_prefix: suggested_prefix(cmd).unwrap_or_default(),
            };
        }
    } else if tool_name == "web_fetch" {
        if let Some(sandbox) = &policy.sandbox {
            if sandbox.enabled && !sandbox.allow_network {
                return Deny(
                    "当前沙箱策略禁止网络访问，无法执行 web_fetch（请在沙箱设置中开启「允许联网」）"
                        .into(),
                );
            }
        }
        return Allow;
    } else if write || matches!(tool_name, "read_file" | "read_image" | "grep" | "glob") {
        if let Some(raw) = input["path"].as_str() {
            if matches!(tool_name, "read_file" | "read_image") && raw.starts_with("artifact://") {
                return Allow;
            }
            let outcome = path_permission(raw, workspace, policy, write);
            if !auto || matches!(outcome, Deny(_)) {
                return outcome;
            }
        }
    } else if mcp && !auto {
        let reason = if tool_name == "connect_mcp" {
            "请求连接或重试外部 MCP 服务，需要授权"
        } else {
            "首次调用外部 MCP 工具，需要授权"
        };
        return Ask {
            reason: reason.into(),
            suggested_prefix: String::new(),
        };
    }
    Allow
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn release_check_respects_network_and_command_denials() {
        let mut policy = ExecutionPolicy {
            permission_mode: PermissionMode::AutoApprove as i32,
            sandbox: Some(harness_proto::harness::v1::SandboxPolicy {
                enabled: true, allow_network: false, ..Default::default()
            }),
            ..Default::default()
        };
        let mut args = json!({"command":"true","verify_release":"owner/repo ci.yml v1 app.zip"});
        let check = |input: &Value, policy: &ExecutionPolicy| {
            evaluate_permission("bash", input, Path::new("/tmp"), policy, &[], false)
        };
        assert!(matches!(check(&args,&policy), PermissionOutcome::Deny(_)));
        args["bypass_sandbox"] = json!(true);
        assert_eq!(check(&args,&policy), PermissionOutcome::Allow);
        for prefix in ["gh api", "git rev-parse"] {
            policy.denied_command_prefixes = vec![prefix.into()];
            assert!(matches!(check(&args,&policy), PermissionOutcome::Deny(_)));
        }
        policy.denied_command_prefixes.clear();
        policy.permission_mode = PermissionMode::Ask as i32;
        policy.allowed_command_prefixes = vec!["true".into()];
        assert!(matches!(check(&args,&policy), PermissionOutcome::Ask { .. }));
        args["run_in_background"] = json!(true);
        assert!(matches!(check(&args,&policy), PermissionOutcome::Deny(_)));

        // Empty/whitespace/"none" verify_release is treated as omitted, and malformed specs
        // fall through to tool parameter validation rather than triggering PermissionOutcome::Deny.
        policy.permission_mode = PermissionMode::AutoApprove as i32;
        for ignored in [
            json!({"command": "pwd", "verify_release": ""}),
            json!({"command": "pwd", "verify_release": "   "}),
            json!({"command": "pwd", "verify_release": "none"}),
            json!({"command": "pwd", "verify_release": "bad-spec"}),
        ] {
            assert_eq!(check(&ignored, &policy), PermissionOutcome::Allow, "{ignored}");
        }
    }

    #[test]
    fn deny_precedes_approvals_and_auto_mode() {
        let policy = ExecutionPolicy {
            permission_mode: PermissionMode::AutoApprove as i32,
            denied_command_prefixes: vec!["git push".into()],
            allowed_command_prefixes: vec!["git".into()],
            ..Default::default()
        };
        for command in [
            "pwd && env X=1 /usr/bin/git push origin main",
            "sudo ls",
            "env -i /usr/bin/sudo ls",
            "rm -fr /",
            "/bin/rm -r -f ~",
            "rm -rf $HOME/",
            "mkfs.ext4 /dev/x",
            "dd if=file",
            "echo foo > /dev/sda",
            "shutdown now",
            "reboot",
            ":(){ :|:& };:",
        ] {
            assert!(
                matches!(
                    evaluate_permission(
                        "bash",
                        &json!({"command": command}),
                        Path::new("/tmp"),
                        &policy,
                        &[],
                        true
                    ),
                    PermissionOutcome::Deny(_)
                ),
                "{command}"
            );
        }
        assert!(!forbidden_shell("rm -rf /tmp/build"));
    }

    #[test]
    fn readonly_and_plan_share_the_guard() {
        for plan_mode in [true, false] {
            let policy = ExecutionPolicy {
                plan_mode,
                permission_mode: if plan_mode {
                    PermissionMode::AutoApprove
                } else {
                    PermissionMode::ReadOnly
                } as i32,
                ..Default::default()
            };
            let check = |name: &str, input: Value| {
                evaluate_permission(name, &input, Path::new("/tmp"), &policy, &[], true)
            };
            for cmd in [
                "pwd",
                "ls -la && git status",
                "cat file | wc -l",
                "find . -name README.md",
                "git diff --stat",
            ] {
                assert_eq!(
                    check("bash", json!({"command":cmd})),
                    PermissionOutcome::Allow,
                    "{cmd}"
                );
            }
            for cmd in [
                "echo hi > x",
                "echo $(touch x)",
                "echo hi & touch x",
                "find . -delete",
                "git branch new",
                "git diff --output=foo",
                "git -c x=y status",
                "sed -i s/x/y/ file",
                "awk 'system(cmd)'",
                "rg --pre x",
                "cat f 2>/dev/null.other",
            ] {
                assert!(
                    matches!(
                        check("bash", json!({"command":cmd})),
                        PermissionOutcome::Deny(_)
                    ),
                    "{cmd}"
                );
            }
            for input in [
                json!({"command":"pwd","run_in_background":true}),
                json!({"command":"pwd","bypass_sandbox":true}),
            ] {
                assert!(matches!(check("bash", input), PermissionOutcome::Deny(_)));
            }
            for tool in ["write_file", "edit_file", "mcp__test__read"] {
                assert!(matches!(check(tool, json!({})), PermissionOutcome::Deny(_)));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn ask_checks_symlinks_missing_leaves_and_search() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let ws = tmp.path().join("ws");
        std::fs::create_dir(&ws)?;
        std::os::unix::fs::symlink(tmp.path(), ws.join("escape"))?;
        std::os::unix::fs::symlink(tmp.path().join("missing"), ws.join("dangling"))?;
        let policy = ExecutionPolicy {
            sandbox: Some(harness_proto::harness::v1::SandboxPolicy {
                protected_write_paths: vec!["private".into()],
                extra_writable_paths: vec!["../shared".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let check = |tool: &str, path: &str| {
            evaluate_permission(tool, &json!({"path":path}), &ws, &policy, &[], false)
        };
        for tool in ["read_file", "grep", "glob", "write_file", "edit_file"] {
            assert_eq!(check(tool, "ok"), PermissionOutcome::Allow);
            assert_eq!(check(tool, "../shared/readme"), PermissionOutcome::Allow);
            for path in ["../secret", "escape/secret", "/etc/hosts"] {
                assert!(
                    matches!(check(tool, path), PermissionOutcome::Ask { .. }),
                    "{tool} {path}"
                );
            }
        }
        assert!(matches!(
            check("write_file", "private/x"),
            PermissionOutcome::Deny(_)
        ));
        assert!(!matches!(
            check("write_file", "dangling"),
            PermissionOutcome::Allow
        ));
        assert!(matches!(
            check("mcp__x__call", "ok"),
            PermissionOutcome::Ask { .. }
        ));
        assert!(matches!(
            evaluate_permission(
                "bash",
                &json!({"command":"cat ../secret"}),
                &ws,
                &policy,
                &[],
                false
            ),
            PermissionOutcome::Ask { .. }
        ));
        Ok(())
    }
}
