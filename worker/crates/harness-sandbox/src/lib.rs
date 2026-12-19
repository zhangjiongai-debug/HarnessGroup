use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("failed to spawn shell command: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("command timed out after {0}s")]
    Timeout(u64),
    #[error("command cancelled")]
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub enabled: bool,
    pub allow_network: bool,
    pub workspace: PathBuf,
    pub cwd: PathBuf,
    pub extra_writable_paths: Vec<String>,
    pub protected_write_paths: Vec<String>,
    pub extra_env: Vec<(String, String)>,
}

impl SandboxConfig {
    pub fn new(workspace: PathBuf, cwd: Option<PathBuf>) -> Self {
        let cwd_path = cwd.unwrap_or_else(|| workspace.clone());
        Self {
            enabled: true,
            allow_network: false,
            workspace,
            cwd: cwd_path,
            extra_writable_paths: Vec::new(),
            protected_write_paths: Vec::new(),
            extra_env: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShellExecResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub sandboxed: bool,
    pub timed_out: bool,
    pub likely_sandbox_violation: bool,
}

/// Tracks all Unix process groups spawned during a stateless Run so that Drop or Cancel
/// forcefully reaps every child and grandchild process (`SIGTERM -> SIGKILL`).
#[derive(Debug, Default)]
pub struct ProcessRegistry {
    pgids: Mutex<HashSet<i32>>,
}

impl ProcessRegistry {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn register(&self, pgid: i32) {
        if pgid > 1 {
            if let Ok(mut set) = self.pgids.lock() {
                set.insert(pgid);
            }
        }
    }

    pub fn unregister(&self, pgid: i32) {
        if let Ok(mut set) = self.pgids.lock() {
            set.remove(&pgid);
        }
    }

    pub fn kill_all_now(&self) {
        let targets: Vec<i32> = match self.pgids.lock() {
            Ok(mut set) => set.drain().collect(),
            Err(_) => return,
        };
        #[cfg(unix)]
        for pgid in targets {
            if pgid > 1 {
                // SAFETY: sending signals to a registered negative PGID / killpg.
                unsafe {
                    let _ = libc::killpg(pgid, libc::SIGTERM);
                    let _ = libc::killpg(pgid, libc::SIGKILL);
                }
            }
        }
    }
}

impl Drop for ProcessRegistry {
    fn drop(&mut self) {
        self.kill_all_now();
    }
}

struct ProcessGroupDropGuard {
    pgid: i32,
    registry: Arc<ProcessRegistry>,
    disarmed: bool,
}

impl Drop for ProcessGroupDropGuard {
    fn drop(&mut self) {
        self.registry.unregister(self.pgid);
        if !self.disarmed && self.pgid > 1 {
            #[cfg(unix)]
            unsafe {
                let _ = libc::killpg(self.pgid, libc::SIGKILL);
            }
        }
    }
}

pub const SANDBOX_EXEC_PATH: &str = "/usr/bin/sandbox-exec";

/// Returns true if the current process is already confined by an outer macOS Seatbelt sandbox
/// (where XNU forbids nested `sandbox_apply`).
#[cfg(target_os = "macos")]
pub fn is_process_already_sandboxed() -> bool {
    type SandboxCheckFn = unsafe extern "C" fn(libc::pid_t, *const libc::c_char, libc::c_int) -> libc::c_int;
    unsafe {
        let sym = libc::dlsym(libc::RTLD_DEFAULT, c"sandbox_check".as_ptr());
        if sym.is_null() {
            return false;
        }
        let check: SandboxCheckFn = std::mem::transmute(sym);
        check(libc::getpid(), std::ptr::null(), 0) != 0
    }
}

#[cfg(not(target_os = "macos"))]
pub fn is_process_already_sandboxed() -> bool {
    Path::new("/.dockerenv").exists()
}

pub fn can_apply_seatbelt() -> bool {
    #[cfg(target_os = "macos")]
    {
        Path::new(SANDBOX_EXEC_PATH).is_file() && !is_process_already_sandboxed()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn escape_sbpl(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

fn home_dir_string() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/Users/Shared".to_string())
}

fn lexical_normalize(raw_path: &str) -> String {
    let abs = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        let cwd = std::env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| "/tmp".to_string());
        format!("{}/{}", cwd.trim_end_matches('/'), raw_path)
    };
    let mut stack: Vec<&str> = Vec::new();
    for part in abs.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            let _ = stack.pop();
        } else {
            stack.push(part);
        }
    }
    if stack.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", stack.join("/"))
    }
}

#[cfg(unix)]
fn posix_resolve_path(normalized: &str) -> Option<String> {
    let try_realpath = |p: &str| -> Option<String> {
        let c_path = CString::new(p).ok()?;
        unsafe {
            let ptr = libc::realpath(c_path.as_ptr(), std::ptr::null_mut());
            if ptr.is_null() {
                return None;
            }
            let resolved = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            libc::free(ptr.cast());
            Some(resolved)
        }
    };

    if let Some(direct) = try_realpath(normalized) {
        return Some(direct);
    }
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    for split_idx in (1..parts.len()).rev() {
        let ancestor = format!("/{}", parts[..split_idx].join("/"));
        if let Some(resolved_anc) = try_realpath(&ancestor) {
            let suffix = parts[split_idx..].join("/");
            return if resolved_anc == "/" {
                Some(format!("/{suffix}"))
            } else {
                Some(format!("{resolved_anc}/{suffix}"))
            };
        }
    }
    None
}

#[cfg(not(unix))]
fn posix_resolve_path(normalized: &str) -> Option<String> {
    std::fs::canonicalize(normalized)
        .ok()
        .and_then(|p| p.to_str().map(ToOwned::to_owned))
}

fn private_symlink_variants(path: &str) -> Vec<String> {
    let mut out = vec![path.to_string()];
    for root in ["/tmp", "/var", "/etc"] {
        let priv_root = format!("/private{root}");
        if path == root || path.starts_with(&format!("{root}/")) {
            out.push(format!("/private{path}"));
        } else if path == priv_root || path.starts_with(&format!("{priv_root}/")) {
            out.push(path.trim_start_matches("/private").to_string());
        }
    }
    out
}

pub fn expanded_paths(raw_paths: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    let home = home_dir_string();

    for item in raw_paths {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let tilde_expanded = if trimmed == "~" {
            home.clone()
        } else if let Some(rest) = trimmed.strip_prefix("~/") {
            format!("{home}/{rest}")
        } else {
            trimmed.to_string()
        };

        let lexical = lexical_normalize(&tilde_expanded);
        let mut bases = vec![lexical.clone()];
        if let Some(real) = posix_resolve_path(&lexical) {
            bases.push(real);
        }
        for base in bases {
            for candidate in private_symlink_variants(&base) {
                if !candidate.is_empty() && candidate != "/" && seen.insert(candidate.clone()) {
                    result.push(candidate);
                }
            }
        }
    }
    result
}

/// Generates a macOS Seatbelt (`sandbox-exec`) SBPL profile matching HarnessStudio's Standard Sandbox Mode.
pub fn generate_seatbelt_profile(config: &SandboxConfig) -> String {
    let ws_str = config.workspace.to_string_lossy().into_owned();
    let cwd_str = config.cwd.to_string_lossy().into_owned();
    let tmp_env = std::env::temp_dir().to_string_lossy().into_owned();

    let mut raw_writable = vec![
        "/tmp".to_string(),
        "/private/tmp".to_string(),
        "/var/folders".to_string(),
        "/private/var/folders".to_string(),
        tmp_env,
        ws_str.clone(),
        cwd_str.clone(),
    ];
    raw_writable.extend(config.extra_writable_paths.iter().cloned());
    let writable_roots = expanded_paths(&raw_writable);

    let home = home_dir_string();
    let sensitive_subpaths = expanded_paths(&[
        format!("{home}/.ssh"),
        format!("{home}/.gnupg"),
        format!("{home}/.aws"),
        format!("{home}/.kube"),
        format!("{home}/.config/gh"),
        format!("{home}/Library/Keychains"),
    ]);
    let sensitive_literals = expanded_paths(&[
        format!("{home}/.netrc"),
        format!("{home}/.npmrc"),
        format!("{home}/.pypirc"),
    ]);

    let mut raw_protected = sensitive_subpaths.clone();
    raw_protected.extend(config.protected_write_paths.iter().cloned());
    raw_protected.push(format!("{}/.git/hooks", ws_str.trim_end_matches('/')));
    raw_protected.push(format!("{}/.git/hooks", cwd_str.trim_end_matches('/')));
    let hard_protected_writes = expanded_paths(&raw_protected);

    let mut lines = vec![
        "(version 1)".to_string(),
        "(allow default)".to_string(),
    ];

    if !config.allow_network {
        lines.push("(deny network*)".to_string());
        lines.push("(allow network-outbound (literal \"/private/var/run/syslog\") (literal \"/var/run/syslog\"))".to_string());
        let local_unix_roots = expanded_paths(&[
            "/tmp".to_string(),
            "/private/tmp".to_string(),
            "/var/folders".to_string(),
            "/private/var/folders".to_string(),
            ws_str.clone(),
            cwd_str.clone(),
        ]);
        if !local_unix_roots.is_empty() {
            let filters: Vec<String> = local_unix_roots
                .iter()
                .map(|p| format!("(subpath \"{}\")", escape_sbpl(p)))
                .collect();
            let joined = filters.join(" ");
            lines.push(format!("(allow network-outbound {joined})"));
            lines.push(format!("(allow network-bind {joined})"));
        }
    }

    lines.push("(deny file-write*)".to_string());
    let mut allow_write: Vec<String> = vec![
        "(literal \"/dev/null\")".to_string(),
        "(literal \"/dev/zero\")".to_string(),
        "(literal \"/dev/random\")".to_string(),
        "(literal \"/dev/urandom\")".to_string(),
        "(literal \"/dev/tty\")".to_string(),
        "(literal \"/dev/ptmx\")".to_string(),
        "(literal \"/dev/dtracehelper\")".to_string(),
        "(subpath \"/dev/fd\")".to_string(),
        "(regex #\"^/dev/ttys[0-9]+$\")".to_string(),
    ];
    for path in &writable_roots {
        allow_write.push(format!("(subpath \"{}\")", escape_sbpl(path)));
    }
    lines.push(format!("(allow file-write*\n  {})", allow_write.join("\n  ")));

    if !hard_protected_writes.is_empty() {
        let clauses: Vec<String> = hard_protected_writes
            .iter()
            .map(|p| format!("(subpath \"{}\")", escape_sbpl(p)))
            .collect();
        lines.push(format!("(deny file-write*\n  {})", clauses.join("\n  ")));
    }
    if !sensitive_literals.is_empty() {
        let clauses: Vec<String> = sensitive_literals
            .iter()
            .map(|p| format!("(literal \"{}\")", escape_sbpl(p)))
            .collect();
        lines.push(format!("(deny file-write*\n  {})", clauses.join("\n  ")));
    }

    let ws_expanded: HashSet<String> = expanded_paths(&[ws_str, cwd_str]).into_iter().collect();
    let mut deny_read: Vec<String> = sensitive_subpaths
        .iter()
        .filter(|secret| {
            !ws_expanded
                .iter()
                .any(|ws| ws == *secret || ws.starts_with(&format!("{secret}/")))
        })
        .map(|p| format!("(subpath \"{}\")", escape_sbpl(p)))
        .collect();
    for lit in &sensitive_literals {
        deny_read.push(format!("(literal \"{}\")", escape_sbpl(lit)));
    }
    if !deny_read.is_empty() {
        lines.push(format!("(deny file-read-data\n  {})", deny_read.join("\n  ")));
    }

    lines.join("\n")
}

/// Validates an SBPL profile string via macOS `libsandbox.1.dylib` (`sandbox_compile_string`)
/// without mutating the current process. Returns `None` if valid, or the compiler error message.
#[cfg(target_os = "macos")]
pub fn validate_seatbelt_profile(profile: &str) -> Option<String> {
    type CompileFn = unsafe extern "C" fn(
        *const libc::c_char,
        *mut libc::c_void,
        *mut *mut libc::c_char,
    ) -> *mut libc::c_void;
    type FreeFn = unsafe extern "C" fn(*mut libc::c_void);

    let c_profile = CString::new(profile).ok()?;
    unsafe {
        let handle = libc::dlopen(c"/usr/lib/libsandbox.1.dylib".as_ptr(), libc::RTLD_NOW);
        if handle.is_null() {
            return None;
        }
        let compile_sym = libc::dlsym(handle, c"sandbox_compile_string".as_ptr());
        let free_sym = libc::dlsym(handle, c"sandbox_free_profile".as_ptr());
        if compile_sym.is_null() || free_sym.is_null() {
            return None;
        }
        let compile: CompileFn = std::mem::transmute(compile_sym);
        let free_prof: FreeFn = std::mem::transmute(free_sym);
        let mut err_ptr: *mut libc::c_char = std::ptr::null_mut();
        let compiled = compile(c_profile.as_ptr(), std::ptr::null_mut(), &mut err_ptr);
        if !compiled.is_null() {
            free_prof(compiled);
            return None;
        }
        if !err_ptr.is_null() {
            let msg = CStr::from_ptr(err_ptr).to_string_lossy().into_owned();
            libc::free(err_ptr.cast());
            return Some(msg);
        }
        Some("unknown sandbox_compile_string error".to_string())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn validate_seatbelt_profile(_profile: &str) -> Option<String> {
    None
}

pub fn looks_like_sandbox_violation(output: &str, exit_code: i32) -> bool {
    if exit_code == 0 {
        return false;
    }
    let lower = output.to_lowercase();
    let signals = [
        "operation not permitted",
        "read-only file system",
        "network is unreachable",
        "nodename nor servname provided",
        "could not resolve host",
        "failed to connect to",
        "temporary failure in name resolution",
        "permission denied",
    ];
    signals.iter().any(|s| lower.contains(s))
}

/// Runs a zsh shell command inside the macOS Seatbelt sandbox (when enabled & supported)
/// and inside an isolated Unix process group tracked by `registry` for zero-orphan cleanup.
pub async fn run_shell_command(
    command: &str,
    config: &SandboxConfig,
    timeout: Duration,
    registry: &Arc<ProcessRegistry>,
    cancel: &CancellationToken,
) -> Result<ShellExecResult, SandboxError> {
    let shell_bin = if Path::new("/bin/zsh").exists() {
        "/bin/zsh"
    } else {
        "/bin/sh"
    };

    let (exe, args, sandboxed) = if config.enabled && can_apply_seatbelt() {
        let profile = generate_seatbelt_profile(config);
        if validate_seatbelt_profile(&profile).is_none() {
            (
                SANDBOX_EXEC_PATH.to_string(),
                vec![
                    "-p".to_string(),
                    profile,
                    shell_bin.to_string(),
                    "-lc".to_string(),
                    command.to_string(),
                ],
                true,
            )
        } else {
            (
                shell_bin.to_string(),
                vec!["-lc".to_string(), command.to_string()],
                false,
            )
        }
    } else {
        (
            shell_bin.to_string(),
            vec!["-lc".to_string(), command.to_string()],
            false,
        )
    };

    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .current_dir(&config.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in &config.extra_env {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    let mut child = cmd.spawn()?;
    let pgid = child.id().and_then(|id| i32::try_from(id).ok()).unwrap_or(0);
    registry.register(pgid);
    let mut guard = ProcessGroupDropGuard {
        pgid,
        registry: Arc::clone(registry),
        disarmed: false,
    };

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe.take() {
            let _ = r.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe.take() {
            let _ = r.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let wait_outcome = tokio::select! {
        _ = cancel.cancelled() => {
            Err(SandboxError::Cancelled)
        }
        res = tokio::time::timeout(timeout, child.wait()) => {
            match res {
                Ok(Ok(status)) => Ok(status),
                Ok(Err(e)) => Err(SandboxError::Spawn(e)),
                Err(_) => Err(SandboxError::Timeout(timeout.as_secs())),
            }
        }
    };

    match wait_outcome {
        Ok(status) => {
            guard.disarmed = true;
            // Also reap any background sub-processes left in the same process group.
            #[cfg(unix)]
            if pgid > 1 {
                unsafe {
                    let _ = libc::killpg(pgid, libc::SIGKILL);
                }
            }
            let stdout = stdout_task.await.unwrap_or_default();
            let stderr = stderr_task.await.unwrap_or_default();
            let exit_code = status.code().unwrap_or(-1);
            let combined = format!("{stdout}\n{stderr}");
            let violation = sandboxed && looks_like_sandbox_violation(&combined, exit_code);
            Ok(ShellExecResult {
                stdout,
                stderr,
                exit_code,
                sandboxed,
                timed_out: false,
                likely_sandbox_violation: violation,
            })
        }
        Err(SandboxError::Timeout(_)) => {
            #[cfg(unix)]
            if pgid > 1 {
                unsafe {
                    let _ = libc::killpg(pgid, libc::SIGKILL);
                }
            }
            guard.disarmed = true;
            let stdout = stdout_task.await.unwrap_or_default();
            let stderr = stderr_task.await.unwrap_or_default();
            Ok(ShellExecResult {
                stdout,
                stderr,
                exit_code: 124,
                sandboxed,
                timed_out: true,
                likely_sandbox_violation: false,
            })
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn seatbelt_profile_compiles_cleanly_on_macos() {
        let cfg = SandboxConfig::new(PathBuf::from("/tmp/harness-test-ws"), None);
        let profile = generate_seatbelt_profile(&cfg);
        assert!(profile.contains("(deny network*)"));
        assert!(profile.contains("(deny file-write*)"));
        assert!(profile.contains("/private/tmp/harness-test-ws"));
        let err = validate_seatbelt_profile(&profile);
        assert!(err.is_none(), "SBPL compile error: {err:?}");
    }

    #[tokio::test]
    async fn process_group_runs_and_cleans_up() {
        let dir = std::env::temp_dir().join("harness-sb-test");
        let _ = std::fs::create_dir_all(&dir);
        let cfg = SandboxConfig::new(dir, None);
        let reg = ProcessRegistry::new();
        let cancel = CancellationToken::new();
        let res = run_shell_command("printf 'hello-sandbox'", &cfg, Duration::from_secs(10), &reg, &cancel)
            .await
            .unwrap();
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout, "hello-sandbox");
    }
}
