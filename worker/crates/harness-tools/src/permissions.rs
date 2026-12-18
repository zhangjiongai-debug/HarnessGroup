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
    "curl", "wget", "xcodebuild", "xcrun", "lipo", "codesign", "make", "cmake", "ninja", "pytest",
    "jest", "vitest", "eslint", "tsc", "ruff", "mypy", "lsof", "ps",
];

const UNSAFE_OR_WRAPPER_BINARIES: &[&str] = &[
    "env", "sudo", "su", "eval", "exec", "xargs", "timeout", "nohup", "sh", "bash", "zsh", "dash",
    "ksh", "fish", "osascript", "rm", "rmdir", "mv", "dd", "mkfs", "chmod", "chown", "kill",
    "killall", "pkill", "launchctl", "shutdown", "reboot", "find",
];

pub fn normalize_prefix(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_benign_redirects(cmd: &str) -> String {
    cmd.replace("2>&1", " ").replace(">/dev/null", " ").replace("> /dev/null", " ")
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
        "env" | "sudo" | "su" | "eval" | "exec" | "xargs" | "timeout" | "nohup" | "sh" | "bash"
            | "zsh" | "dash" | "ksh" | "osascript"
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

pub fn matches_denied_prefix(command: &str, raw_prefix: &str) -> bool {
    let prefix = normalize_prefix(raw_prefix).to_lowercase();
    if prefix.is_empty() {
        return false;
    }
    for seg in command.split([';', '&', '|', '\n', '\r', '(', ')', '`']) {
        let mut tokens: Vec<String> = normalize_prefix(seg)
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        while let Some(first) = tokens.first() {
            let base = Path::new(first)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(first)
                .to_lowercase();
            if base == "env" || first.contains('=') {
                let _ = tokens.remove(0);
                continue;
            }
            if let Some(slot) = tokens.first_mut() {
                *slot = base;
            }
            break;
        }
        if tokens.is_empty() {
            continue;
        }
        let joined = tokens.join(" ").to_lowercase();
        if joined == prefix || joined.starts_with(&format!("{prefix} ")) {
            return true;
        }
    }
    false
}

pub fn suggested_prefix(command: &str) -> Option<String> {
    if !is_auto_approvable_shape(command) {
        return None;
    }
    let normalized = normalize_prefix(&strip_benign_redirects(command));
    let tokens: Vec<&str> = normalized
        .split(' ')
        .filter(|s| !s.is_empty())
        .collect();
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

fn is_mutating_tool(tool_name: &str) -> bool {
    matches!(tool_name, "bash" | "write_file" | "edit_file") || tool_name.starts_with("mcp__")
}

fn is_destructive_shell(cmd: &str) -> Option<&'static str> {
    let lower = normalize_prefix(cmd).to_lowercase();
    if lower.contains("rm -rf") || lower.contains("rm -fr") {
        Some("执行递归强制删除 (rm -rf)")
    } else if lower.contains("git reset --hard") || lower.contains("git clean -fd") {
        Some("执行不可逆 Git 工作区重置")
    } else if lower.contains("git push --force") || lower.contains("git push -f") {
        Some("执行强制覆盖远程分支 (git push --force)")
    } else if matches_denied_prefix(cmd, "sudo") {
        Some("请求提权命令 (sudo)")
    } else {
        None
    }
}

pub fn evaluate_permission(
    tool_name: &str,
    input: &Value,
    workspace: &Path,
    policy: &ExecutionPolicy,
    session_allowed_prefixes: &[String],
    session_allow_all: bool,
) -> PermissionOutcome {
    let mode = PermissionMode::try_from(policy.permission_mode).unwrap_or(PermissionMode::Ask);

    // 1. Read-only mode blocks all mutating operations strictly.
    if mode == PermissionMode::ReadOnly && is_mutating_tool(tool_name) {
        return PermissionOutcome::Deny(format!(
            "当前会话处于只读模式，禁止调用修改型工具 '{tool_name}'"
        ));
    }

    // 2. Deny rules always take top precedence (Deny > Ask > Allow).
    if tool_name == "bash" {
        if let Some(cmd) = input.get("command").and_then(Value::as_str) {
            for denied in &policy.denied_command_prefixes {
                if matches_denied_prefix(cmd, denied) {
                    return PermissionOutcome::Deny(format!(
                        "命令命中禁止前缀规则 '{denied}'"
                    ));
                }
            }
        }
    }

    if mode == PermissionMode::AutoApprove || session_allow_all {
        return PermissionOutcome::Allow;
    }

    // 3. Ask mode checks:
    match tool_name {
        "bash" => {
            let cmd = input.get("command").and_then(Value::as_str).unwrap_or("");
            let bypass = input
                .get("bypass_sandbox")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let is_allowed = policy
                .allowed_command_prefixes
                .iter()
                .chain(session_allowed_prefixes.iter())
                .any(|p| matches_allowed_prefix(cmd, p));

            if let Some(danger) = is_destructive_shell(cmd) {
                return PermissionOutcome::Ask {
                    reason: danger.to_string(),
                    suggested_prefix: String::new(),
                };
            }
            if bypass && !is_allowed {
                return PermissionOutcome::Ask {
                    reason: "请求脱离终端沙箱执行命令 (bypass_sandbox=true)".to_string(),
                    suggested_prefix: suggested_prefix(cmd).unwrap_or_default(),
                };
            }
            PermissionOutcome::Allow
        }
        "write_file" | "edit_file" => {
            if let Some(raw_p) = input.get("path").and_then(Value::as_str) {
                let target = if Path::new(raw_p).is_absolute() {
                    Path::new(raw_p).to_path_buf()
                } else {
                    workspace.join(raw_p)
                };
                if !path_stays_inside(&target, workspace) {
                    return PermissionOutcome::Ask {
                        reason: format!("请求修改工作区目录外的文件: {raw_p}"),
                        suggested_prefix: String::new(),
                    };
                }
            }
            PermissionOutcome::Allow
        }
        _ => PermissionOutcome::Allow,
    }
}

pub fn path_stays_inside(target: &Path, root: &Path) -> bool {
    let norm_root = lexical_clean(root);
    let norm_target = lexical_clean(target);
    norm_target.starts_with(&norm_root)
}

fn lexical_clean(p: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for comp in p.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                let _ = out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
