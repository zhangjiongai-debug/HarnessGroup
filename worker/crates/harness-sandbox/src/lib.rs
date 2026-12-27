use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxBackend {
    Seatbelt,
    Bwrap,
    Landlock,
    ContainerPassthrough,
    OuterSeatbelt,
    None,
}

impl SandboxBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Seatbelt => "seatbelt",
            Self::Bwrap => "bwrap",
            Self::Landlock => "landlock",
            Self::ContainerPassthrough => "container_passthrough",
            Self::OuterSeatbelt => "outer_seatbelt",
            Self::None => "none",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Seatbelt => "macOS Seatbelt",
            Self::Bwrap => "Linux Bubblewrap (bwrap)",
            Self::Landlock => "Linux Landlock",
            Self::ContainerPassthrough => "容器直通",
            Self::OuterSeatbelt => "外层 macOS Seatbelt",
            Self::None => "无可用隔离后端",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxCapabilities {
    pub backend: SandboxBackend,
    pub filesystem_isolation: bool,
    pub network_isolation: bool,
    pub in_container: bool,
    pub detail: String,
    pub landlock_abi: i32,
    pub bwrap_available: bool,
    pub bwrap_path: Option<PathBuf>,
    pub bwrap_unshare_net: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveSandboxStatus {
    pub backend: SandboxBackend,
    pub enabled: bool,
    pub filesystem_restricted: bool,
    pub network_restricted: bool,
    pub in_container: bool,
    pub detail: String,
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
    /// Loopback model ports that must remain reachable even when `!allow_network`.
    pub allowed_localhost_ports: Vec<u16>,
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
            allowed_localhost_ports: Vec::new(),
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
    pub backend: SandboxBackend,
    pub filesystem_restricted: bool,
    pub network_restricted: bool,
    pub detail: String,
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
                // SAFETY: sending signals to a registered PGID via killpg.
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

/// Inputs collected when probing Linux terminal isolation capabilities.
/// Kept platform-independent so bare-metal, container, bwrap, Landlock, and degraded
/// classifications can be exhaustively verified on any host OS.
#[derive(Debug, Clone, Default)]
pub struct LinuxProbeInput {
    pub in_container: bool,
    pub container_marker: Option<String>,
    pub bwrap_path: Option<PathBuf>,
    pub bwrap_fs_works: bool,
    pub bwrap_net_works: bool,
    pub landlock_abi: i32,
}

pub fn detect_container_from_signals(
    has_dockerenv: bool,
    has_containerenv: bool,
    cgroup_text: &str,
    k8s_service_host: Option<&str>,
    container_env_var: Option<&str>,
) -> Option<String> {
    if has_dockerenv {
        return Some("/.dockerenv".to_string());
    }
    if has_containerenv {
        return Some("/run/.containerenv".to_string());
    }
    if let Some(host) = k8s_service_host {
        if !host.trim().is_empty() {
            return Some("KUBERNETES_SERVICE_HOST".to_string());
        }
    }
    if let Some(val) = container_env_var {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(format!("container={trimmed}"));
        }
    }
    let lower = cgroup_text.to_lowercase();
    for marker in ["kubepods", "docker", "containerd", "podman", "crio", "lxc"] {
        if lower.contains(marker) {
            return Some(format!("cgroup:{marker}"));
        }
    }
    None
}

pub fn classify_linux_capabilities(input: &LinuxProbeInput) -> SandboxCapabilities {
    if input.bwrap_fs_works && input.bwrap_path.is_some() {
        let detail = if input.bwrap_net_works {
            "Linux Bubblewrap (bwrap) 可用，支持只读根文件系统挂载、敏感目录遮蔽与 --unshare-net 网络隔离"
                .to_string()
        } else {
            "Linux Bubblewrap (bwrap) 可用，支持文件系统隔离；当前环境不支持 --unshare-net，网络限制未生效"
                .to_string()
        };
        return SandboxCapabilities {
            backend: SandboxBackend::Bwrap,
            filesystem_isolation: true,
            network_isolation: input.bwrap_net_works,
            in_container: input.in_container,
            detail,
            landlock_abi: input.landlock_abi.max(0),
            bwrap_available: true,
            bwrap_path: input.bwrap_path.clone(),
            bwrap_unshare_net: input.bwrap_net_works,
        };
    }

    if input.landlock_abi >= 1 {
        let net_ok = input.landlock_abi >= 4;
        let detail = if net_ok {
            format!(
                "Linux Landlock (ABI v{}) 可用，支持内核级目录写白名单与 TCP 网络限制（未检测到可用 bwrap；敏感目录读限制与白名单内子路径黑名单需依赖 bwrap）",
                input.landlock_abi
            )
        } else {
            format!(
                "Linux Landlock (ABI v{}) 可用，仅支持内核级目录写白名单，不支持网络隔离（建议安装 bubblewrap 以启用完整文件与网络隔离）",
                input.landlock_abi
            )
        };
        return SandboxCapabilities {
            backend: SandboxBackend::Landlock,
            filesystem_isolation: true,
            network_isolation: net_ok,
            in_container: input.in_container,
            detail,
            landlock_abi: input.landlock_abi,
            bwrap_available: false,
            bwrap_path: input.bwrap_path.clone(),
            bwrap_unshare_net: false,
        };
    }

    if input.in_container {
        let marker = input
            .container_marker
            .as_deref()
            .unwrap_or("container runtime");
        return SandboxCapabilities {
            backend: SandboxBackend::ContainerPassthrough,
            filesystem_isolation: false,
            network_isolation: false,
            in_container: true,
            detail: format!(
                "检测到容器环境（{marker}），且 bwrap 与 Landlock 均不可用，终端命令采用直通模式；工作端无法核验宿主机或外层容器的文件与网络限制"
            ),
            landlock_abi: input.landlock_abi.max(0),
            bwrap_available: input.bwrap_fs_works,
            bwrap_path: input.bwrap_path.clone(),
            bwrap_unshare_net: input.bwrap_net_works,
        };
    }

    SandboxCapabilities {
        backend: SandboxBackend::None,
        filesystem_isolation: false,
        network_isolation: false,
        in_container: false,
        detail: "未检测到可用的 Linux 隔离后端（无可用 bwrap 且内核不支持 Landlock），终端命令将无沙箱直接执行；建议安装 bubblewrap 或升级内核"
            .to_string(),
        landlock_abi: 0,
        bwrap_available: false,
        bwrap_path: input.bwrap_path.clone(),
        bwrap_unshare_net: false,
    }
}

pub fn effective_sandbox_status(
    enabled: bool,
    allow_network: bool,
    caps: &SandboxCapabilities,
) -> EffectiveSandboxStatus {
    if !enabled {
        return EffectiveSandboxStatus {
            backend: caps.backend,
            enabled: false,
            filesystem_restricted: false,
            network_restricted: false,
            in_container: caps.in_container,
            detail: "策略已关闭终端沙箱；文件与网络限制均未生效".to_string(),
        };
    }
    let fs_restricted = caps.filesystem_isolation;
    let net_restricted = !allow_network && caps.network_isolation;
    let detail = match caps.backend {
        SandboxBackend::Seatbelt | SandboxBackend::Bwrap | SandboxBackend::Landlock => {
            let fs_label = if fs_restricted { "生效" } else { "未生效" };
            let net_label = if allow_network {
                "策略允许联网"
            } else if net_restricted {
                "已阻断"
            } else {
                "未生效（当前后端不支持网络隔离）"
            };
            format!(
                "{}：文件限制{}，网络限制{}。{}",
                caps.backend.display_name(),
                fs_label,
                net_label,
                caps.detail
            )
        }
        SandboxBackend::ContainerPassthrough
        | SandboxBackend::OuterSeatbelt
        | SandboxBackend::None => caps.detail.clone(),
    };
    EffectiveSandboxStatus {
        backend: caps.backend,
        enabled: true,
        filesystem_restricted: fs_restricted,
        network_restricted: net_restricted,
        in_container: caps.in_container,
        detail,
    }
}

/// Returns true if the current process is already confined by an outer macOS Seatbelt sandbox
/// (where XNU forbids nested `sandbox_apply`) or running inside a Linux container.
#[cfg(target_os = "macos")]
pub fn is_process_already_sandboxed() -> bool {
    type SandboxCheckFn =
        unsafe extern "C" fn(libc::pid_t, *const libc::c_char, libc::c_int) -> libc::c_int;
    unsafe {
        let sym = libc::dlsym(libc::RTLD_DEFAULT, c"sandbox_check".as_ptr());
        if sym.is_null() {
            return false;
        }
        let check: SandboxCheckFn = std::mem::transmute(sym);
        check(libc::getpid(), std::ptr::null(), 0) != 0
    }
}

#[cfg(target_os = "linux")]
pub fn is_process_already_sandboxed() -> bool {
    detect_linux_container().is_some()
}

#[cfg(all(not(target_os = "macos"), not(target_os = "linux")))]
pub fn is_process_already_sandboxed() -> bool {
    Path::new("/.dockerenv").exists()
}

#[cfg(target_os = "linux")]
fn detect_linux_container() -> Option<String> {
    let has_dockerenv = Path::new("/.dockerenv").exists();
    let has_containerenv = Path::new("/run/.containerenv").exists();
    let cgroup_text = std::fs::read_to_string("/proc/1/cgroup").unwrap_or_default();
    let k8s_host = std::env::var("KUBERNETES_SERVICE_HOST").ok();
    let container_var = std::env::var("container").ok();
    detect_container_from_signals(
        has_dockerenv,
        has_containerenv,
        &cgroup_text,
        k8s_host.as_deref(),
        container_var.as_deref(),
    )
}

#[cfg(target_os = "linux")]
fn find_bwrap_binary() -> Option<PathBuf> {
    for candidate in ["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("bwrap");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn probe_bwrap_binary(bwrap: &Path) -> (bool, bool) {
    let run_probe = |extra: &[&str]| -> bool {
        let mut cmd = std::process::Command::new(bwrap);
        cmd.args(["--die-with-parent", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"]);
        cmd.args(extra);
        cmd.args(["--", "/bin/sh", "-c", "true"]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.status().map(|s| s.success()).unwrap_or(false)
    };
    let fs_works = run_probe(&[]);
    let net_works = if fs_works {
        run_probe(&["--unshare-net"])
    } else {
        false
    };
    (fs_works, net_works)
}

#[cfg(target_os = "linux")]
mod linux_landlock {
    use super::*;
    use std::os::unix::ffi::OsStrExt;

    // Linux syscall numbers for Landlock (identical on x86_64, aarch64, riscv64, etc. since Linux 5.13).
    const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
    const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
    const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;

    const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1 << 0;
    const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;
    const LANDLOCK_RULE_NET_PORT: u32 = 2;

    const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
    const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
    const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
    const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
    const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
    const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
    const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
    const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
    const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
    const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
    const LANDLOCK_ACCESS_FS_REFER: u64 = 1 << 13; // ABI v2+
    const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14; // ABI v3+

    const LANDLOCK_ACCESS_NET_BIND_TCP: u64 = 1 << 0; // ABI v4+
    const LANDLOCK_ACCESS_NET_CONNECT_TCP: u64 = 1 << 1; // ABI v4+

    #[repr(C)]
    struct LandlockRulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
    }

    #[repr(C, packed)]
    struct LandlockPathBeneathAttr {
        allowed_access: u64,
        parent_fd: libc::c_int,
    }

    #[repr(C)]
    struct LandlockNetPortAttr {
        allowed_access: u64,
        port: u64,
    }

    pub fn probe_abi() -> i32 {
        // SAFETY: passing null attr and size 0 with VERSION flag queries kernel ABI version.
        let ret = unsafe {
            libc::syscall(
                SYS_LANDLOCK_CREATE_RULESET,
                std::ptr::null::<libc::c_void>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        };
        if ret >= 1 {
            ret as i32
        } else {
            0
        }
    }

    pub fn write_mask_for_abi(abi: i32) -> u64 {
        let mut mask = LANDLOCK_ACCESS_FS_WRITE_FILE
            | LANDLOCK_ACCESS_FS_REMOVE_DIR
            | LANDLOCK_ACCESS_FS_REMOVE_FILE
            | LANDLOCK_ACCESS_FS_MAKE_CHAR
            | LANDLOCK_ACCESS_FS_MAKE_DIR
            | LANDLOCK_ACCESS_FS_MAKE_REG
            | LANDLOCK_ACCESS_FS_MAKE_SOCK
            | LANDLOCK_ACCESS_FS_MAKE_FIFO
            | LANDLOCK_ACCESS_FS_MAKE_BLOCK
            | LANDLOCK_ACCESS_FS_MAKE_SYM;
        if abi >= 2 {
            mask |= LANDLOCK_ACCESS_FS_REFER;
        }
        if abi >= 3 {
            mask |= LANDLOCK_ACCESS_FS_TRUNCATE;
        }
        mask
    }

    /// Applies Landlock filesystem write whitelist (and TCP network restriction on ABI v4+
    /// when `!allow_network`) to the calling child process inside `pre_exec`.
    pub fn apply_to_current_process(
        writable_paths: &[CString],
        allow_network: bool,
        allowed_ports: &[u16],
        abi: i32,
    ) -> std::io::Result<()> {
        let handled_fs = write_mask_for_abi(abi);
        let handled_net = if abi >= 4 && !allow_network {
            LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP
        } else {
            0
        };
        let attr = LandlockRulesetAttr {
            handled_access_fs: handled_fs,
            handled_access_net: handled_net,
        };
        let attr_size = if abi >= 4 {
            std::mem::size_of::<LandlockRulesetAttr>()
        } else {
            std::mem::size_of::<u64>()
        };
        // SAFETY: invoking Linux Landlock syscalls in child pre_exec with valid C structs.
        unsafe {
            let ruleset_fd = libc::syscall(
                SYS_LANDLOCK_CREATE_RULESET,
                (&attr as *const LandlockRulesetAttr).cast::<libc::c_void>(),
                attr_size,
                0u32,
            );
            if ruleset_fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let ruleset_fd = ruleset_fd as libc::c_int;

            for c_path in writable_paths {
                let fd = libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC);
                if fd < 0 {
                    continue;
                }
                let mut st: libc::stat = std::mem::zeroed();
                let is_dir = libc::fstat(fd, &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR;
                // Landlock rejects directory-only access rights on non-directory fds.
                let allowed = if is_dir {
                    handled_fs
                } else {
                    handled_fs & (LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_TRUNCATE)
                };
                if allowed != 0 {
                    let rule = LandlockPathBeneathAttr {
                        allowed_access: allowed,
                        parent_fd: fd,
                    };
                    let _ = libc::syscall(
                        SYS_LANDLOCK_ADD_RULE,
                        ruleset_fd,
                        LANDLOCK_RULE_PATH_BENEATH,
                        (&rule as *const LandlockPathBeneathAttr).cast::<libc::c_void>(),
                        0u32,
                    );
                }
                libc::close(fd);
            }

            if (handled_net & LANDLOCK_ACCESS_NET_CONNECT_TCP) != 0 {
                for &port in allowed_ports {
                    if port == 0 {
                        continue;
                    }
                    let net_rule = LandlockNetPortAttr {
                        allowed_access: LANDLOCK_ACCESS_NET_CONNECT_TCP,
                        port: u64::from(port),
                    };
                    let _ = libc::syscall(
                        SYS_LANDLOCK_ADD_RULE,
                        ruleset_fd,
                        LANDLOCK_RULE_NET_PORT,
                        (&net_rule as *const LandlockNetPortAttr).cast::<libc::c_void>(),
                        0u32,
                    );
                }
            }

            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                let err = std::io::Error::last_os_error();
                libc::close(ruleset_fd);
                return Err(err);
            }
            let restrict_ret = libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset_fd, 0u32);
            let err = if restrict_ret != 0 {
                Some(std::io::Error::last_os_error())
            } else {
                None
            };
            libc::close(ruleset_fd);
            if let Some(e) = err {
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn collect_writable_cstrings(config: &SandboxConfig) -> Vec<CString> {
        let mut raw = vec![
            "/tmp".to_string(),
            "/var/tmp".to_string(),
            "/dev/null".to_string(),
            "/dev/zero".to_string(),
            "/dev/tty".to_string(),
            "/dev/ptmx".to_string(),
            "/dev/pts".to_string(),
            config.workspace.to_string_lossy().into_owned(),
            config.cwd.to_string_lossy().into_owned(),
        ];
        raw.extend(config.extra_writable_paths.iter().cloned());
        expanded_paths(&raw)
            .into_iter()
            .filter_map(|p| CString::new(Path::new(&p).as_os_str().as_bytes()).ok())
            .collect()
    }
}

pub fn probe_sandbox_capabilities() -> SandboxCapabilities {
    static CACHED: OnceLock<SandboxCapabilities> = OnceLock::new();
    CACHED.get_or_init(probe_sandbox_capabilities_uncached).clone()
}

fn probe_sandbox_capabilities_uncached() -> SandboxCapabilities {
    #[cfg(target_os = "macos")]
    {
        if is_process_already_sandboxed() {
            return SandboxCapabilities {
                backend: SandboxBackend::OuterSeatbelt,
                filesystem_isolation: false,
                network_isolation: false,
                in_container: false,
                detail: "当前进程已被外层 macOS Seatbelt 包裹（系统禁止嵌套 sandbox-exec），工作端无法按本次策略独立施加或核验外层文件与网络限制".to_string(),
                landlock_abi: 0,
                bwrap_available: false,
                bwrap_path: None,
                bwrap_unshare_net: false,
            };
        }
        if Path::new(SANDBOX_EXEC_PATH).is_file() {
            return SandboxCapabilities {
                backend: SandboxBackend::Seatbelt,
                filesystem_isolation: true,
                network_isolation: true,
                in_container: false,
                detail: "macOS Seatbelt (sandbox-exec) 可用，支持文件写白名单、敏感目录保护与网络阻断".to_string(),
                landlock_abi: 0,
                bwrap_available: false,
                bwrap_path: None,
                bwrap_unshare_net: false,
            };
        }
        SandboxCapabilities {
            backend: SandboxBackend::None,
            filesystem_isolation: false,
            network_isolation: false,
            in_container: false,
            detail: "未找到 /usr/bin/sandbox-exec，终端命令将无沙箱直接执行".to_string(),
            landlock_abi: 0,
            bwrap_available: false,
            bwrap_path: None,
            bwrap_unshare_net: false,
        }
    }

    #[cfg(target_os = "linux")]
    {
        let container_marker = detect_linux_container();
        let bwrap_path = find_bwrap_binary();
        let (bwrap_fs_works, bwrap_net_works) = match &bwrap_path {
            Some(p) => probe_bwrap_binary(p),
            None => (false, false),
        };
        let landlock_abi = linux_landlock::probe_abi();
        classify_linux_capabilities(&LinuxProbeInput {
            in_container: container_marker.is_some(),
            container_marker,
            bwrap_path,
            bwrap_fs_works,
            bwrap_net_works,
            landlock_abi,
        })
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "linux")))]
    {
        SandboxCapabilities {
            backend: SandboxBackend::None,
            filesystem_isolation: false,
            network_isolation: false,
            in_container: false,
            detail: "当前操作系统未实现终端沙箱后端，命令将无沙箱直接执行".to_string(),
            landlock_abi: 0,
            bwrap_available: false,
            bwrap_path: None,
            bwrap_unshare_net: false,
        }
    }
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
    #[cfg(target_os = "macos")]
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

/// Builds Bubblewrap (`bwrap`) CLI arguments for Linux terminal isolation.
/// Uses read-only root, isolated `/tmp`, explicit read-write binds for workspace/cwd/extra
/// writable paths, tmpfs/null overlays for sensitive credential paths, ro-bind protection
/// for protected paths & `.git/hooks`, and `--unshare-net` when network isolation is requested.
pub fn build_bwrap_args(
    config: &SandboxConfig,
    allow_unshare_net: bool,
    shell_bin: &str,
    command: &str,
) -> Vec<String> {
    build_bwrap_args_with_exists(config, allow_unshare_net, shell_bin, command, |p| {
        Path::new(p).exists()
    })
}

pub fn build_bwrap_args_with_exists<F>(
    config: &SandboxConfig,
    allow_unshare_net: bool,
    shell_bin: &str,
    command: &str,
    exists: F,
) -> Vec<String>
where
    F: Fn(&str) -> bool,
{
    let ws_str = lexical_normalize(&config.workspace.to_string_lossy());
    let cwd_str = lexical_normalize(&config.cwd.to_string_lossy());
    let mut args = vec![
        "--die-with-parent".to_string(),
        "--ro-bind".to_string(),
        "/".to_string(),
        "/".to_string(),
        "--dev".to_string(),
        "/dev".to_string(),
        "--proc".to_string(),
        "/proc".to_string(),
        "--tmpfs".to_string(),
        "/tmp".to_string(),
    ];

    if !config.allow_network && allow_unshare_net && config.allowed_localhost_ports.is_empty() {
        args.push("--unshare-net".to_string());
    }

    let mut writable = Vec::new();
    let mut seen_writable = HashSet::new();
    let mut push_writable = |raw: &str| {
        let norm = lexical_normalize(raw);
        if norm != "/" && norm != "/tmp" && seen_writable.insert(norm.clone()) {
            writable.push(norm);
        }
    };
    push_writable(&ws_str);
    push_writable(&cwd_str);
    for p in &config.extra_writable_paths {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            continue;
        }
        let home = home_dir_string();
        let expanded = if trimmed == "~" {
            home
        } else if let Some(rest) = trimmed.strip_prefix("~/") {
            format!("{home}/{rest}")
        } else {
            trimmed.to_string()
        };
        let norm = lexical_normalize(&expanded);
        if exists(&norm) {
            push_writable(&norm);
        }
    }

    for path in &writable {
        args.push("--bind".to_string());
        args.push(path.clone());
        args.push(path.clone());
    }

    // Protect sensitive credential directories and files unless the workspace itself resides in them.
    let home = home_dir_string();
    let ws_roots = [ws_str.as_str(), cwd_str.as_str()];
    for rel in [".ssh", ".gnupg", ".aws", ".kube", ".config/gh"] {
        let secret_dir = lexical_normalize(&format!("{home}/{rel}"));
        let contains_ws = ws_roots
            .iter()
            .any(|ws| *ws == secret_dir || ws.starts_with(&format!("{secret_dir}/")));
        if !contains_ws && exists(&secret_dir) {
            args.push("--tmpfs".to_string());
            args.push(secret_dir);
        }
    }
    for rel in [".netrc", ".npmrc", ".pypirc"] {
        let secret_file = lexical_normalize(&format!("{home}/{rel}"));
        if exists(&secret_file) {
            args.push("--ro-bind".to_string());
            args.push("/dev/null".to_string());
            args.push(secret_file);
        }
    }

    // Re-apply read-only binds for protected paths and `.git/hooks` AFTER writable binds.
    let mut protected = Vec::new();
    protected.push(format!("{}/.git/hooks", ws_str.trim_end_matches('/')));
    if cwd_str != ws_str {
        protected.push(format!("{}/.git/hooks", cwd_str.trim_end_matches('/')));
    }
    for p in &config.protected_write_paths {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            continue;
        }
        let expanded = if trimmed == "~" {
            home.clone()
        } else if let Some(rest) = trimmed.strip_prefix("~/") {
            format!("{home}/{rest}")
        } else if trimmed.starts_with('/') {
            trimmed.to_string()
        } else {
            format!("{}/{}", ws_str.trim_end_matches('/'), trimmed)
        };
        protected.push(expanded);
    }
    let mut seen_protected = HashSet::new();
    for raw in protected {
        let norm = lexical_normalize(&raw);
        if norm != "/" && seen_protected.insert(norm.clone()) && exists(&norm) {
            args.push("--ro-bind".to_string());
            args.push(norm.clone());
            args.push(norm);
        }
    }

    args.push("--chdir".to_string());
    args.push(cwd_str);
    args.push("--".to_string());
    args.push(shell_bin.to_string());
    args.push("-lc".to_string());
    args.push(command.to_string());
    args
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
        let mut seen_ports = HashSet::new();
        for &port in &config.allowed_localhost_ports {
            if port > 0 && seen_ports.insert(port) {
                lines.push(format!(
                    "(allow network-outbound (remote ip \"localhost:{port}\"))"
                ));
            }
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
        "eacces",
        "erofs",
    ];
    signals.iter().any(|s| lower.contains(s))
}

/// Runs a shell command inside the platform terminal sandbox (macOS Seatbelt, Linux Bubblewrap,
/// or Linux Landlock when enabled & supported) and inside an isolated Unix process group tracked
/// by `registry` for zero-orphan cleanup.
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

    let caps = probe_sandbox_capabilities();
    let mut status = effective_sandbox_status(config.enabled, config.allow_network, &caps);

    #[allow(unused_mut)]
    let mut apply_landlock_abi: Option<i32> = None;

    let (exe, args, sandboxed) = if config.enabled {
        match caps.backend {
            SandboxBackend::Seatbelt => {
                let profile = generate_seatbelt_profile(config);
                if let Some(err) = validate_seatbelt_profile(&profile) {
                    status.filesystem_restricted = false;
                    status.network_restricted = false;
                    status.detail = format!("Seatbelt 配置校验失败（{err}），已降级为无沙箱执行");
                    (
                        shell_bin.to_string(),
                        vec!["-lc".to_string(), command.to_string()],
                        false,
                    )
                } else {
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
                }
            }
            SandboxBackend::Bwrap => {
                if let Some(bwrap_bin) = &caps.bwrap_path {
                    if !config.allow_network && !config.allowed_localhost_ports.is_empty() {
                        #[cfg(target_os = "linux")]
                        if caps.landlock_abi >= 4 {
                            apply_landlock_abi = Some(caps.landlock_abi);
                        } else {
                            status.network_restricted = false;
                        }
                        #[cfg(not(target_os = "linux"))]
                        {
                            status.network_restricted = false;
                        }
                    }
                    (
                        bwrap_bin.to_string_lossy().into_owned(),
                        build_bwrap_args(config, caps.bwrap_unshare_net, shell_bin, command),
                        true,
                    )
                } else {
                    status.filesystem_restricted = false;
                    status.network_restricted = false;
                    (
                        shell_bin.to_string(),
                        vec!["-lc".to_string(), command.to_string()],
                        false,
                    )
                }
            }
            SandboxBackend::Landlock => {
                #[cfg(target_os = "linux")]
                {
                    apply_landlock_abi = Some(caps.landlock_abi);
                    (
                        shell_bin.to_string(),
                        vec!["-lc".to_string(), command.to_string()],
                        true,
                    )
                }
                #[cfg(not(target_os = "linux"))]
                {
                    status.filesystem_restricted = false;
                    status.network_restricted = false;
                    (
                        shell_bin.to_string(),
                        vec!["-lc".to_string(), command.to_string()],
                        false,
                    )
                }
            }
            SandboxBackend::ContainerPassthrough
            | SandboxBackend::OuterSeatbelt
            | SandboxBackend::None => (
                shell_bin.to_string(),
                vec!["-lc".to_string(), command.to_string()],
                false,
            ),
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

    #[cfg(target_os = "linux")]
    if let Some(abi) = apply_landlock_abi {
        let writable = linux_landlock::collect_writable_cstrings(config);
        let allow_net = config.allow_network;
        let allowed_ports = config.allowed_localhost_ports.clone();
        // SAFETY: only calls async-signal-safe syscalls (open, fstat, close, prctl, landlock_*) in child.
        unsafe {
            cmd.pre_exec(move || {
                linux_landlock::apply_to_current_process(&writable, allow_net, &allowed_ports, abi)
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = apply_landlock_abi;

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
        Ok(exit_status) => {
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
            let exit_code = exit_status.code().unwrap_or(-1);
            let combined = format!("{stdout}\n{stderr}");
            let violation = sandboxed && looks_like_sandbox_violation(&combined, exit_code);
            Ok(ShellExecResult {
                stdout,
                stderr,
                exit_code,
                sandboxed,
                timed_out: false,
                likely_sandbox_violation: violation,
                backend: status.backend,
                filesystem_restricted: status.filesystem_restricted,
                network_restricted: status.network_restricted,
                detail: status.detail,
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
                backend: status.backend,
                filesystem_restricted: status.filesystem_restricted,
                network_restricted: status.network_restricted,
                detail: status.detail,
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
        #[cfg(target_os = "macos")]
        assert!(profile.contains("/private/tmp/harness-test-ws"));
        let err = validate_seatbelt_profile(&profile);
        assert!(err.is_none(), "SBPL compile error: {err:?}");

        let mut model_cfg = SandboxConfig::new(PathBuf::from("/tmp/harness-test-ws"), None);
        model_cfg.allowed_localhost_ports = vec![11434, 8000, 11434];
        let model_profile = generate_seatbelt_profile(&model_cfg);
        assert!(model_profile.contains("(deny network*)"));
        assert!(model_profile.contains("(allow network-outbound (remote ip \"localhost:11434\"))"));
        assert!(model_profile.contains("(allow network-outbound (remote ip \"localhost:8000\"))"));
        let model_err = validate_seatbelt_profile(&model_profile);
        assert!(model_err.is_none(), "SBPL model port compile error: {model_err:?}");
    }

    #[test]
    fn linux_classification_covers_bare_metal_bwrap_landlock_container_and_none() {
        // 1. Bare metal with full bwrap (fs + net)
        let bwrap_full = classify_linux_capabilities(&LinuxProbeInput {
            in_container: false,
            container_marker: None,
            bwrap_path: Some(PathBuf::from("/usr/bin/bwrap")),
            bwrap_fs_works: true,
            bwrap_net_works: true,
            landlock_abi: 3,
        });
        assert_eq!(bwrap_full.backend, SandboxBackend::Bwrap);
        assert!(bwrap_full.filesystem_isolation);
        assert!(bwrap_full.network_isolation);
        assert!(!bwrap_full.in_container);
        let eff_net_off = effective_sandbox_status(true, false, &bwrap_full);
        assert!(eff_net_off.filesystem_restricted);
        assert!(eff_net_off.network_restricted);
        let eff_net_on = effective_sandbox_status(true, true, &bwrap_full);
        assert!(eff_net_on.filesystem_restricted);
        assert!(!eff_net_on.network_restricted);

        // 2. Bare metal with bwrap without --unshare-net
        let bwrap_no_net = classify_linux_capabilities(&LinuxProbeInput {
            in_container: false,
            container_marker: None,
            bwrap_path: Some(PathBuf::from("/usr/bin/bwrap")),
            bwrap_fs_works: true,
            bwrap_net_works: false,
            landlock_abi: 0,
        });
        assert_eq!(bwrap_no_net.backend, SandboxBackend::Bwrap);
        assert!(bwrap_no_net.filesystem_isolation);
        assert!(!bwrap_no_net.network_isolation);
        let eff_no_net = effective_sandbox_status(true, false, &bwrap_no_net);
        assert!(eff_no_net.filesystem_restricted);
        assert!(!eff_no_net.network_restricted);

        // 3. Bare metal without bwrap, Landlock ABI v3 (fs only) vs v4 (fs + tcp)
        let ll_v3 = classify_linux_capabilities(&LinuxProbeInput {
            in_container: false,
            container_marker: None,
            bwrap_path: None,
            bwrap_fs_works: false,
            bwrap_net_works: false,
            landlock_abi: 3,
        });
        assert_eq!(ll_v3.backend, SandboxBackend::Landlock);
        assert!(ll_v3.filesystem_isolation);
        assert!(!ll_v3.network_isolation);

        let ll_v4 = classify_linux_capabilities(&LinuxProbeInput {
            in_container: false,
            container_marker: None,
            bwrap_path: None,
            bwrap_fs_works: false,
            bwrap_net_works: false,
            landlock_abi: 4,
        });
        assert_eq!(ll_v4.backend, SandboxBackend::Landlock);
        assert!(ll_v4.filesystem_isolation);
        assert!(ll_v4.network_isolation);

        // 4a. Container environment with Landlock available: prefer Landlock over passthrough
        let container_ll = classify_linux_capabilities(&LinuxProbeInput {
            in_container: true,
            container_marker: Some("/.dockerenv".into()),
            bwrap_path: None,
            bwrap_fs_works: false,
            bwrap_net_works: false,
            landlock_abi: 3,
        });
        assert_eq!(container_ll.backend, SandboxBackend::Landlock);
        assert!(container_ll.in_container);
        assert!(container_ll.filesystem_isolation);
        assert!(!container_ll.network_isolation);

        // 4b. Container environment without bwrap or Landlock: passthrough, NEVER falsely claims outer isolation verified
        let container = classify_linux_capabilities(&LinuxProbeInput {
            in_container: true,
            container_marker: Some("/.dockerenv".into()),
            bwrap_path: None,
            bwrap_fs_works: false,
            bwrap_net_works: false,
            landlock_abi: 0,
        });
        assert_eq!(container.backend, SandboxBackend::ContainerPassthrough);
        assert!(container.in_container);
        assert!(!container.filesystem_isolation);
        assert!(!container.network_isolation);
        let eff_container = effective_sandbox_status(true, false, &container);
        assert!(!eff_container.filesystem_restricted);
        assert!(!eff_container.network_restricted);
        assert!(eff_container.detail.contains("无法核验"));

        // 5. Bare metal with no backend available
        let none = classify_linux_capabilities(&LinuxProbeInput::default());
        assert_eq!(none.backend, SandboxBackend::None);
        assert!(!none.filesystem_isolation);
        assert!(!none.network_isolation);
        assert!(!none.in_container);
        let eff_none = effective_sandbox_status(true, false, &none);
        assert!(!eff_none.filesystem_restricted);
        assert!(!eff_none.network_restricted);
    }

    #[test]
    fn container_signal_detection_covers_docker_podman_k8s_cgroup() {
        assert_eq!(
            detect_container_from_signals(true, false, "", None, None).as_deref(),
            Some("/.dockerenv")
        );
        assert_eq!(
            detect_container_from_signals(false, true, "", None, None).as_deref(),
            Some("/run/.containerenv")
        );
        assert_eq!(
            detect_container_from_signals(false, false, "", Some("10.96.0.1"), None).as_deref(),
            Some("KUBERNETES_SERVICE_HOST")
        );
        assert_eq!(
            detect_container_from_signals(false, false, "0::/kubepods/burstable/pod123", None, None)
                .as_deref(),
            Some("cgroup:kubepods")
        );
        assert!(detect_container_from_signals(false, false, "0::/init.scope", None, None).is_none());
    }

    #[test]
    fn bwrap_args_enforce_mounts_network_and_protected_paths() {
        let mut cfg = SandboxConfig::new(PathBuf::from("/tmp/ws-test"), None);
        cfg.allow_network = false;
        cfg.extra_writable_paths = vec!["/opt/cache".into()];
        cfg.protected_write_paths = vec!["secrets.env".into()];
        let home = home_dir_string();
        let ssh_dir = lexical_normalize(&format!("{home}/.ssh"));
        let netrc = lexical_normalize(&format!("{home}/.netrc"));

        let args = build_bwrap_args_with_exists(&cfg, true, "/bin/sh", "echo hi", |p| {
            p == "/opt/cache"
                || p == "/tmp/ws-test/.git/hooks"
                || p == "/tmp/ws-test/secrets.env"
                || p == ssh_dir
                || p == netrc
        });

        assert!(args.contains(&"--die-with-parent".to_string()));
        assert!(args.contains(&"--unshare-net".to_string()));
        // Workspace inside /tmp must be bound AFTER --tmpfs /tmp
        let tmpfs_idx = args.iter().position(|a| a == "--tmpfs").unwrap();
        let ws_bind_idx = args
            .windows(3)
            .position(|w| w == ["--bind", "/tmp/ws-test", "/tmp/ws-test"])
            .unwrap();
        assert!(ws_bind_idx > tmpfs_idx);
        assert!(args
            .windows(3)
            .any(|w| w == ["--bind", "/opt/cache", "/opt/cache"]));
        assert!(args.windows(2).any(|w| w == ["--tmpfs", ssh_dir.as_str()]));
        assert!(args
            .windows(3)
            .any(|w| w == ["--ro-bind", "/dev/null", netrc.as_str()]));
        // Protected paths must be ro-bound AFTER workspace bind
        let hook_ro_idx = args
            .windows(3)
            .position(|w| w == ["--ro-bind", "/tmp/ws-test/.git/hooks", "/tmp/ws-test/.git/hooks"])
            .unwrap();
        assert!(hook_ro_idx > ws_bind_idx);
        let secret_ro_idx = args
            .windows(3)
            .position(|w| w == ["--ro-bind", "/tmp/ws-test/secrets.env", "/tmp/ws-test/secrets.env"])
            .unwrap();
        assert!(secret_ro_idx > ws_bind_idx);

        // When unshare-net is unavailable, --unshare-net is omitted
        let args_no_net = build_bwrap_args_with_exists(&cfg, false, "/bin/sh", "echo hi", |_| false);
        assert!(!args_no_net.contains(&"--unshare-net".to_string()));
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

    #[tokio::test]
    async fn cancelled_command_reaps_entire_process_group() {
        let dir = std::env::temp_dir().join(format!("harness-sb-cancel-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let pid_file = dir.join("child.pid");
        let _ = std::fs::remove_file(&pid_file);

        let mut cfg = SandboxConfig::new(dir.clone(), None);
        cfg.enabled = false; // test process group cleanup directly
        let reg = ProcessRegistry::new();
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        let pid_file_poll = pid_file.clone();

        let killer = tokio::spawn(async move {
            for _ in 0..50 {
                if pid_file_poll.exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            cancel_trigger.cancel();
        });

        let cmd = format!("sleep 30 & echo $! > '{}' ; wait", pid_file.display());
        let outcome = run_shell_command(&cmd, &cfg, Duration::from_secs(10), &reg, &cancel).await;
        let _ = killer.await;
        assert!(matches!(outcome, Err(SandboxError::Cancelled)));

        if let Ok(raw) = std::fs::read_to_string(&pid_file) {
            if let Ok(child_pid) = raw.trim().parse::<libc::pid_t>() {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let alive = unsafe { libc::kill(child_pid, 0) == 0 };
                assert!(!alive, "grandchild process {child_pid} should be reaped after cancel");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
