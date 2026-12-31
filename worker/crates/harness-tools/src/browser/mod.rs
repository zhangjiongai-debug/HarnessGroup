pub mod cdp;
pub mod snapshot;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use harness_proto::harness::v1::{
    BrowserCapabilities, BrowserCommand, BrowserCommandKind, BrowserController, BrowserInputEvent,
    BrowserInputKind, BrowserPageState, BrowserStreamEvent,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Child;
use tokio::sync::{Mutex, Notify};
use tokio_util::sync::CancellationToken;

use self::cdp::{BrowserLauncher, CdpConnection, CdpError};
pub use self::snapshot::{is_allowed_browser_proxy_ip, validate_browser_proxy_host};
use self::snapshot::{
    focus_script, is_allowed_runtime_navigation_url, key_events, locate_point_script, locate_script,
    named_key, ua_metadata, ua_platform, validate_browser_url, BrowserSafety, BrowserSnapshot,
    ACCEPT_LANGUAGE, SAME_TAB_SCRIPT, SNAPSHOT_SCRIPT, STEALTH_SCRIPT,
};

pub const IMPORT_AUTH_EDIT_COMMAND: &str = "import_auth_state";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCookieParam {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<f64>,
    #[serde(default)]
    pub host_only: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAuthBundle {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captcha_url: Option<String>,
    #[serde(default)]
    pub cookies: Vec<BrowserCookieParam>,
    #[serde(default)]
    pub local_storage: HashMap<String, String>,
    #[serde(default)]
    pub session_storage: HashMap<String, String>,
}

const EXPORT_PAGE_AUTH_SCRIPT: &str = r#"(() => {
  const readStore = (s) => {
    const out = {};
    try {
      if (!s) return out;
      for (let i = 0; i < s.length; i++) {
        const k = s.key(i);
        if (k !== null) out[k] = s.getItem(k) ?? "";
      }
    } catch (e) {}
    return out;
  };
  const isVisible = (el) => {
    if (!el) return false;
    try {
      const st = getComputedStyle(el);
      if (st.display === 'none' || st.visibility === 'hidden' || parseFloat(st.opacity) === 0) return false;
      const r = el.getBoundingClientRect();
      return r.width > 4 && r.height > 4;
    } catch (e) { return false; }
  };
  let captchaUrl = "";
  try {
    const selectors = 'iframe[src*="punish"], iframe[src*="baxia"], iframe[src*="_____tmd_____"], iframe[src*="sec.taobao.com"], iframe[src*="captcha"], iframe[src*="verify"], iframe[src*="geetest"], iframe[src*="slider"]';
    const frames = document.querySelectorAll(selectors);
    for (const f of frames) {
      if (isVisible(f) && f.src && /^https?:\/\//i.test(f.src)) {
        captchaUrl = f.src;
        break;
      }
    }
    if (!captchaUrl) {
      for (const f of frames) {
        if (f.src && /^https?:\/\//i.test(f.src)) {
          captchaUrl = f.src;
          break;
        }
      }
    }
  } catch (e) {}
  return JSON.stringify({
    href: (location && location.href) || "",
    origin: (location && location.origin) || "",
    userAgent: (navigator && navigator.userAgent) || "",
    captchaUrl,
    localStorage: readStore(window.localStorage),
    sessionStorage: readStore(window.sessionStorage)
  });
})()"#;

pub type BrowserStreamSink = Arc<dyn Fn(BrowserStreamEvent) + Send + Sync>;

/// Stream screencast frames at 70% of the 1280x860 CSS desktop viewport (896x602, ~51% fewer pixels)
/// with higher JPEG quality so NAT-punched P2P streaming stays both sharp and fluid without
/// triggering mobile responsive layouts in websites.
pub const SCREENCAST_MAX_WIDTH: u32 = 896;
pub const SCREENCAST_MAX_HEIGHT: u32 = 602;
pub const SCREENCAST_JPEG_QUALITY: u8 = 76;

#[derive(Debug, Clone)]
pub struct BrowserPointerEvent {
    pub session_id: String,
    pub x: f64,
    pub y: f64,
    pub kind: String,
    pub actor: String,
    pub seq: u64,
    pub timestamp_unix_ms: i64,
}

const BROWSER_CDP_ACTION_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct BrowserPage {
    pub session_id: String,
    pub target_id: String,
    pub cdp_session_id: String,
    pub url: String,
    pub title: String,
    pub controller: BrowserController,
    pub handoff_reason: Option<String>,
    pub user_acted: bool,
    pub last_snapshot: Option<BrowserSnapshot>,
    pub frame_width: f64,
    pub frame_height: f64,
    pub screencasting: bool,
    pub dialog_note: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub payment_prompt_pending: bool,
    pub dom_login_wall: bool,
    pub last_mouse_pos: Option<(f64, f64)>,
    pub last_pointer: Option<BrowserPointerEvent>,
    pub mouse_buttons_down: u8,
    /// Client drag samples received since the last press, excluding interpolated moves.
    pub drag_samples: u32,
    pub last_frame_seq: u64,
    pub last_screencast_frame_ms: i64,
}

impl BrowserPage {
    fn new(session_id: String, target_id: String, cdp_session_id: String) -> Self {
        Self {
            session_id,
            target_id,
            cdp_session_id,
            url: "about:blank".to_string(),
            title: String::new(),
            controller: BrowserController::Ai,
            handoff_reason: None,
            user_acted: false,
            last_snapshot: None,
            frame_width: 1280.0,
            frame_height: 860.0,
            screencasting: false,
            dialog_note: None,
            can_go_back: false,
            can_go_forward: false,
            payment_prompt_pending: false,
            dom_login_wall: false,
            last_mouse_pos: None,
            last_pointer: None,
            mouse_buttons_down: 0,
            drag_samples: 0,
            last_frame_seq: 0,
            last_screencast_frame_ms: 0,
        }
    }

    pub fn is_login_page(&self) -> bool {
        self.dom_login_wall || BrowserSafety::looks_like_login_page(&self.url, &self.title)
    }

    pub fn to_proto(&self, worker_id: &str, active: bool) -> BrowserPageState {
        BrowserPageState {
            session_id: self.session_id.clone(),
            worker_id: worker_id.to_string(),
            active,
            url: self.url.clone(),
            title: self.title.clone(),
            controller: self.controller as i32,
            handoff_reason: self.handoff_reason.clone().unwrap_or_default(),
            login_page: self.is_login_page(),
            payment_prompt_pending: self.payment_prompt_pending,
            can_go_back: self.can_go_back,
            can_go_forward: self.can_go_forward,
            viewport_width: self.frame_width,
            viewport_height: self.frame_height,
            updated_at_unix_ms: now_ms(),
            error_message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlWaitOutcome {
    ReturnedToAi,
    PageClosedByUser,
    PageClosedUnexpectedly,
}

struct BrowserInner {
    connection: Option<Arc<CdpConnection>>,
    process: Option<Child>,
    user_agent: Option<String>,
    ua_metadata: Option<Value>,
    pages: HashMap<String, BrowserPage>,
    streaming_sessions: HashSet<String>,
    stream_sink: Option<BrowserStreamSink>,
    /// Tracks how a session's page was last removed: `true` = explicit user close, `false` = unexpected.
    last_page_close: HashMap<String, bool>,
    /// Hidden about:blank tab kept open so headless Chromium never hits 0 tabs and auto-exits.
    keepalive_target_id: Option<String>,
}

/// Sanitizes a `project_id` into a safe, collision-resistant directory segment
/// for per-project Chromium `--user-data-dir` isolation.
fn sanitize_project_profile_key(project_id: &str) -> String {
    let trimmed = project_id.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let clean: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    // FNV-1a 64-bit suffix prevents collisions when punctuation is sanitized or IDs are long.
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in trimmed.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{clean}-{hash:016x}")
}

/// Manages isolated headless Chromium instance(s) on a Worker node,
/// with per-project `--user-data-dir` isolation and per-session tab isolation (`pages[session_id]`).
pub struct BrowserManager {
    worker_id: String,
    profile_dir: PathBuf,
    headless: bool,
    explicit_cdp_url: Option<String>,
    is_project_child: bool,
    inner: Arc<Mutex<BrowserInner>>,
    launch_lock: Mutex<()>,
    control_notify: Arc<Notify>,
    frame_seq: Arc<AtomicU64>,
    pointer_seq: Arc<AtomicU64>,
    pointer_tx: tokio::sync::broadcast::Sender<BrowserPointerEvent>,
    session_projects: Mutex<HashMap<String, String>>,
    project_instances: Mutex<HashMap<String, Arc<BrowserManager>>>,
}

impl BrowserManager {
    pub fn new(worker_id: String) -> Arc<Self> {
        let explicit_cdp_url = std::env::var("HARNESS_BROWSER_CDP_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self::with_options(
            worker_id,
            BrowserLauncher::default_profile_dir(),
            true,
            explicit_cdp_url,
        )
    }

    pub fn with_options(
        worker_id: String,
        profile_dir: PathBuf,
        headless: bool,
        explicit_cdp_url: Option<String>,
    ) -> Arc<Self> {
        let (pointer_tx, _) = tokio::sync::broadcast::channel(128);
        let pointer_seq = Arc::new(AtomicU64::new(0));
        Self::new_inner(
            worker_id,
            profile_dir,
            headless,
            explicit_cdp_url,
            false,
            pointer_seq,
            pointer_tx,
        )
    }

    fn new_inner(
        worker_id: String,
        profile_dir: PathBuf,
        headless: bool,
        explicit_cdp_url: Option<String>,
        is_project_child: bool,
        pointer_seq: Arc<AtomicU64>,
        pointer_tx: tokio::sync::broadcast::Sender<BrowserPointerEvent>,
    ) -> Arc<Self> {
        Arc::new(Self {
            worker_id,
            profile_dir,
            headless,
            explicit_cdp_url,
            is_project_child,
            inner: Arc::new(Mutex::new(BrowserInner {
                connection: None,
                process: None,
                user_agent: None,
                ua_metadata: None,
                pages: HashMap::new(),
                streaming_sessions: HashSet::new(),
                stream_sink: None,
                last_page_close: HashMap::new(),
                keepalive_target_id: None,
            })),
            launch_lock: Mutex::new(()),
            control_notify: Arc::new(Notify::new()),
            frame_seq: Arc::new(AtomicU64::new(0)),
            pointer_seq,
            pointer_tx,
            session_projects: Mutex::new(HashMap::new()),
            project_instances: Mutex::new(HashMap::new()),
        })
    }

    pub fn subscribe_pointer(&self) -> tokio::sync::broadcast::Receiver<BrowserPointerEvent> {
        self.pointer_tx.subscribe()
    }

    pub async fn latest_pointer(&self, session_id: &str) -> Option<BrowserPointerEvent> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.latest_pointer(session_id)).await;
        }
        self.inner
            .lock()
            .await
            .pages
            .get(session_id)
            .and_then(|p| p.last_pointer.clone())
    }

    async fn emit_pointer(&self, session_id: &str, x: f64, y: f64, kind: &str, actor: &str) {
        let ev = BrowserPointerEvent {
            session_id: session_id.to_string(),
            x,
            y,
            kind: kind.to_string(),
            actor: actor.to_string(),
            seq: self.pointer_seq.fetch_add(1, Ordering::SeqCst) + 1,
            timestamp_unix_ms: now_ms(),
        };
        {
            let mut guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get_mut(session_id) {
                page.last_mouse_pos = Some((x, y));
                page.last_pointer = Some(ev.clone());
            }
        }
        let _ = self.pointer_tx.send(ev);
    }

    /// Returns the isolated Chromium `--user-data-dir` path for a given `project_id`.
    pub fn project_profile_dir(&self, project_id: &str) -> PathBuf {
        let key = sanitize_project_profile_key(project_id);
        if key.is_empty() {
            self.profile_dir.clone()
        } else {
            self.profile_dir.join("projects").join(key)
        }
    }

    /// Binds a session to its project so its Chromium profile (`--user-data-dir`) is isolated per project.
    pub async fn bind_session_project(&self, session_id: &str, project_id: &str) {
        if self.is_project_child || self.explicit_cdp_url.is_some() {
            return;
        }
        let sid = session_id.trim();
        let key = sanitize_project_profile_key(project_id);
        if sid.is_empty() || key.is_empty() {
            return;
        }
        self.session_projects
            .lock()
            .await
            .insert(sid.to_string(), key);
    }

    async fn instance_for_session(&self, session_id: &str) -> Option<Arc<BrowserManager>> {
        if self.is_project_child || self.explicit_cdp_url.is_some() {
            return None;
        }
        let key = self.session_projects.lock().await.get(session_id).cloned()?;
        if key.is_empty() {
            return None;
        }
        let mut instances = self.project_instances.lock().await;
        if let Some(existing) = instances.get(&key) {
            return Some(Arc::clone(existing));
        }
        let sink = self.inner.lock().await.stream_sink.clone();
        let child = Self::new_inner(
            self.worker_id.clone(),
            self.profile_dir.join("projects").join(&key),
            self.headless,
            None,
            true,
            Arc::clone(&self.pointer_seq),
            self.pointer_tx.clone(),
        );
        child.inner.lock().await.stream_sink = sink;
        instances.insert(key, Arc::clone(&child));
        Some(child)
    }

    pub fn probe_capabilities() -> BrowserCapabilities {
        BrowserLauncher::probe_capabilities()
    }

    pub async fn set_stream_sink(&self, sink: Option<BrowserStreamSink>) {
        self.inner.lock().await.stream_sink = sink.clone();
        let children: Vec<Arc<BrowserManager>> = self
            .project_instances
            .lock()
            .await
            .values()
            .cloned()
            .collect();
        for child in children {
            child.inner.lock().await.stream_sink = sink.clone();
        }
    }

    pub async fn page_state(&self, session_id: &str) -> BrowserPageState {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.page_state(session_id)).await;
        }
        let guard = self.inner.lock().await;
        if let Some(page) = guard.pages.get(session_id) {
            page.to_proto(&self.worker_id, true)
        } else {
            BrowserPageState {
                session_id: session_id.to_string(),
                worker_id: self.worker_id.clone(),
                active: false,
                controller: BrowserController::Ai as i32,
                viewport_width: 1280.0,
                viewport_height: 860.0,
                updated_at_unix_ms: now_ms(),
                ..Default::default()
            }
        }
    }

    async fn emit_state(&self, state: BrowserPageState) {
        let sink = self.inner.lock().await.stream_sink.clone();
        if let Some(f) = sink {
            f(BrowserStreamEvent {
                session_id: state.session_id.clone(),
                state: Some(state),
                jpeg_frame: Vec::new(),
                frame_width: 0.0,
                frame_height: 0.0,
                frame_seq: 0,
                timestamp_unix_ms: now_ms(),
            });
        }
    }

    async fn emit_page_state(&self, session_id: &str) -> BrowserPageState {
        let st = self.page_state(session_id).await;
        self.emit_state(st.clone()).await;
        st
    }

    // MARK: - Lifecycle

    async fn ensure_connection(self: &Arc<Self>) -> Result<Arc<CdpConnection>, CdpError> {
        {
            let guard = self.inner.lock().await;
            if let Some(ref conn) = guard.connection {
                if !conn.is_closed() {
                    return Ok(Arc::clone(conn));
                }
            }
        }

        let _launch_guard = self.launch_lock.lock().await;
        {
            let guard = self.inner.lock().await;
            if let Some(ref conn) = guard.connection {
                if !conn.is_closed() {
                    return Ok(Arc::clone(conn));
                }
            }
        }

        let (child, endpoint) = if let Some(ref url) = self.explicit_cdp_url {
            (None, url.clone())
        } else {
            let exe = BrowserLauncher::find_executable().ok_or_else(|| {
                CdpError(
                    "工作节点未找到 Chrome / Chromium / Edge。请在工作节点安装 Chromium 或设置 HARNESS_BROWSER_EXECUTABLE 后重试。"
                        .to_string(),
                )
            })?;
            BrowserLauncher::launch(&exe, &self.profile_dir, self.headless).await?
        };

        let weak_self = Arc::downgrade(self);
        let weak_close = Arc::downgrade(self);
        let conn = CdpConnection::connect(
            &endpoint,
            move |method, params, cdp_sid| {
                if let Some(mgr) = weak_self.upgrade() {
                    tokio::spawn(async move {
                        mgr.handle_cdp_event(method, params, cdp_sid).await;
                    });
                }
            },
            move || {
                if let Some(mgr) = weak_close.upgrade() {
                    tokio::spawn(async move {
                        mgr.handle_connection_closed().await;
                    });
                }
            },
        )
        .await?;

        let version = conn
            .send("Browser.getVersion", json!({}), None, Duration::from_secs(10))
            .await
            .unwrap_or_else(|_| json!({}));
        let user_agent = version
            .get("userAgent")
            .and_then(Value::as_str)
            .map(|ua| ua.replace("HeadlessChrome", "Chrome"));
        let meta = version
            .get("product")
            .and_then(Value::as_str)
            .and_then(ua_metadata);

        let _ = conn
            .send(
                "Target.setDiscoverTargets",
                json!({ "discover": true }),
                None,
                Duration::from_secs(10),
            )
            .await;

        // --restore-last-session preserves session cookies, but also reopens leftover tabs.
        // Keep one about:blank tab alive BEFORE closing leftovers so Chrome never drops to 0 tabs
        // (which triggers Chrome's clean shutdown / 30s KeepAlive exit in --headless=new).
        let mut keepalive_tid: Option<String> = None;
        if child.is_some() {
            if let Ok(targets_val) = conn
                .send("Target.getTargets", json!({}), None, Duration::from_secs(10))
                .await
            {
                if let Some(infos) = targets_val.get("targetInfos").and_then(Value::as_array) {
                    let page_targets: Vec<(String, String)> = infos
                        .iter()
                        .filter(|i| i.get("type").and_then(Value::as_str) == Some("page"))
                        .filter_map(|i| {
                            let tid = i.get("targetId").and_then(Value::as_str)?.to_string();
                            let url = i.get("url").and_then(Value::as_str).unwrap_or("").to_string();
                            Some((tid, url))
                        })
                        .collect();
                    keepalive_tid = page_targets
                        .iter()
                        .find(|(_, u)| u == "about:blank")
                        .map(|(tid, _)| tid.clone());
                    if keepalive_tid.is_none() {
                        if let Ok(created) = conn
                            .send("Target.createTarget", json!({ "url": "about:blank" }), None, Duration::from_secs(10))
                            .await
                        {
                            keepalive_tid = created.get("targetId").and_then(Value::as_str).map(String::from);
                        }
                    }
                    tracing::debug!(
                        keepalive = ?keepalive_tid,
                        total_pages = page_targets.len(),
                        "Startup target cleanup"
                    );
                    for (tid, _url) in page_targets {
                        if keepalive_tid.as_deref() == Some(tid.as_str()) {
                            continue;
                        }
                        tracing::debug!(tid = %tid, "Closing leftover startup tab");
                        let _ = conn
                            .send(
                                "Target.closeTarget",
                                json!({ "targetId": tid }),
                                None,
                                Duration::from_secs(5),
                            )
                            .await;
                    }
                }
            }
        }

        {
            let mut guard = self.inner.lock().await;
            guard.connection = Some(Arc::clone(&conn));
            if let Some(c) = child {
                guard.process = Some(c);
            }
            if keepalive_tid.is_some() {
                guard.keepalive_target_id = keepalive_tid;
            }
            guard.user_agent = user_agent;
            guard.ua_metadata = meta;
        }
        Ok(conn)
    }

    async fn handle_connection_closed(&self) {
        let (closed_sessions, mut proc_opt) = {
            let mut guard = self.inner.lock().await;
            guard.connection = None;
            guard.keepalive_target_id = None;
            let sids: Vec<String> = guard.pages.drain().map(|(sid, _)| sid).collect();
            for sid in &sids {
                guard.last_page_close.insert(sid.clone(), false);
            }
            (sids, guard.process.take())
        };
        let child_pid = proc_opt.as_ref().and_then(|p| p.id());
        let mut exit_status = proc_opt.as_mut().and_then(|p| p.try_wait().ok().flatten());
        if exit_status.is_none() && proc_opt.is_some() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            exit_status = proc_opt.as_mut().and_then(|p| p.try_wait().ok().flatten());
        }
        tracing::warn!(
            sessions = ?closed_sessions,
            pid = ?child_pid,
            exit_status = ?exit_status,
            "Browser CDP connection closed"
        );
        if exit_status.is_none() {
            if let Some(p) = proc_opt {
                let mut guard = self.inner.lock().await;
                if guard.process.is_none() {
                    guard.process = Some(p);
                }
            }
        }
        // Never leave waiters hanging if Chromium crashes, and never auto-approve anything.
        self.control_notify.notify_waiters();
        for sid in closed_sessions {
            self.emit_state(BrowserPageState {
                session_id: sid,
                worker_id: self.worker_id.clone(),
                active: false,
                controller: BrowserController::Ai as i32,
                updated_at_unix_ms: now_ms(),
                error_message: "浏览器进程连接已断开".to_string(),
                ..Default::default()
            })
            .await;
        }
    }

    /// Cleanly closes Chromium via `Browser.close` so cookies and storage flush to profile_dir.
    pub async fn shutdown(&self) {
        let children: Vec<Arc<BrowserManager>> = {
            let mut map = self.project_instances.lock().await;
            map.drain().map(|(_, v)| v).collect()
        };
        for child in children {
            Box::pin(child.shutdown()).await;
        }
        let (conn, proc_opt) = {
            let mut guard = self.inner.lock().await;
            guard.pages.clear();
            (guard.connection.take(), guard.process.take())
        };
        self.control_notify.notify_waiters();
        if let Some(conn) = conn {
            if !conn.is_closed() {
                let _ = conn
                    .send("Browser.close", json!({}), None, Duration::from_secs(3))
                    .await;
            }
            if let Some(mut proc) = proc_opt {
                let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
                while tokio::time::Instant::now() < deadline {
                    if let Ok(Some(_)) = proc.try_wait() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                conn.close().await;
                let _ = proc.kill().await;
            } else {
                conn.close().await;
            }
        } else if let Some(mut proc) = proc_opt {
            let _ = proc.kill().await;
        }
    }

    pub async fn ensure_page(self: &Arc<Self>, session_id: &str) -> Result<BrowserPage, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.ensure_page(session_id)).await;
        }
        let conn = self.ensure_connection().await?;
        {
            let guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get(session_id) {
                return Ok(page.clone());
            }
        }

        let created = conn
            .send(
                "Target.createTarget",
                json!({ "url": "about:blank" }),
                None,
                BROWSER_CDP_ACTION_TIMEOUT,
            )
            .await?;
        let target_id = created
            .get("targetId")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError("无法创建浏览器标签页".to_string()))?
            .to_string();

        let attached = conn
            .send(
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
                None,
                BROWSER_CDP_ACTION_TIMEOUT,
            )
            .await?;
        let cdp_session_id = attached
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError("无法连接浏览器标签页".to_string()))?
            .to_string();

        let (user_agent, ua_meta, should_stream) = {
            let mut guard = self.inner.lock().await;
            // Re-check for race creating two tabs for the same session.
            if let Some(existing) = guard.pages.get(session_id).cloned() {
                drop(guard);
                let _ = conn
                    .send(
                        "Target.closeTarget",
                        json!({ "targetId": target_id }),
                        None,
                        Duration::from_secs(5),
                    )
                    .await;
                return Ok(existing);
            }
            let page = BrowserPage::new(
                session_id.to_string(),
                target_id.clone(),
                cdp_session_id.clone(),
            );
            guard.last_page_close.remove(session_id);
            guard.pages.insert(session_id.to_string(), page);
            (
                guard.user_agent.clone(),
                guard.ua_metadata.clone(),
                guard.streaming_sessions.contains(session_id),
            )
        };

        Self::setup_page_session(&conn, &cdp_session_id, user_agent, ua_meta).await;

        if should_stream {
            self.start_screencast_for(&conn, session_id, &cdp_session_id)
                .await;
        }

        let page = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .cloned()
                .ok_or_else(|| CdpError("页面创建后已关闭".to_string()))?
        };
        self.emit_page_state(session_id).await;
        Ok(page)
    }

    async fn setup_page_session(
        conn: &CdpConnection,
        cdp_session_id: &str,
        user_agent: Option<String>,
        ua_meta: Option<Value>,
    ) {
        let _ = conn
            .send("Page.enable", json!({}), Some(cdp_session_id), Duration::from_secs(10))
            .await;
        let _ = conn
            .send(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": SAME_TAB_SCRIPT }),
                Some(cdp_session_id),
                Duration::from_secs(10),
            )
            .await;
        if let Some(ua) = user_agent {
            let mut ov = json!({
                "userAgent": ua,
                "acceptLanguage": ACCEPT_LANGUAGE,
                "platform": ua_platform(),
            });
            if let (Some(meta), Some(obj)) = (ua_meta, ov.as_object_mut()) {
                obj.insert("userAgentMetadata".to_string(), meta);
            }
            let _ = conn
                .send(
                    "Emulation.setUserAgentOverride",
                    ov,
                    Some(cdp_session_id),
                    Duration::from_secs(10),
                )
                .await;
        }
        let _ = conn
            .send(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": STEALTH_SCRIPT }),
                Some(cdp_session_id),
                Duration::from_secs(10),
            )
            .await;
    }

    pub async fn close_page(&self, session_id: &str) {
        if let Some(inst) = self.instance_for_session(session_id).await {
            Box::pin(inst.close_page(session_id)).await;
            return;
        }
        let (removed, conn) = {
            let mut guard = self.inner.lock().await;
            guard.last_page_close.insert(session_id.to_string(), true);
            (guard.pages.remove(session_id), guard.connection.clone())
        };
        if let Some(page) = removed {
            tracing::info!(
                session_id = %session_id,
                target_id = %page.target_id,
                "Explicitly closing browser page via close_page"
            );
            self.control_notify.notify_waiters();
            if let Some(conn) = conn {
                let _ = conn
                    .send(
                        "Target.closeTarget",
                        json!({ "targetId": page.target_id }),
                        None,
                        Duration::from_secs(5),
                    )
                    .await;
            }
            self.emit_page_state(session_id).await;
        }
    }

    // MARK: - CDP Events

    async fn handle_cdp_event(&self, method: String, params: Value, cdp_sid: Option<String>) {
        match method.as_str() {
            "Page.screencastFrame" => {
                let Some(cdp_sid) = cdp_sid else { return };
                let now = now_ms();
                let (conn, sink, session_id, state_proto, frame_w, frame_h, ack_delay_ms, seq) = {
                    let mut guard = self.inner.lock().await;
                    let conn = guard.connection.clone();
                    let sink = guard.stream_sink.clone();
                    let Some(page) = guard
                        .pages
                        .values_mut()
                        .find(|p| p.cdp_session_id == cdp_sid)
                    else {
                        return;
                    };
                    let mut dims_changed = false;
                    if let Some(meta) = params.get("metadata").and_then(Value::as_object) {
                        if let Some(w) = meta.get("deviceWidth").and_then(Value::as_f64) {
                            if w > 0.0 && (page.frame_width - w).abs() > 0.5 {
                                page.frame_width = w;
                                dims_changed = true;
                            }
                        }
                        if let Some(h) = meta.get("deviceHeight").and_then(Value::as_f64) {
                            if h > 0.0 && (page.frame_height - h).abs() > 0.5 {
                                page.frame_height = h;
                                dims_changed = true;
                            }
                        }
                    }
                    // Pace screencast ACKs to ~30 FPS (33 ms floor) so headless software
                    // rendering on small cloud VMs never saturates CPU or builds multi-MB
                    // stream bufferbloat while the user is dragging interactive controls.
                    let elapsed = (now - page.last_screencast_frame_ms).max(0);
                    let delay = if page.last_screencast_frame_ms > 0 && elapsed < 33 {
                        (33 - elapsed) as u64
                    } else {
                        0
                    };
                    page.last_screencast_frame_ms = now + (delay as i64);
                    let sid = page.session_id.clone();
                    let st = if dims_changed {
                        Some(page.to_proto(&self.worker_id, true))
                    } else {
                        None
                    };
                    let w = page.frame_width;
                    let h = page.frame_height;
                    if sink.is_some() {
                        page.last_frame_seq = self.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
                    }
                    (conn, sink, sid, st, w, h, delay, page.last_frame_seq)
                };
                if let (Some(sink), Some(b64)) = (sink, params.get("data").and_then(Value::as_str)) {
                    if let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(b64) {
                        sink(BrowserStreamEvent {
                            session_id,
                            state: state_proto,
                            jpeg_frame: jpeg,
                            frame_width: frame_w,
                            frame_height: frame_h,
                            frame_seq: seq,
                            timestamp_unix_ms: now,
                        });
                    }
                }
                if let (Some(conn), Some(ack_id)) = (conn, params.get("sessionId").and_then(Value::as_i64)) {
                    if ack_delay_ms > 0 {
                        let cdp_sid_owned = cdp_sid.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(ack_delay_ms)).await;
                            let _ = conn
                                .send_nowait(
                                    "Page.screencastFrameAck",
                                    json!({ "sessionId": ack_id }),
                                    Some(&cdp_sid_owned),
                                )
                                .await;
                        });
                    } else {
                        let _ = conn
                            .send_nowait(
                                "Page.screencastFrameAck",
                                json!({ "sessionId": ack_id }),
                                Some(&cdp_sid),
                            )
                            .await;
                    }
                }
            }
            "Page.frameNavigated" => {
                let Some(cdp_sid) = cdp_sid else { return };
                let Some(frame) = params.get("frame").and_then(Value::as_object) else {
                    return;
                };
                if frame.get("parentId").is_some() {
                    return;
                }
                let Some(url) = frame.get("url").and_then(Value::as_str) else {
                    return;
                };
                if !is_allowed_runtime_navigation_url(url) {
                    tracing::warn!(url = %url, "Blocked unsafe browser redirect/navigation");
                    let blocked = {
                        let mut guard = self.inner.lock().await;
                        let conn = guard.connection.clone();
                        if let Some(page) = guard
                            .pages
                            .values_mut()
                            .find(|p| p.cdp_session_id == cdp_sid)
                        {
                            page.url = "about:blank".to_string();
                            page.dialog_note = Some(format!("已拦截不安全的页面跳转目标：{url}"));
                            let mut st = page.to_proto(&self.worker_id, true);
                            st.error_message = format!("已拦截不安全的页面跳转目标：{url}");
                            Some((cdp_sid.clone(), st, conn))
                        } else {
                            None
                        }
                    };
                    if let Some((cdp_s, st, conn)) = blocked {
                        if let Some(conn) = conn {
                            let _ = conn
                                .send(
                                    "Page.navigate",
                                    json!({ "url": "about:blank" }),
                                    Some(&cdp_s),
                                    Duration::from_secs(5),
                                )
                                .await;
                        }
                        self.emit_state(st).await;
                    }
                    return;
                }
                let updated = {
                    let mut guard = self.inner.lock().await;
                    let conn = guard.connection.clone();
                    if let Some(page) = guard
                        .pages
                        .values_mut()
                        .find(|p| p.cdp_session_id == cdp_sid)
                    {
                        page.url = url.to_string();
                        page.dom_login_wall = false;
                        let sid = page.session_id.clone();
                        let st = page.to_proto(&self.worker_id, true);
                        Some((sid, cdp_sid.clone(), st, conn))
                    } else {
                        None
                    }
                };
                if let Some((sid, cdp_s, st, conn)) = updated {
                    self.emit_state(st).await;
                    if let Some(conn) = conn {
                        self.refresh_history(&conn, &sid, &cdp_s).await;
                    }
                }
            }
            "Page.javascriptDialogOpening" => {
                let Some(cdp_sid) = cdp_sid else { return };
                let dtype = params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("alert");
                let message = params
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let accept = matches!(dtype, "alert" | "beforeunload");
                let snippet: String = message.chars().take(120).collect();
                let note = if accept {
                    format!("页面弹窗「{snippet}」已自动关闭。")
                } else {
                    format!("页面弹出确认框「{snippet}」，已自动取消；如需确认请让用户接管。")
                };
                let conn = {
                    let mut guard = self.inner.lock().await;
                    if let Some(page) = guard
                        .pages
                        .values_mut()
                        .find(|p| p.cdp_session_id == cdp_sid)
                    {
                        page.dialog_note = Some(note);
                    }
                    guard.connection.clone()
                };
                if let Some(conn) = conn {
                    let _ = conn
                        .send(
                            "Page.handleJavaScriptDialog",
                            json!({ "accept": accept }),
                            Some(&cdp_sid),
                            Duration::from_secs(5),
                        )
                        .await;
                }
            }
            "Target.targetInfoChanged" | "Target.targetCreated" => {
                let Some(info) = params.get("targetInfo").and_then(Value::as_object) else {
                    return;
                };
                let Some(target_id) = info.get("targetId").and_then(Value::as_str) else {
                    return;
                };
                if method == "Target.targetCreated" && info.get("type").and_then(Value::as_str) == Some("page") {
                    let opener_id = info.get("openerId").and_then(Value::as_str);
                    let target_url = info.get("url").and_then(Value::as_str);
                    tracing::info!(
                        target_id = %target_id,
                        opener_id = ?opener_id,
                        url = ?target_url,
                        "CDP Target.targetCreated (page)"
                    );
                }
                let mut popup_redirect: Option<(Arc<CdpConnection>, String, String, String)> = None;
                let mut changed_state: Option<BrowserPageState> = None;
                {
                    let mut guard = self.inner.lock().await;
                    if let Some(page) = guard.pages.values_mut().find(|p| p.target_id == target_id)
                    {
                        if let Some(title) = info.get("title").and_then(Value::as_str) {
                            page.title = title.to_string();
                        }
                        if let Some(url) = info.get("url").and_then(Value::as_str) {
                            if !url.is_empty() {
                                page.url = url.to_string();
                            }
                        }
                        changed_state = Some(page.to_proto(&self.worker_id, true));
                    } else if info.get("type").and_then(Value::as_str) == Some("page") {
                        if let (Some(opener), Some(url)) = (
                            info.get("openerId").and_then(Value::as_str),
                            info.get("url").and_then(Value::as_str),
                        ) {
                            if !url.is_empty() && url != "about:blank" {
                                if let Some(owner_cdp) = guard
                                    .pages
                                    .values()
                                    .find(|p| p.target_id == opener)
                                    .map(|p| p.cdp_session_id.clone())
                                {
                                    if let Some(conn) = guard.connection.clone() {
                                        popup_redirect = Some((
                                            conn,
                                            target_id.to_string(),
                                            owner_cdp,
                                            url.to_string(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(st) = changed_state {
                    self.emit_state(st).await;
                }
                if let Some((conn, popup_tid, owner_cdp, url)) = popup_redirect {
                    let _ = conn
                        .send(
                            "Target.closeTarget",
                            json!({ "targetId": popup_tid }),
                            None,
                            Duration::from_secs(5),
                        )
                        .await;
                    if !is_allowed_runtime_navigation_url(&url) {
                        tracing::warn!(
                            popup_target_id = %popup_tid,
                            url = %url,
                            "Blocked unsafe popup target URL"
                        );
                        let mut guard = self.inner.lock().await;
                        if let Some(page) = guard
                            .pages
                            .values_mut()
                            .find(|p| p.cdp_session_id == owner_cdp)
                        {
                            page.dialog_note = Some(format!("已拦截不安全的弹窗跳转目标：{url}"));
                        }
                    } else {
                        tracing::info!(
                            popup_target_id = %popup_tid,
                            owner_cdp = %owner_cdp,
                            url = %url,
                            "Redirecting popup target into owner tab and closing popup"
                        );
                        let _ = conn
                            .send(
                                "Page.navigate",
                                json!({ "url": url }),
                                Some(&owner_cdp),
                                BROWSER_CDP_ACTION_TIMEOUT,
                            )
                            .await;
                    }
                }
            }
            "Target.detachedFromTarget" => {
                let target_id = params.get("targetId").and_then(Value::as_str).map(String::from);
                let detached_sid = params.get("sessionId").and_then(Value::as_str).map(String::from);
                let candidate = {
                    let guard = self.inner.lock().await;
                    guard
                        .pages
                        .iter()
                        .find(|(_, p)| {
                            detached_sid.as_deref().is_some_and(|sid| p.cdp_session_id == sid)
                                || target_id.as_deref().is_some_and(|tid| p.target_id == tid)
                        })
                        .map(|(k, p)| {
                            (
                                k.clone(),
                                p.target_id.clone(),
                                p.cdp_session_id.clone(),
                                guard.connection.clone(),
                                guard.user_agent.clone(),
                                guard.ua_metadata.clone(),
                                guard.streaming_sessions.contains(k),
                            )
                        })
                };
                let Some((sid, old_tid, old_cdp_sid, Some(conn), ua, ua_meta, should_stream)) =
                    candidate
                else {
                    return;
                };
                tracing::warn!(
                    session_id = %sid,
                    target_id = %old_tid,
                    cdp_session_id = %old_cdp_sid,
                    "CDP Target.detachedFromTarget received; attempting re-attach"
                );
                // Brief grace period so COOP cross-site swaps or explicit Target.targetDestroyed settle.
                tokio::time::sleep(Duration::from_millis(150)).await;
                {
                    let guard = self.inner.lock().await;
                    let still_same = guard
                        .pages
                        .get(&sid)
                        .is_some_and(|p| p.cdp_session_id == old_cdp_sid);
                    if !still_same {
                        return;
                    }
                }
                let mut reattached: Option<(String, String)> = None;
                if let Ok(att) = conn
                    .send(
                        "Target.attachToTarget",
                        json!({ "targetId": old_tid, "flatten": true }),
                        None,
                        Duration::from_secs(5),
                    )
                    .await
                {
                    if let Some(new_cdp) = att.get("sessionId").and_then(Value::as_str) {
                        reattached = Some((old_tid.clone(), new_cdp.to_string()));
                    }
                }
                if reattached.is_none() {
                    if let Ok(targets_val) = conn
                        .send("Target.getTargets", json!({}), None, Duration::from_secs(5))
                        .await
                    {
                        let owned_tids: HashSet<String> = {
                            let guard = self.inner.lock().await;
                            let mut set: HashSet<String> = guard
                                .pages
                                .iter()
                                .filter(|(k, _)| k.as_str() != sid.as_str())
                                .map(|(_, p)| p.target_id.clone())
                                .collect();
                            if let Some(ref ka) = guard.keepalive_target_id {
                                set.insert(ka.clone());
                            }
                            set
                        };
                        if let Some(infos) = targets_val.get("targetInfos").and_then(Value::as_array) {
                            for info in infos {
                                if info.get("type").and_then(Value::as_str) != Some("page") {
                                    continue;
                                }
                                let Some(tid) = info.get("targetId").and_then(Value::as_str) else {
                                    continue;
                                };
                                if owned_tids.contains(tid) {
                                    continue;
                                }
                                if let Ok(att) = conn
                                    .send(
                                        "Target.attachToTarget",
                                        json!({ "targetId": tid, "flatten": true }),
                                        None,
                                        Duration::from_secs(5),
                                    )
                                    .await
                                {
                                    if let Some(new_cdp) = att.get("sessionId").and_then(Value::as_str) {
                                        reattached = Some((tid.to_string(), new_cdp.to_string()));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some((new_tid, new_cdp_sid)) = reattached {
                    let updated = {
                        let mut guard = self.inner.lock().await;
                        if let Some(page) = guard.pages.get_mut(&sid) {
                            if page.cdp_session_id == old_cdp_sid {
                                page.target_id = new_tid.clone();
                                page.cdp_session_id = new_cdp_sid.clone();
                                page.screencasting = false;
                                page.last_snapshot = None;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if updated {
                        tracing::info!(
                            session_id = %sid,
                            target_id = %new_tid,
                            cdp_session_id = %new_cdp_sid,
                            "Re-attached browser session after Target.detachedFromTarget"
                        );
                        Self::setup_page_session(&conn, &new_cdp_sid, ua, ua_meta).await;
                        if should_stream {
                            self.start_screencast_for(&conn, &sid, &new_cdp_sid).await;
                        }
                        self.sync_title_and_url(&sid, &new_cdp_sid).await;
                        self.emit_page_state(&sid).await;
                    }
                    return;
                }
                // Re-attach failed: target is genuinely gone.
                let removed = {
                    let mut guard = self.inner.lock().await;
                    let still_same = guard
                        .pages
                        .get(&sid)
                        .is_some_and(|p| p.cdp_session_id == old_cdp_sid);
                    if still_same {
                        let page = guard.pages.remove(&sid);
                        guard.last_page_close.entry(sid.clone()).or_insert(false);
                        page
                    } else {
                        None
                    }
                };
                if let Some(page) = removed {
                    tracing::warn!(
                        session_id = %sid,
                        target_id = %page.target_id,
                        "Browser target could not be re-attached after detach; closing session page"
                    );
                    self.control_notify.notify_waiters();
                    let mut st = self.page_state(&sid).await;
                    if page.controller == BrowserController::User {
                        st.error_message = "浏览器标签页在接管期间意外关闭，请重新打开页面后再操作".to_string();
                    }
                    self.emit_state(st).await;
                }
            }
            "Target.targetDestroyed" => {
                let target_id = params.get("targetId").and_then(Value::as_str);
                let removed = {
                    let mut guard = self.inner.lock().await;
                    let key = guard
                        .pages
                        .iter()
                        .find(|(_, p)| target_id.is_some_and(|tid| p.target_id == tid))
                        .map(|(k, _)| k.clone());
                    if let Some(ref k) = key {
                        let page = guard.pages.remove(k);
                        guard.last_page_close.entry(k.clone()).or_insert(false);
                        page.map(|p| (k.clone(), p))
                    } else {
                        None
                    }
                };
                if let Some((sid, page)) = removed {
                    tracing::warn!(
                        session_id = %sid,
                        target_id = %page.target_id,
                        controller = ?page.controller,
                        "CDP Target.targetDestroyed removed browser page"
                    );
                    self.control_notify.notify_waiters();
                    let mut st = self.page_state(&sid).await;
                    if page.controller == BrowserController::User {
                        st.error_message = "浏览器标签页在接管期间意外关闭，请重新打开页面后再操作".to_string();
                    }
                    self.emit_state(st).await;
                }
            }
            _ => {}
        }
    }

    async fn refresh_history(&self, conn: &CdpConnection, session_id: &str, cdp_sid: &str) {
        let Ok(hist) = conn
            .send(
                "Page.getNavigationHistory",
                json!({}),
                Some(cdp_sid),
                Duration::from_secs(5),
            )
            .await
        else {
            return;
        };
        let Some(index) = hist.get("currentIndex").and_then(Value::as_i64) else {
            return;
        };
        let Some(entries) = hist.get("entries").and_then(Value::as_array) else {
            return;
        };
        let can_back = index > 0;
        let can_fwd = (index as usize) + 1 < entries.len();
        let state = {
            let mut guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get_mut(session_id) {
                page.can_go_back = can_back;
                page.can_go_forward = can_fwd;
                Some(page.to_proto(&self.worker_id, true))
            } else {
                None
            }
        };
        if let Some(st) = state {
            self.emit_state(st).await;
        }
    }

    async fn start_screencast_for(
        &self,
        conn: &CdpConnection,
        session_id: &str,
        cdp_sid: &str,
    ) {
        {
            let mut guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get_mut(session_id) {
                if page.screencasting {
                    return;
                }
                page.screencasting = true;
            } else {
                return;
            }
        }
        let _ = conn
            .send(
                "Page.startScreencast",
                json!({
                    "format": "jpeg",
                    "quality": SCREENCAST_JPEG_QUALITY,
                    "maxWidth": SCREENCAST_MAX_WIDTH,
                    "maxHeight": SCREENCAST_MAX_HEIGHT,
                    "everyNthFrame": 1
                }),
                Some(cdp_sid),
                Duration::from_secs(10),
            )
            .await;
    }

    async fn stop_screencast_for(&self, conn: &CdpConnection, session_id: &str, cdp_sid: &str) {
        {
            let mut guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get_mut(session_id) {
                if !page.screencasting {
                    return;
                }
                page.screencasting = false;
            } else {
                return;
            }
        }
        let _ = conn
            .send(
                "Page.stopScreencast",
                json!({}),
                Some(cdp_sid),
                Duration::from_secs(5),
            )
            .await;
    }

    // MARK: - Remote Commands (from Control Plane tunnel)

    pub async fn apply_command(self: &Arc<Self>, cmd: BrowserCommand) {
        let sid = cmd.session_id.trim();
        if sid.is_empty() {
            return;
        }
        if let Some(inst) = self.instance_for_session(sid).await {
            Box::pin(inst.apply_command(cmd)).await;
            return;
        }
        match BrowserCommandKind::try_from(cmd.kind).unwrap_or(BrowserCommandKind::Unspecified) {
            BrowserCommandKind::SetStreaming => {
                self.set_streaming(sid, cmd.streaming).await;
            }
            BrowserCommandKind::SetController => {
                let controller = BrowserController::try_from(cmd.controller)
                    .unwrap_or(BrowserController::Ai);
                if matches!(controller, BrowserController::Ai | BrowserController::User) {
                    self.set_controller(sid, controller).await;
                }
            }
            BrowserCommandKind::Input => {
                if let Some(input) = cmd.input {
                    let kind = input.kind();
                    if let Err(e) = self.handle_user_input(sid, input).await {
                        if matches!(
                            kind,
                            BrowserInputKind::MousePressed | BrowserInputKind::MouseReleased
                        ) {
                            tracing::warn!(session_id = %sid, ?kind, "browser_input_rejected");
                        }
                        tracing::debug!("browser input ignored for session {sid}: {e}");
                    }
                }
            }
            BrowserCommandKind::ClosePage => {
                self.close_page(sid).await;
            }
            BrowserCommandKind::Unspecified => {}
        }
    }

    pub async fn set_streaming(&self, session_id: &str, enabled: bool) {
        if let Some(inst) = self.instance_for_session(session_id).await {
            Box::pin(inst.set_streaming(session_id, enabled)).await;
            return;
        }
        let action = {
            let mut guard = self.inner.lock().await;
            if enabled {
                guard.streaming_sessions.insert(session_id.to_string());
            } else {
                guard.streaming_sessions.remove(session_id);
            }
            guard
                .pages
                .get(session_id)
                .map(|p| p.cdp_session_id.clone())
                .zip(guard.connection.clone())
        };
        if let Some((cdp_sid, conn)) = action {
            if enabled {
                self.start_screencast_for(&conn, session_id, &cdp_sid).await;
                self.emit_page_state(session_id).await;
            } else {
                self.stop_screencast_for(&conn, session_id, &cdp_sid).await;
            }
        } else if enabled {
            self.emit_page_state(session_id).await;
        }
    }

    pub async fn set_controller(&self, session_id: &str, controller: BrowserController) -> BrowserPageState {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.set_controller(session_id, controller)).await;
        }
        let updated = {
            let mut guard = self.inner.lock().await;
            if let Some(page) = guard.pages.get_mut(session_id) {
                page.controller = controller;
                if controller == BrowserController::User {
                    page.user_acted = true;
                } else {
                    page.handoff_reason = None;
                    page.mouse_buttons_down = 0;
                    page.drag_samples = 0;
                }
                Some(page.to_proto(&self.worker_id, true))
            } else {
                None
            }
        };
        self.control_notify.notify_waiters();
        if let Some(st) = updated {
            self.emit_state(st.clone()).await;
            st
        } else {
            self.page_state(session_id).await
        }
    }

    /// Exports the session's current URL and Chromium cookies so the local authentication
    /// WebView can pre-seed existing CSRF / pre-login flow cookies before loading the page.
    pub async fn export_auth_state(&self, session_id: &str) -> Result<BrowserAuthBundle, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.export_auth_state(session_id)).await;
        }
        let (conn, cdp_sid, current_url) = {
            let guard = self.inner.lock().await;
            let Some(page) = guard.pages.get(session_id) else {
                return Ok(BrowserAuthBundle::default());
            };
            let Some(conn) = guard.connection.clone() else {
                return Ok(BrowserAuthBundle {
                    url: page.url.clone(),
                    ..Default::default()
                });
            };
            (conn, page.cdp_session_id.clone(), page.url.clone())
        };

        let raw = match conn
            .send(
                "Network.getAllCookies",
                json!({}),
                Some(&cdp_sid),
                Duration::from_secs(8),
            )
            .await
        {
            Ok(val) => val,
            Err(_) => conn
                .send(
                    "Storage.getCookies",
                    json!({}),
                    Some(&cdp_sid),
                    Duration::from_secs(8),
                )
                .await
                .unwrap_or_else(|_| json!({})),
        };

        let mut cookies = Vec::new();
        if let Some(arr) = raw.get("cookies").and_then(Value::as_array) {
            for item in arr {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let domain = item
                    .get("domain")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if name.is_empty() || domain.is_empty() {
                    continue;
                }
                let value = item
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let path = item
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                    .unwrap_or("/")
                    .to_string();
                let secure = item.get("secure").and_then(Value::as_bool).unwrap_or(false);
                let http_only = item
                    .get("httpOnly")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let is_session = item
                    .get("session")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let expires = if is_session {
                    None
                } else {
                    item.get("expires")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v > 0.0)
                };
                let same_site = item
                    .get("sameSite")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                cookies.push(BrowserCookieParam {
                    name: name.to_string(),
                    value,
                    host_only: !domain.starts_with('.'),
                    domain: domain.to_string(),
                    path,
                    secure,
                    http_only,
                    same_site,
                    expires,
                });
            }
        }

        let mut resolved_url = current_url;
        let mut local_storage = HashMap::new();
        let mut session_storage = HashMap::new();
        let mut user_agent: Option<String> = None;
        let mut captcha_url: Option<String> = None;

        if let Ok(val) = self
            .evaluate(&cdp_sid, EXPORT_PAGE_AUTH_SCRIPT, Duration::from_secs(2))
            .await
        {
            if let Some(raw_json) = val.as_str() {
                if let Ok(parsed) = serde_json::from_str::<Value>(raw_json) {
                    if let Some(href) = parsed.get("href").and_then(Value::as_str) {
                        let h = href.trim();
                        if !h.is_empty()
                            && !h.eq_ignore_ascii_case("about:blank")
                            && is_allowed_runtime_navigation_url(h)
                        {
                            resolved_url = h.to_string();
                        }
                    }
                    if let Some(ua) = parsed.get("userAgent").and_then(Value::as_str) {
                        let u = ua.trim();
                        if !u.is_empty() {
                            user_agent = Some(u.to_string());
                        }
                    }
                    if let Some(cap) = parsed.get("captchaUrl").and_then(Value::as_str) {
                        let c = cap.trim();
                        if !c.is_empty() && is_allowed_runtime_navigation_url(c) {
                            captcha_url = Some(c.to_string());
                        }
                    }
                    if let Some(ls) = parsed.get("localStorage").and_then(Value::as_object) {
                        for (k, v) in ls {
                            if let Some(s) = v.as_str() {
                                local_storage.insert(k.clone(), s.to_string());
                            }
                        }
                    }
                    if let Some(ss) = parsed.get("sessionStorage").and_then(Value::as_object) {
                        for (k, v) in ss {
                            if let Some(s) = v.as_str() {
                                session_storage.insert(k.clone(), s.to_string());
                            }
                        }
                    }
                }
            }
        }

        let origin = reqwest::Url::parse(&resolved_url)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();

        Ok(BrowserAuthBundle {
            url: resolved_url,
            origin,
            user_agent,
            captcha_url,
            cookies,
            local_storage,
            session_storage,
        })
    }

    /// Imports cookies and Web Storage captured from the user's local authentication WebView,
    /// navigates or reloads to apply the authenticated state, and hands control back to AI.
    pub async fn import_auth_state(
        self: &Arc<Self>,
        session_id: &str,
        bundle: BrowserAuthBundle,
    ) -> Result<BrowserPageState, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.import_auth_state(session_id, bundle)).await;
        }
        let page = self.ensure_page(session_id).await?;
        let conn = self.conn().await?;
        let cdp_sid = page.cdp_session_id.clone();

        // Align the remote tab's User-Agent with the local WebKit window that solved the
        // challenge: WAF clearance tokens such as Taobao Baxia `x5sec` and Cloudflare
        // `cf_clearance` cryptographically bind the issued cookie to `(IP, User-Agent)`.
        // Omitting `userAgentMetadata` for Safari/WebKit UAs suppresses `Sec-CH-UA` headers
        // so subsequent requests match the exact client header profile used during verification.
        if let Some(ua) = bundle
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512)
        {
            let platform = if ua.contains("Macintosh") || ua.contains("Mac OS X") {
                "MacIntel"
            } else if ua.contains("Windows") {
                "Win32"
            } else {
                ua_platform()
            };
            let _ = conn
                .send(
                    "Emulation.setUserAgentOverride",
                    json!({
                        "userAgent": ua,
                        "acceptLanguage": ACCEPT_LANGUAGE,
                        "platform": platform,
                    }),
                    Some(&cdp_sid),
                    Duration::from_secs(5),
                )
                .await;
        }

        let cdp_cookies: Vec<Value> = bundle
            .cookies
            .iter()
            .filter_map(build_cdp_cookie_param)
            .collect();
        let mut applied_cookies = 0usize;
        if !cdp_cookies.is_empty() {
            if conn
                .send(
                    "Storage.setCookies",
                    json!({ "cookies": cdp_cookies }),
                    Some(&cdp_sid),
                    Duration::from_secs(10),
                )
                .await
                .is_ok()
            {
                applied_cookies = cdp_cookies.len();
            } else {
                for ck in &cdp_cookies {
                    if conn
                        .send(
                            "Network.setCookie",
                            ck.clone(),
                            Some(&cdp_sid),
                            Duration::from_secs(5),
                        )
                        .await
                        .is_ok()
                    {
                        applied_cookies += 1;
                    }
                }
            }
        }

        let target_url = {
            let candidate = bundle.url.trim();
            if !candidate.is_empty()
                && !candidate.eq_ignore_ascii_case("about:blank")
                && is_allowed_runtime_navigation_url(candidate)
            {
                Some(candidate.to_string())
            } else if !page.url.is_empty() && !page.url.eq_ignore_ascii_case("about:blank") {
                Some(page.url.clone())
            } else {
                None
            }
        };

        let storage_origin = {
            let explicit = bundle.origin.trim();
            if let Ok(u) = reqwest::Url::parse(explicit) {
                if matches!(u.scheme(), "http" | "https") {
                    Some(u.origin().ascii_serialization())
                } else {
                    None
                }
            } else if let Some(ref u_str) = target_url {
                reqwest::Url::parse(u_str)
                    .ok()
                    .filter(|u| matches!(u.scheme(), "http" | "https"))
                    .map(|u| u.origin().ascii_serialization())
            } else {
                None
            }
        };

        let storage_script = storage_origin.as_deref().and_then(|orig| {
            build_storage_injection_script(orig, &bundle.local_storage, &bundle.session_storage)
        });

        let mut temp_script_id: Option<String> = None;
        if let Some(ref script) = storage_script {
            if let Ok(res) = conn
                .send(
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({ "source": script }),
                    Some(&cdp_sid),
                    Duration::from_secs(5),
                )
                .await
            {
                temp_script_id = res
                    .get("identifier")
                    .and_then(Value::as_str)
                    .map(String::from);
            }
        }

        if let Some(ref nav_url) = target_url {
            if nav_url == &page.url {
                let _ = conn
                    .send(
                        "Page.reload",
                        json!({}),
                        Some(&cdp_sid),
                        BROWSER_CDP_ACTION_TIMEOUT,
                    )
                    .await;
            } else {
                let _ = conn
                    .send(
                        "Page.navigate",
                        json!({ "url": nav_url }),
                        Some(&cdp_sid),
                        BROWSER_CDP_ACTION_TIMEOUT,
                    )
                    .await;
            }
            self.wait_for_load(&cdp_sid, Duration::from_secs(5)).await;
        }

        if let Some(ref script) = storage_script {
            let _ = self.evaluate(&cdp_sid, script, Duration::from_secs(3)).await;
        }
        if let Some(id) = temp_script_id {
            let _ = conn
                .send(
                    "Page.removeScriptToEvaluateOnNewDocument",
                    json!({ "identifier": id }),
                    Some(&cdp_sid),
                    Duration::from_secs(5),
                )
                .await;
        }

        self.sync_title_and_url(session_id, &cdp_sid).await;
        self.refresh_history(&conn, session_id, &cdp_sid).await;

        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                if let Some(ref nav_url) = target_url {
                    if p.url.is_empty() || p.url == "about:blank" {
                        p.url = nav_url.clone();
                    }
                }
                p.user_acted = true;
                p.dom_login_wall = false;
                p.last_snapshot = None;
                p.dialog_note = Some(
                    "（用户已在本地窗口完成验证/登录并同步了会话状态，页面已刷新，请重新 browser_snapshot 继续执行。）"
                        .to_string(),
                );
            }
        }

        // Push an immediate screenshot frame so the client preview updates right away
        // even on static post-login pages before the next screencast paint.
        self.push_preview_frame(&conn, session_id, &cdp_sid).await;

        tracing::info!(
            session_id = %session_id,
            cookie_count = applied_cookies,
            local_storage_keys = bundle.local_storage.len(),
            session_storage_keys = bundle.session_storage.len(),
            "browser_auth_state_imported"
        );

        Ok(self.set_controller(session_id, BrowserController::Ai).await)
    }

    async fn push_preview_frame(&self, conn: &CdpConnection, session_id: &str, cdp_sid: &str) {
        let sink = {
            let guard = self.inner.lock().await;
            guard.stream_sink.clone()
        };
        let Some(sink) = sink else { return };
        let Ok(shot) = conn
            .send(
                "Page.captureScreenshot",
                json!({
                    "format": "jpeg",
                    "quality": SCREENCAST_JPEG_QUALITY,
                }),
                Some(cdp_sid),
                Duration::from_secs(5),
            )
            .await
        else {
            return;
        };
        let Some(b64) = shot.get("data").and_then(Value::as_str) else {
            return;
        };
        let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            return;
        };
        let now = now_ms();
        let (state_proto, w, h, seq) = {
            let mut guard = self.inner.lock().await;
            let Some(p) = guard.pages.get_mut(session_id) else {
                return;
            };
            p.last_frame_seq = self.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
            (
                Some(p.to_proto(&self.worker_id, true)),
                p.frame_width,
                p.frame_height,
                p.last_frame_seq,
            )
        };
        sink(BrowserStreamEvent {
            session_id: session_id.to_string(),
            state: state_proto,
            jpeg_frame: jpeg,
            frame_width: w,
            frame_height: h,
            frame_seq: seq,
            timestamp_unix_ms: now,
        });
    }

    pub async fn handle_user_input(
        self: &Arc<Self>,
        session_id: &str,
        input: BrowserInputEvent,
    ) -> Result<(), CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.handle_user_input(session_id, input)).await;
        }
        let kind =
            BrowserInputKind::try_from(input.kind).unwrap_or(BrowserInputKind::Unspecified);
        if kind == BrowserInputKind::Close {
            self.close_page(session_id).await;
            return Ok(());
        }
        if kind == BrowserInputKind::EditCommand && input.command == IMPORT_AUTH_EDIT_COMMAND {
            let bundle: BrowserAuthBundle = serde_json::from_str(&input.text)
                .map_err(|e| CdpError(format!("解析本地登录会话数据失败: {e}")))?;
            self.import_auth_state(session_id, bundle).await?;
            return Ok(());
        }

        let (conn, cdp_sid, controller, prev_mouse_pos, prev_buttons_down, drag_samples, seq) = {
            let mut guard = self.inner.lock().await;
            let Some(conn) = guard.connection.clone() else {
                return Err(CdpError("浏览器未运行".to_string()));
            };
            let Some(page) = guard.pages.get_mut(session_id) else {
                return Err(CdpError("当前会话没有打开的浏览器页面".to_string()));
            };
            let ctrl = page.controller;
            let prev_pos = page.last_mouse_pos;
            let prev_btns = page.mouse_buttons_down;
            if ctrl == BrowserController::User {
                page.user_acted = true;
                page.last_snapshot = None;
                match kind {
                    BrowserInputKind::MousePressed => {
                        page.last_mouse_pos = Some((input.x, input.y));
                        let btn = if input.button.is_empty() {
                            "left"
                        } else {
                            input.button.as_str()
                        };
                        page.mouse_buttons_down = mouse_button_bitmask(btn).max(1);
                        page.drag_samples = 0;
                    }
                    BrowserInputKind::MouseMoved => {
                        if prev_btns != 0 && mouse_button_bitmask(input.button.trim()) != 0 {
                            page.drag_samples = page.drag_samples.saturating_add(1);
                        }
                        page.last_mouse_pos = Some((input.x, input.y));
                    }
                    BrowserInputKind::MouseReleased => {
                        page.last_mouse_pos = Some((input.x, input.y));
                        page.mouse_buttons_down = 0;
                    }
                    _ => {}
                }
            }
            (
                conn,
                page.cdp_session_id.clone(),
                ctrl,
                prev_pos,
                prev_btns,
                page.drag_samples,
                page.last_frame_seq,
            )
        };

        // Direct pointer/keyboard input is strictly gated on user holding control.
        if matches!(
            kind,
            BrowserInputKind::MousePressed
                | BrowserInputKind::MouseReleased
                | BrowserInputKind::MouseMoved
                | BrowserInputKind::MouseWheel
                | BrowserInputKind::Key
                | BrowserInputKind::InsertText
                | BrowserInputKind::EditCommand
        ) && controller != BrowserController::User
        {
            return Err(CdpError("当前由 AI 控制，请先点击「接管」后再操作页面".to_string()));
        }

        match kind {
            BrowserInputKind::MouseMoved => {
                let btn = input.button.trim();
                let buttons = mouse_button_bitmask(btn);
                // Real-time 60Hz human drag samples (<= 80 px per sample) are dispatched
                // immediately 1:1 without synthetic sleep or curve warping so the input queue
                // never lags behind the user's hand. Only bridge coarse jumps (> 80 px) when
                // intermediate points were dropped on a high-RTT relay fallback.
                if buttons != 0 {
                    if let Some(prev) = prev_mouse_pos {
                        if (input.x - prev.0).hypot(input.y - prev.1) > 80.0 {
                            let pts = interpolate_drag_points(prev, (input.x, input.y));
                            let last_idx = pts.len().saturating_sub(1);
                            for (idx, (px, py)) in pts.into_iter().enumerate() {
                                let params = json!({
                                    "type": "mouseMoved",
                                    "x": px,
                                    "y": py,
                                    "button": btn,
                                    "buttons": buttons,
                                    "modifiers": input.modifiers,
                                    "pointerType": "mouse",
                                });
                                let _ = conn
                                    .send_nowait("Input.dispatchMouseEvent", params, Some(&cdp_sid))
                                    .await;
                                if idx < last_idx {
                                    tokio::time::sleep(Duration::from_millis(2)).await;
                                }
                            }
                            return Ok(());
                        }
                    }
                }
                let params = build_mouse_dispatch_params(kind, &input);
                let _ = conn
                    .send_nowait("Input.dispatchMouseEvent", params, Some(&cdp_sid))
                    .await;
                self.emit_pointer(
                    session_id,
                    input.x,
                    input.y,
                    if buttons != 0 { "drag" } else { "move" },
                    "user",
                )
                .await;
            }
            BrowserInputKind::MousePressed | BrowserInputKind::MouseReleased => {
                if kind == BrowserInputKind::MouseReleased && prev_buttons_down != 0 {
                    if let Some(prev) = prev_mouse_pos {
                        if (input.x - prev.0).hypot(input.y - prev.1) > 40.0 {
                            let btn = if !input.button.is_empty() {
                                input.button.as_str()
                            } else {
                                mouse_button_name_from_mask(prev_buttons_down)
                            };
                            let pts = interpolate_drag_points(prev, (input.x, input.y));
                            for (px, py) in pts {
                                let params = json!({
                                    "type": "mouseMoved",
                                    "x": px,
                                    "y": py,
                                    "button": btn,
                                    "buttons": prev_buttons_down,
                                    "modifiers": input.modifiers,
                                    "pointerType": "mouse",
                                });
                                let _ = conn
                                    .send_nowait("Input.dispatchMouseEvent", params, Some(&cdp_sid))
                                    .await;
                                tokio::time::sleep(Duration::from_millis(2)).await;
                            }
                        }
                    }
                }
                // Keep dispatch ordered and non-blocking. An acknowledgement only confirms
                // the CDP command, not which element the page hit or what the page did.
                const METHOD: &str = "Input.dispatchMouseEvent";
                let params = build_mouse_dispatch_params(kind, &input);
                let started = tokio::time::Instant::now();
                let reply = conn.enqueue(METHOD, params, Some(&cdp_sid)).await?;
                self.emit_pointer(
                    session_id,
                    input.x,
                    input.y,
                    if kind == BrowserInputKind::MousePressed {
                        "press"
                    } else {
                        "release"
                    },
                    "user",
                )
                .await;
                let sid = session_id.to_string();
                tokio::spawn(async move {
                    let cdp_ok = reply.wait(METHOD, Duration::from_secs(2)).await.is_ok();
                    tracing::info!(
                        session_id = %sid, ?kind, drag_samples, latest_frame_seq = seq,
                        cdp_ok, cdp_ms = started.elapsed().as_millis() as u64,
                        "browser_mouse_dispatch"
                    );
                });
            }
            BrowserInputKind::MouseWheel => {
                let _ = conn
                    .send_nowait(
                        "Input.dispatchMouseEvent",
                        json!({
                            "type": "mouseWheel",
                            "x": input.x,
                            "y": input.y,
                            "deltaX": input.delta_x,
                            "deltaY": input.delta_y,
                        }),
                        Some(&cdp_sid),
                    )
                    .await;
                self.emit_pointer(
                    session_id,
                    input.x,
                    input.y,
                    if input.delta_y >= 0.0 {
                        "wheel_down"
                    } else {
                        "wheel_up"
                    },
                    "user",
                )
                .await;
            }
            BrowserInputKind::Key => {
                if let Some(k) = named_key(&input.key) {
                    for ev in key_events(k, input.modifiers) {
                        let _ = conn
                            .send_nowait("Input.dispatchKeyEvent", ev, Some(&cdp_sid))
                            .await;
                    }
                }
            }
            BrowserInputKind::InsertText => {
                if !input.text.is_empty() {
                    let _ = conn
                        .send_nowait(
                            "Input.insertText",
                            json!({ "text": input.text }),
                            Some(&cdp_sid),
                        )
                        .await;
                }
            }
            BrowserInputKind::EditCommand => {
                if !input.command.is_empty() {
                    let _ = conn
                        .send_nowait(
                            "Input.dispatchKeyEvent",
                            json!({
                                "type": "rawKeyDown",
                                "key": "",
                                "commands": [input.command],
                            }),
                            Some(&cdp_sid),
                        )
                        .await;
                    let _ = conn
                        .send_nowait(
                            "Input.dispatchKeyEvent",
                            json!({ "type": "keyUp", "key": "" }),
                            Some(&cdp_sid),
                        )
                        .await;
                }
            }
            BrowserInputKind::Navigate => {
                if let Ok(url) = validate_browser_url(&input.text) {
                    let _ = conn
                        .send(
                            "Page.navigate",
                            json!({ "url": url }),
                            Some(&cdp_sid),
                            BROWSER_CDP_ACTION_TIMEOUT,
                        )
                        .await;
                }
            }
            BrowserInputKind::Back => {
                if let Ok(hist) = conn
                    .send(
                        "Page.getNavigationHistory",
                        json!({}),
                        Some(&cdp_sid),
                        Duration::from_secs(5),
                    )
                    .await
                {
                    if let (Some(idx), Some(entries)) = (
                        hist.get("currentIndex").and_then(Value::as_i64),
                        hist.get("entries").and_then(Value::as_array),
                    ) {
                        if idx > 0 {
                            if let Some(entry_id) = entries
                                .get((idx - 1) as usize)
                                .and_then(|e| e.get("id"))
                                .and_then(Value::as_i64)
                            {
                                let _ = conn
                                    .send(
                                        "Page.navigateToHistoryEntry",
                                        json!({ "entryId": entry_id }),
                                        Some(&cdp_sid),
                                        Duration::from_secs(10),
                                    )
                                    .await;
                            }
                        }
                    }
                }
            }
            BrowserInputKind::Forward => {
                if let Ok(hist) = conn
                    .send(
                        "Page.getNavigationHistory",
                        json!({}),
                        Some(&cdp_sid),
                        Duration::from_secs(5),
                    )
                    .await
                {
                    if let (Some(idx), Some(entries)) = (
                        hist.get("currentIndex").and_then(Value::as_i64),
                        hist.get("entries").and_then(Value::as_array),
                    ) {
                        if (idx as usize) + 1 < entries.len() {
                            if let Some(entry_id) = entries
                                .get((idx + 1) as usize)
                                .and_then(|e| e.get("id"))
                                .and_then(Value::as_i64)
                            {
                                let _ = conn
                                    .send(
                                        "Page.navigateToHistoryEntry",
                                        json!({ "entryId": entry_id }),
                                        Some(&cdp_sid),
                                        Duration::from_secs(10),
                                    )
                                    .await;
                            }
                        }
                    }
                }
            }
            BrowserInputKind::Reload => {
                let _ = conn
                    .send(
                        "Page.reload",
                        json!({}),
                        Some(&cdp_sid),
                        Duration::from_secs(10),
                    )
                    .await;
            }
            BrowserInputKind::Close | BrowserInputKind::Unspecified => {}
        }
        Ok(())
    }

    // MARK: - Helpers

    async fn wait_for_ai_control(
        &self,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<bool, CdpError> {
        let (waited, _) = self.wait_for_ai_control_outcome(session_id, cancel).await?;
        Ok(waited)
    }

    async fn wait_for_ai_control_outcome(
        &self,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(bool, ControlWaitOutcome), CdpError> {
        let mut waited = false;
        loop {
            let notified = self.control_notify.notified();
            let outcome = {
                let guard = self.inner.lock().await;
                match guard.pages.get(session_id) {
                    Some(p) if p.controller == BrowserController::User => None,
                    Some(_) => Some(ControlWaitOutcome::ReturnedToAi),
                    None => {
                        if guard.last_page_close.get(session_id).copied() == Some(true) {
                            Some(ControlWaitOutcome::PageClosedByUser)
                        } else {
                            Some(ControlWaitOutcome::PageClosedUnexpectedly)
                        }
                    }
                }
            };
            if let Some(done) = outcome {
                return Ok((waited, done));
            }
            waited = true;
            tokio::select! {
                _ = cancel.cancelled() => {
                    return Err(CdpError("任务已取消".to_string()));
                }
                _ = notified => {}
                _ = tokio::time::sleep(Duration::from_millis(300)) => {}
            }
        }
    }

    async fn conn(&self) -> Result<Arc<CdpConnection>, CdpError> {
        let guard = self.inner.lock().await;
        match guard.connection.as_ref() {
            Some(c) if !c.is_closed() => Ok(Arc::clone(c)),
            _ => Err(CdpError("浏览器未运行".to_string())),
        }
    }

    async fn evaluate(
        &self,
        cdp_sid: &str,
        expression: &str,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        let conn = self.conn().await?;
        let res = conn
            .send(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
                Some(cdp_sid),
                timeout,
            )
            .await?;
        if let Some(details) = res.get("exceptionDetails").and_then(Value::as_object) {
            let text = details
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .or_else(|| details.get("text").and_then(Value::as_str))
                .unwrap_or("脚本错误");
            let prefix: String = text.chars().take(200).collect();
            return Err(CdpError(format!("页面脚本出错：{prefix}")));
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn wait_for_load(&self, cdp_sid: &str, timeout: Duration) {
        let start = tokio::time::Instant::now();
        tokio::time::sleep(Duration::from_millis(300)).await;
        while start.elapsed() < timeout {
            if let Ok(val) = self
                .evaluate(cdp_sid, "document.readyState", Duration::from_secs(3))
                .await
            {
                let state = val.as_str().unwrap_or("");
                if state == "complete"
                    || (state == "interactive" && start.elapsed() > Duration::from_secs(3))
                {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    async fn sync_title_and_url(&self, session_id: &str, cdp_sid: &str) {
        if let Ok(val) = self
            .evaluate(
                cdp_sid,
                BrowserSafety::SYNC_META_SCRIPT,
                Duration::from_secs(3),
            )
            .await
        {
            if let Some(raw) = val.as_str() {
                if let Ok(obj) = serde_json::from_str::<Value>(raw) {
                    let mut guard = self.inner.lock().await;
                    if let Some(p) = guard.pages.get_mut(session_id) {
                        if let Some(title) = obj.get("title").and_then(Value::as_str) {
                            if !title.is_empty() {
                                p.title = title.to_string();
                            }
                        }
                        if let Some(url) = obj.get("url").and_then(Value::as_str) {
                            if !url.is_empty() {
                                p.url = url.to_string();
                            }
                        }
                        if let Some(login_wall) = obj.get("loginWall").and_then(Value::as_bool) {
                            p.dom_login_wall = login_wall;
                        }
                    }
                }
            }
        }
    }

    async fn status_text(&self, session_id: &str) -> String {
        let guard = self.inner.lock().await;
        let Some(page) = guard.pages.get(session_id) else {
            return "当前页面：（已关闭）".to_string();
        };
        let title = if page.title.is_empty() {
            "（无标题）"
        } else {
            page.title.as_str()
        };
        let mut out = format!("当前页面：{title}\nURL：{}", page.url);
        if BrowserSafety::looks_like_login_page(&page.url, &page.title) {
            out.push_str(
                "\n⚠️ 这是登录/验证页面。不要尝试填写账号或密码，请调用 browser_handoff 请用户登录或完成验证后再继续。",
            );
        }
        out
    }

    async fn take_notes(&self, session_id: &str, waited: bool) -> String {
        let mut out = Vec::new();
        let mut guard = self.inner.lock().await;
        if let Some(page) = guard.pages.get_mut(session_id) {
            if waited || page.user_acted {
                out.push(
                    "（用户刚才接管过浏览器，页面可能已变化，请重新 browser_snapshot。）"
                        .to_string(),
                );
            }
            page.user_acted = false;
            if let Some(d) = page.dialog_note.take() {
                out.push(d);
            }
        }
        if out.is_empty() {
            String::new()
        } else {
            format!("{}\n", out.join("\n"))
        }
    }

    async fn begin(
        self: &Arc<Self>,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(BrowserPage, bool), CdpError> {
        let waited = self.wait_for_ai_control(session_id, cancel).await?;
        let page = self.ensure_page(session_id).await?;
        Ok((page, waited))
    }

    async fn mouse_click(
        &self,
        session_id: &str,
        cdp_sid: &str,
        x: f64,
        y: f64,
    ) -> Result<(), CdpError> {
        let conn = self.conn().await?;
        conn.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
            Some(cdp_sid),
            Duration::from_secs(10),
        )
        .await?;
        conn.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": "left",
                "buttons": 1,
                "clickCount": 1
            }),
            Some(cdp_sid),
            Duration::from_secs(10),
        )
        .await?;
        conn.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": "left",
                "buttons": 0,
                "clickCount": 1
            }),
            Some(cdp_sid),
            Duration::from_secs(10),
        )
        .await?;
        self.emit_pointer(session_id, x, y, "click", "ai").await;
        Ok(())
    }

    async fn locate(&self, cdp_sid: &str, ref_id: i64) -> Result<LocatedElement, CdpError> {
        let val = self
            .evaluate(cdp_sid, &locate_script(ref_id), BROWSER_CDP_ACTION_TIMEOUT)
            .await?;
        let Some(raw) = val.as_str() else {
            return Err(CdpError(format!(
                "找不到元素 [{ref_id}]（页面可能已变化），请重新 browser_snapshot。"
            )));
        };
        if raw == "null" {
            return Err(CdpError(format!(
                "找不到元素 [{ref_id}]（页面可能已变化），请重新 browser_snapshot。"
            )));
        }
        serde_json::from_str::<LocatedElement>(raw).map_err(|_| {
            CdpError(format!(
                "找不到元素 [{ref_id}]（页面可能已变化），请重新 browser_snapshot。"
            ))
        })
    }

    // MARK: - 11 Model Actions (X03 / X04)

    pub async fn navigate(
        self: &Arc<Self>,
        session_id: &str,
        raw_url: &str,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.navigate(session_id, raw_url, cancel)).await;
        }
        let url = validate_browser_url(raw_url).map_err(CdpError)?;
        let (page, waited) = self.begin(session_id, cancel).await?;
        let conn = self.conn().await?;
        let res = conn
            .send(
                "Page.navigate",
                json!({ "url": url }),
                Some(&page.cdp_session_id),
                BROWSER_CDP_ACTION_TIMEOUT,
            )
            .await?;
        if let Some(err) = res.get("errorText").and_then(Value::as_str) {
            if !err.is_empty() {
                return Err(CdpError(format!("打开失败：{err}")));
            }
        }
        self.wait_for_load(&page.cdp_session_id, BROWSER_CDP_ACTION_TIMEOUT)
            .await;
        self.sync_title_and_url(session_id, &page.cdp_session_id)
            .await;
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
                if p.url == "about:blank" || p.url.is_empty() {
                    p.url = url;
                }
            }
        }
        let is_login = self.emit_page_state(session_id).await.login_page;
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        if is_login {
            Ok(format!(
                "{notes}已打开。\n{status}\n检测到当前页面需要登录或验证，请直接调用 browser_handoff 请用户接管完成登录（无需先 browser_snapshot）。"
            ))
        } else {
            Ok(format!(
                "{notes}已打开。\n{status}\n下一步用 browser_snapshot 查看可交互元素。"
            ))
        }
    }

    pub async fn snapshot(
        self: &Arc<Self>,
        session_id: &str,
        max_chars: usize,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.snapshot(session_id, max_chars, cancel)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let val = self
            .evaluate(&page.cdp_session_id, SNAPSHOT_SCRIPT, BROWSER_CDP_ACTION_TIMEOUT)
            .await?;
        let Some(raw) = val.as_str() else {
            return Err(CdpError("无法读取页面结构".to_string()));
        };
        let Some(snap) = BrowserSnapshot::parse(raw) else {
            return Err(CdpError("无法解析页面结构".to_string()));
        };
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.url = snap.url.clone();
                if !snap.title.is_empty() {
                    p.title = snap.title.clone();
                }
                p.last_snapshot = Some(snap.clone());
            }
        }
        self.emit_page_state(session_id).await;
        let notes = self.take_notes(session_id, waited).await;
        Ok(format!("{notes}{}", snap.format(max_chars)))
    }

    pub async fn click<F, Fut>(
        self: &Arc<Self>,
        session_id: &str,
        ref_id: i64,
        cancel: &CancellationToken,
        confirm_payment: F,
    ) -> Result<String, CdpError>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = bool>,
    {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.click(session_id, ref_id, cancel, confirm_payment)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let target = self.locate(&page.cdp_session_id, ref_id).await?;
        let stored_text = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .and_then(|p| p.last_snapshot.as_ref())
                .and_then(|s| s.ref_index().get(&ref_id).map(|e| e.text.clone()))
                .unwrap_or_default()
        };
        let label = if target.text.is_empty() {
            stored_text
        } else {
            target.text.clone()
        };

        if BrowserSafety::is_payment_action(&label) {
            {
                let mut guard = self.inner.lock().await;
                if let Some(p) = guard.pages.get_mut(session_id) {
                    p.payment_prompt_pending = true;
                }
            }
            self.emit_page_state(session_id).await;
            let approved = confirm_payment(label.clone()).await;
            {
                let mut guard = self.inner.lock().await;
                if let Some(p) = guard.pages.get_mut(session_id) {
                    p.payment_prompt_pending = false;
                }
            }
            self.emit_page_state(session_id).await;
            if !approved {
                return Err(CdpError(format!(
                    "已拦截：[{ref_id}]「{label}」看起来是支付/下单操作。请调用 browser_handoff 请用户接管后自行完成。"
                )));
            }
        }

        let before_url = page.url.clone();
        if target.reachable {
            self.mouse_click(session_id, &page.cdp_session_id, target.x, target.y)
                .await?;
        } else {
            self.emit_pointer(session_id, target.x, target.y, "click", "ai")
                .await;
            let js = format!(
                "(() => {{ const el = document.querySelector('[data-hs-ref=\"{ref_id}\"]'); if (el) el.click(); return !!el; }})()"
            );
            let _ = self
                .evaluate(&page.cdp_session_id, &js, Duration::from_secs(10))
                .await?;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
        let cur_url = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .map(|p| p.url.clone())
                .unwrap_or_default()
        };
        let ready_state = self
            .evaluate(&page.cdp_session_id, "document.readyState", Duration::from_secs(3))
            .await
            .ok()
            .and_then(|v| v.as_str().map(String::from));
        if ready_state.as_deref() != Some("complete") || cur_url != before_url {
            self.wait_for_load(&page.cdp_session_id, BROWSER_CDP_ACTION_TIMEOUT)
                .await;
        }
        self.sync_title_and_url(session_id, &page.cdp_session_id)
            .await;
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
            }
        }
        self.emit_page_state(session_id).await;
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        Ok(format!("{notes}已点击 [{ref_id}]「{label}」。\n{status}"))
    }

    pub async fn click_point<F, Fut>(
        self: &Arc<Self>,
        session_id: &str,
        x: f64,
        y: f64,
        cancel: &CancellationToken,
        confirm_payment: F,
    ) -> Result<String, CdpError>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = bool>,
    {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.click_point(session_id, x, y, cancel, confirm_payment)).await;
        }
        if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 {
            return Err(CdpError(format!(
                "无效的点击坐标 ({x}, {y})：请提供非负的视口像素坐标。"
            )));
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let val = self
            .evaluate(
                &page.cdp_session_id,
                &locate_point_script(x, y),
                Duration::from_secs(10),
            )
            .await?;
        let located = val
            .as_str()
            .filter(|raw| *raw != "null")
            .and_then(|raw| serde_json::from_str::<LocatedElement>(raw).ok());
        let label = located
            .as_ref()
            .map(|t| t.text.clone())
            .unwrap_or_default();

        if !label.is_empty() && BrowserSafety::is_payment_action(&label) {
            {
                let mut guard = self.inner.lock().await;
                if let Some(p) = guard.pages.get_mut(session_id) {
                    p.payment_prompt_pending = true;
                }
            }
            self.emit_page_state(session_id).await;
            let approved = confirm_payment(label.clone()).await;
            {
                let mut guard = self.inner.lock().await;
                if let Some(p) = guard.pages.get_mut(session_id) {
                    p.payment_prompt_pending = false;
                }
            }
            self.emit_page_state(session_id).await;
            if !approved {
                return Err(CdpError(format!(
                    "已拦截：坐标 ({:.0}, {:.0}) 处的「{label}」看起来是支付/下单操作。请调用 browser_handoff 请用户接管后自行完成。",
                    x, y
                )));
            }
        }

        let before_url = page.url.clone();
        self.mouse_click(session_id, &page.cdp_session_id, x, y)
            .await?;
        tokio::time::sleep(Duration::from_millis(600)).await;
        let cur_url = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .map(|p| p.url.clone())
                .unwrap_or_default()
        };
        let ready_state = self
            .evaluate(
                &page.cdp_session_id,
                "document.readyState",
                Duration::from_secs(3),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(String::from));
        if ready_state.as_deref() != Some("complete") || cur_url != before_url {
            self.wait_for_load(&page.cdp_session_id, BROWSER_CDP_ACTION_TIMEOUT)
                .await;
        }
        self.sync_title_and_url(session_id, &page.cdp_session_id)
            .await;
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
            }
        }
        self.emit_page_state(session_id).await;
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        let label_suffix = if label.is_empty() {
            String::new()
        } else {
            format!("「{label}」")
        };
        Ok(format!(
            "{notes}已点击坐标 ({:.0}, {:.0}){label_suffix}。\n{status}",
            x, y
        ))
    }

    pub async fn type_text(
        self: &Arc<Self>,
        session_id: &str,
        ref_id: i64,
        text: &str,
        submit: bool,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.type_text(session_id, ref_id, text, submit, cancel)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let target = self.locate(&page.cdp_session_id, ref_id).await?;
        let (stored_text, stored_placeholder) = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .and_then(|p| p.last_snapshot.as_ref())
                .and_then(|s| {
                    s.ref_index().get(&ref_id).map(|e| {
                        (
                            e.text.clone(),
                            e.placeholder.clone().unwrap_or_default(),
                        )
                    })
                })
                .unwrap_or_default()
        };
        let elem_label = if target.text.is_empty() {
            stored_text
        } else {
            target.text.clone()
        };
        let combined_label = format!(
            "{elem_label} {} {stored_placeholder}",
            target.placeholder
        );
        if BrowserSafety::is_sensitive_field(
            Some(&target.input_type),
            Some(&target.name),
            Some(&target.autocomplete),
            Some(&combined_label),
        ) {
            return Err(CdpError(format!(
                "已拦截：[{ref_id}] 是密码/银行卡/验证码类输入框，不能由模型填写。请调用 browser_handoff 请用户接管。"
            )));
        }

        if target.reachable {
            self.mouse_click(session_id, &page.cdp_session_id, target.x, target.y)
                .await?;
        }
        let _ = self
            .evaluate(
                &page.cdp_session_id,
                &focus_script(ref_id),
                Duration::from_secs(10),
            )
            .await?;
        let conn = self.conn().await?;
        conn.send(
            "Input.insertText",
            json!({ "text": text }),
            Some(&page.cdp_session_id),
            Duration::from_secs(10),
        )
        .await?;
        if submit {
            if let Some(enter) = named_key("enter") {
                for ev in key_events(enter, 0) {
                    conn.send(
                        "Input.dispatchKeyEvent",
                        ev,
                        Some(&page.cdp_session_id),
                        Duration::from_secs(10),
                    )
                    .await?;
                }
            }
            tokio::time::sleep(Duration::from_millis(600)).await;
            self.wait_for_load(&page.cdp_session_id, BROWSER_CDP_ACTION_TIMEOUT)
                .await;
        }
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
            }
        }
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        let char_count = text.chars().count();
        let enter_note = if submit { "并回车" } else { "" };
        Ok(format!(
            "{notes}已在 [{ref_id}] 输入 {char_count} 个字符{enter_note}。\n{status}"
        ))
    }

    pub async fn press_key(
        self: &Arc<Self>,
        session_id: &str,
        key_name: &str,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.press_key(session_id, key_name, cancel)).await;
        }
        let Some(k) = named_key(key_name) else {
            return Err(CdpError(format!(
                "不支持的按键：{key_name}。可用：Enter, Tab, Escape, Backspace, Delete, ArrowUp/Down/Left/Right, PageUp, PageDown, Home, End, Space"
            )));
        };
        let (page, waited) = self.begin(session_id, cancel).await?;
        let conn = self.conn().await?;
        for ev in key_events(k, 0) {
            conn.send(
                "Input.dispatchKeyEvent",
                ev,
                Some(&page.cdp_session_id),
                Duration::from_secs(10),
            )
            .await?;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        Ok(format!("{notes}已按下 {}。\n{status}", k.key))
    }

    pub async fn scroll(
        self: &Arc<Self>,
        session_id: &str,
        down: bool,
        amount: Option<i64>,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.scroll(session_id, down, amount, cancel)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let px = amount.unwrap_or((page.frame_height * 0.8) as i64).abs() as f64;
        let dy = if down { px } else { -px };
        let conn = self.conn().await?;
        conn.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": page.frame_width / 2.0,
                "y": page.frame_height / 2.0,
                "deltaX": 0,
                "deltaY": dy
            }),
            Some(&page.cdp_session_id),
            Duration::from_secs(10),
        )
        .await?;
        self.emit_pointer(
            session_id,
            page.frame_width / 2.0,
            page.frame_height / 2.0,
            if down { "wheel_down" } else { "wheel_up" },
            "ai",
        )
        .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let pos = self
            .evaluate(
                &page.cdp_session_id,
                "Math.round(scrollY) + ' / ' + Math.round(document.documentElement.scrollHeight - innerHeight)",
                Duration::from_secs(3),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "?".to_string());
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
            }
        }
        let notes = self.take_notes(session_id, waited).await;
        let dir = if down { "下" } else { "上" };
        Ok(format!(
            "{notes}已向{dir}滚动 {} 像素（滚动位置 {pos}）。元素编号已失效，请重新 browser_snapshot。",
            px as i64
        ))
    }

    pub async fn back(
        self: &Arc<Self>,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.back(session_id, cancel)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let conn = self.conn().await?;
        let hist = conn
            .send(
                "Page.getNavigationHistory",
                json!({}),
                Some(&page.cdp_session_id),
                Duration::from_secs(10),
            )
            .await?;
        let idx = hist
            .get("currentIndex")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let entries = hist
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| CdpError("没有可后退的页面".to_string()))?;
        if idx <= 0 {
            return Err(CdpError("没有可后退的页面".to_string()));
        }
        let entry_id = entries
            .get((idx - 1) as usize)
            .and_then(|e| e.get("id"))
            .and_then(Value::as_i64)
            .ok_or_else(|| CdpError("没有可后退的页面".to_string()))?;
        conn.send(
            "Page.navigateToHistoryEntry",
            json!({ "entryId": entry_id }),
            Some(&page.cdp_session_id),
            BROWSER_CDP_ACTION_TIMEOUT,
        )
        .await?;
        self.wait_for_load(&page.cdp_session_id, BROWSER_CDP_ACTION_TIMEOUT)
            .await;
        self.sync_title_and_url(session_id, &page.cdp_session_id)
            .await;
        {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.last_snapshot = None;
            }
        }
        self.emit_page_state(session_id).await;
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        Ok(format!("{notes}已后退。\n{status}"))
    }

    pub async fn screenshot(
        self: &Arc<Self>,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(Vec<u8>, String, String), CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.screenshot(session_id, cancel)).await;
        }
        let (page, _) = self.begin(session_id, cancel).await?;
        let conn = self.conn().await?;
        let res = conn
            .send(
                "Page.captureScreenshot",
                json!({ "format": "jpeg", "quality": 75 }),
                Some(&page.cdp_session_id),
                BROWSER_CDP_ACTION_TIMEOUT,
            )
            .await?;
        let b64 = res
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError("截图失败".to_string()))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| CdpError("截图解码失败".to_string()))?;
        let (title, url) = {
            let guard = self.inner.lock().await;
            guard
                .pages
                .get(session_id)
                .map(|p| (p.title.clone(), p.url.clone()))
                .unwrap_or_default()
        };
        Ok((bytes, title, url))
    }

    pub async fn wait(
        self: &Arc<Self>,
        session_id: &str,
        seconds: f64,
        text: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<String, CdpError> {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.wait(session_id, seconds, text, cancel)).await;
        }
        let (page, waited) = self.begin(session_id, cancel).await?;
        let limit = seconds.clamp(0.5, 30.0);
        let start = tokio::time::Instant::now();
        let deadline = Duration::from_secs_f64(limit);
        if let Some(needle) = text.filter(|s| !s.is_empty()) {
            let literal = serde_json::to_string(&[needle]).unwrap_or_else(|_| "[\"\"]".to_string());
            let expr = format!(
                "(document.body && document.body.innerText || '').includes({literal}[0])"
            );
            while start.elapsed() < deadline {
                if cancel.is_cancelled() {
                    return Err(CdpError("任务已取消".to_string()));
                }
                if let Ok(val) = self
                    .evaluate(&page.cdp_session_id, &expr, Duration::from_secs(3))
                    .await
                {
                    if val.as_bool() == Some(true) {
                        let notes = self.take_notes(session_id, waited).await;
                        let status = self.status_text(session_id).await;
                        return Ok(format!("{notes}已出现文字「{needle}」。\n{status}"));
                    }
                }
                tokio::select! {
                    _ = cancel.cancelled() => return Err(CdpError("任务已取消".to_string())),
                    _ = tokio::time::sleep(Duration::from_millis(400)) => {}
                }
            }
            let notes = self.take_notes(session_id, waited).await;
            let status = self.status_text(session_id).await;
            return Ok(format!(
                "{notes}等待 {} 秒后仍未出现「{needle}」。\n{status}",
                limit as i64
            ));
        }
        tokio::select! {
            _ = cancel.cancelled() => return Err(CdpError("任务已取消".to_string())),
            _ = tokio::time::sleep(deadline) => {}
        }
        let notes = self.take_notes(session_id, waited).await;
        let status = self.status_text(session_id).await;
        Ok(format!("{notes}已等待 {} 秒。\n{status}", limit as i64))
    }

    /// Hands control to the user and waits until they explicitly hand it back (`BrowserController::Ai`).
    /// Disconnecting never auto-approves or auto-returns control.
    pub async fn handoff<F>(
        self: &Arc<Self>,
        session_id: &str,
        reason: &str,
        cancel: &CancellationToken,
        on_state: F,
    ) -> Result<String, CdpError>
    where
        F: Fn(BrowserPageState),
    {
        if let Some(inst) = self.instance_for_session(session_id).await {
            return Box::pin(inst.handoff(session_id, reason, cancel, on_state)).await;
        }
        let _ = self.ensure_page(session_id).await?;
        let state = {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.controller = BrowserController::User;
                p.handoff_reason = Some(reason.to_string());
                Some(p.to_proto(&self.worker_id, true))
            } else {
                None
            }
        };
        if let Some(st) = state {
            self.emit_state(st.clone()).await;
            on_state(st);
        }
        let (_, outcome) = self.wait_for_ai_control_outcome(session_id, cancel).await?;
        match outcome {
            ControlWaitOutcome::PageClosedUnexpectedly => {
                return Err(CdpError(
                    "浏览器标签页在用户接管期间意外关闭，用户可能尚未完成操作。请勿假设操作已完成，可重新打开页面后再发起接管。"
                        .to_string(),
                ));
            }
            ControlWaitOutcome::PageClosedByUser => {
                return Ok(
                    "用户主动关闭了浏览器标签页并结束了接管。\n当前页面：（已关闭）\n如需继续浏览请先重新打开页面。"
                        .to_string(),
                );
            }
            ControlWaitOutcome::ReturnedToAi => {}
        }
        let cdp_sid = {
            let guard = self.inner.lock().await;
            guard.pages.get(session_id).map(|p| p.cdp_session_id.clone())
        };
        if let Some(cdp_sid) = cdp_sid {
            self.sync_title_and_url(session_id, &cdp_sid).await;
        }
        let after_state = {
            let mut guard = self.inner.lock().await;
            if let Some(p) = guard.pages.get_mut(session_id) {
                p.user_acted = false;
                p.last_snapshot = None;
                p.handoff_reason = None;
                Some(p.to_proto(&self.worker_id, true))
            } else {
                None
            }
        };
        if let Some(st) = after_state {
            self.emit_state(st.clone()).await;
            on_state(st);
        }
        let status = self.status_text(session_id).await;
        Ok(format!(
            "用户已完成操作并交还控制。\n{status}\n请先 browser_snapshot 再继续。"
        ))
    }
}

#[derive(Debug, Deserialize)]
struct LocatedElement {
    x: f64,
    y: f64,
    #[serde(default)]
    text: String,
    #[serde(rename = "type", default)]
    input_type: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    autocomplete: String,
    #[serde(default)]
    placeholder: String,
    #[serde(default)]
    reachable: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn mouse_button_bitmask(button: &str) -> u8 {
    match button {
        "left" => 1,
        "right" => 2,
        "middle" => 4,
        "back" => 8,
        "forward" => 16,
        _ => 0,
    }
}

fn mouse_button_name_from_mask(mask: u8) -> &'static str {
    match mask {
        2 => "right",
        4 => "middle",
        8 => "back",
        16 => "forward",
        _ => "left",
    }
}

/// Bridges coarse pointer jumps (when intermediate drag samples were coalesced on a
/// high-RTT fallback relay) without adding synthetic sine-wave artifacts.
fn interpolate_drag_points(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let dist = dx.hypot(dy);
    if !dist.is_finite() || dist <= 12.0 {
        return vec![to];
    }
    let steps = (dist / 12.0).ceil().clamp(2.0, 24.0) as usize;
    let mut out = Vec::with_capacity(steps);
    for i in 1..=steps {
        if i == steps {
            out.push(to);
        } else {
            let t = (i as f64) / (steps as f64);
            out.push(((from.0 + dx * t).round(), (from.1 + dy * t).round()));
        }
    }
    out
}

fn build_mouse_dispatch_params(kind: BrowserInputKind, input: &BrowserInputEvent) -> Value {
    let mouse_type = match kind {
        BrowserInputKind::MousePressed => "mousePressed",
        BrowserInputKind::MouseReleased => "mouseReleased",
        _ => "mouseMoved",
    };
    let mut params = json!({
        "type": mouse_type,
        "x": input.x,
        "y": input.y,
        "modifiers": input.modifiers,
        "pointerType": "mouse",
    });
    if let Some(obj) = params.as_object_mut() {
        match kind {
            BrowserInputKind::MousePressed => {
                let button = if input.button.is_empty() {
                    "left"
                } else {
                    input.button.as_str()
                };
                let buttons = mouse_button_bitmask(button).max(1);
                obj.insert("button".to_string(), json!(button));
                obj.insert("clickCount".to_string(), json!(input.click_count.max(1)));
                obj.insert("buttons".to_string(), json!(buttons));
            }
            BrowserInputKind::MouseReleased => {
                let button = if input.button.is_empty() {
                    "left"
                } else {
                    input.button.as_str()
                };
                obj.insert("button".to_string(), json!(button));
                obj.insert("clickCount".to_string(), json!(input.click_count.max(1)));
                obj.insert("buttons".to_string(), json!(0));
            }
            BrowserInputKind::MouseMoved => {
                let button = input.button.trim();
                let buttons = mouse_button_bitmask(button);
                obj.insert("buttons".to_string(), json!(buttons));
                if buttons != 0 {
                    obj.insert("button".to_string(), json!(button));
                }
            }
            _ => {}
        }
    }
    params
}

fn build_cdp_cookie_param(c: &BrowserCookieParam) -> Option<Value> {
    let name = c.name.trim();
    let raw_domain = c.domain.trim();
    if name.is_empty() || raw_domain.is_empty() {
        return None;
    }
    let bare_host = raw_domain.trim_start_matches('.');
    if bare_host.is_empty() {
        return None;
    }
    let is_host_prefix = name.starts_with("__Host-");
    let is_secure_prefix = name.starts_with("__Secure-");
    let secure = c.secure || is_host_prefix || is_secure_prefix;
    let path = if is_host_prefix || c.path.trim().is_empty() {
        "/"
    } else {
        c.path.trim()
    };
    let scheme = if secure { "https" } else { "http" };
    let host_for_url = if bare_host.contains(':') && !bare_host.starts_with('[') {
        format!("[{bare_host}]")
    } else {
        bare_host.to_string()
    };
    let url = format!(
        "{scheme}://{host_for_url}{}",
        if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        }
    );

    let mut obj = serde_json::Map::new();
    obj.insert("name".to_string(), json!(name));
    obj.insert("value".to_string(), json!(c.value));
    obj.insert("url".to_string(), json!(url));
    obj.insert("path".to_string(), json!(path));
    obj.insert("secure".to_string(), json!(secure));
    obj.insert("httpOnly".to_string(), json!(c.http_only));

    // `__Host-` cookies must never specify a `domain` attribute; host-only cookies
    // likewise omit `domain` so Chromium preserves exact host-only scoping via `url`.
    let preserve_host_only = is_host_prefix || (c.host_only && !raw_domain.starts_with('.'));
    if !preserve_host_only {
        obj.insert("domain".to_string(), json!(raw_domain));
    }

    if let Some(ref ss) = c.same_site {
        let normalized = match ss.trim().to_ascii_lowercase().as_str() {
            "strict" => Some("Strict"),
            "lax" => Some("Lax"),
            "none" if secure => Some("None"),
            _ => None,
        };
        if let Some(valid_ss) = normalized {
            obj.insert("sameSite".to_string(), json!(valid_ss));
        }
    }

    if let Some(exp) = c.expires {
        if exp.is_finite() && exp > 0.0 {
            obj.insert("expires".to_string(), json!(exp));
        }
    }

    Some(Value::Object(obj))
}

fn build_storage_injection_script(
    origin: &str,
    local_storage: &HashMap<String, String>,
    session_storage: &HashMap<String, String>,
) -> Option<String> {
    if origin.is_empty() || (local_storage.is_empty() && session_storage.is_empty()) {
        return None;
    }
    let origin_json = serde_json::to_string(origin).ok()?;
    let local_json = serde_json::to_string(local_storage).ok()?;
    let session_json = serde_json::to_string(session_storage).ok()?;
    Some(format!(
        r#"(() => {{
  try {{
    if (window.location && window.location.origin === {origin_json}) {{
      const localEntries = {local_json};
      for (const [k, v] of Object.entries(localEntries)) {{
        try {{ window.localStorage.setItem(k, v); }} catch (e) {{}}
      }}
      const sessionEntries = {session_json};
      for (const [k, v] of Object.entries(sessionEntries)) {{
        try {{ window.sessionStorage.setItem(k, v); }} catch (e) {{}}
      }}
    }}
  }} catch (e) {{}}
  return true;
}})()"#
    ))
}

#[cfg(test)]
mod tests {
    use super::cdp::parse_devtools_active_port;
    use super::snapshot::{
        key_events, named_key, normalize_browser_url, BrowserSafety, BrowserSnapshot,
    };
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    #[test]
    fn safety_blocks_sensitive_fields_and_detects_payment_and_login() {
        assert!(BrowserSafety::is_sensitive_field(
            Some("password"),
            None,
            None,
            None
        ));
        assert!(BrowserSafety::is_sensitive_field(
            Some("text"),
            Some("cc-number"),
            None,
            None
        ));
        assert!(BrowserSafety::is_sensitive_field(
            Some("text"),
            Some("code"),
            None,
            Some("请输入短信验证码")
        ));
        assert!(BrowserSafety::is_sensitive_field(
            Some("text"),
            Some("cvv"),
            None,
            None
        ));
        assert!(!BrowserSafety::is_sensitive_field(
            Some("search"),
            Some("q"),
            None,
            Some("搜索商品")
        ));

        assert!(BrowserSafety::is_payment_action("提交订单"));
        assert!(BrowserSafety::is_payment_action("Confirm and Pay"));
        assert!(BrowserSafety::is_payment_action("去支付"));
        assert!(BrowserSafety::is_payment_action("立即购买"));
        assert!(!BrowserSafety::is_payment_action("加入购物车"));
        assert!(!BrowserSafety::is_payment_action("查看支付说明详情页"));

        assert!(BrowserSafety::looks_like_login_page(
            "https://passport.jd.com/new/login.aspx",
            "京东-欢迎登录"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            "https://example.com/signin",
            "Example"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            "https://auth.example.com/authorize",
            "Example"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            "https://example.com/home",
            "登录 - 某平台"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            "https://example.com/home",
            "登录/注册"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            "https://example.com/home",
            "微信扫码登录"
        ) || BrowserSafety::looks_like_login_page(
            "https://example.com/home",
            "扫码登录"
        ));
        assert!(!BrowserSafety::looks_like_login_page(
            "https://example.com/blog/how-to-login-guide",
            "How to login guide"
        ));
    }

    #[test]
    fn url_normalization_and_keys_and_snapshot_format() {
        assert_eq!(
            normalize_browser_url("jd.com").as_deref(),
            Some("https://jd.com/")
        );
        assert_eq!(
            normalize_browser_url("http://127.0.0.1:8080/test").as_deref(),
            Some("http://127.0.0.1:8080/test")
        );
        assert!(normalize_browser_url("rust cdp tutorial")
            .unwrap_or_default()
            .starts_with("https://www.bing.com/search?q="));

        assert_eq!(named_key("esc").map(|k| k.key), Some("Escape"));
        assert_eq!(named_key("Return").map(|k| k.key), Some("Enter"));
        assert!(named_key("nonexistent").is_none());
        let evs = key_events(named_key("Enter").unwrap_or_else(|| unreachable!()), 0);
        assert_eq!(evs[0]["type"], "keyDown");
        assert_eq!(evs[1]["type"], "keyUp");

        assert_eq!(
            parse_devtools_active_port("9222\n/devtools/browser/abc-123\n"),
            Some((9222, "/devtools/browser/abc-123".to_string()))
        );
        assert_eq!(parse_devtools_active_port("bad\n/nope"), None);

        let raw = r#"{"url":"https://example.com","title":"Demo","scrollY":0,"scrollHeight":1200,"viewportHeight":860,"elements":[{"ref":1,"tag":"button","text":"提交订单","inView":true},{"ref":2,"tag":"input","type":"password","text":"密码","inView":true}],"text":"Welcome"}"#;
        let snap = BrowserSnapshot::parse(raw).unwrap_or_else(|| unreachable!());
        let formatted = snap.format(12_000);
        assert!(formatted.contains("[1] button \"提交订单\""));
        assert!(formatted.contains("[2] password \"密码\""));
        assert!(formatted.contains("Welcome"));
    }

    #[test]
    fn snapshot_formats_unlabelled_icon_button_with_coordinates_and_point_script() {
        let raw = r#"{"url":"https://detail.tmall.com/item.htm?id=1","title":"Tmall","scrollY":200,"scrollHeight":2000,"viewportHeight":900,"elements":[{"ref":1,"tag":"div","role":"button","text":"","inView":true,"x":980.4,"y":640.6},{"ref":2,"tag":"button","text":"立即购买","inView":true,"x":1100,"y":640}],"text":"SKU"}"#;
        let snap = BrowserSnapshot::parse(raw).unwrap_or_else(|| unreachable!());
        let formatted = snap.format(12_000);
        assert!(
            formatted.contains("[1] button @(980,641)"),
            "expected coordinates for icon-only button, got:\n{formatted}"
        );
        assert!(
            formatted.contains("[2] button \"立即购买\"") && !formatted.contains("@(1100,640)"),
            "expected labelled button to stay compact without redundant coordinates, got:\n{formatted}"
        );
        assert!(SNAPSHOT_SCRIPT.contains("s.cursor !== 'pointer'"));
        let js = locate_point_script(980.0, 641.0);
        assert!(js.contains("document.elementFromPoint(980, 641)"));
    }

    async fn spawn_mock_cdp_server() -> (String, Arc<Mutex<Vec<(String, Option<String>, Value)>>>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("bind: {e}"));
        let addr = listener.local_addr().unwrap_or_else(|e| panic!("addr: {e}"));
        let log: Arc<Mutex<Vec<(String, Option<String>, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let log_srv = Arc::clone(&log);

        tokio::spawn(async move {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (read_half, mut write_half) = stream.into_split();
            let mut reader = BufReader::new(read_half);
            let mut ws_key = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                if line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                        ws_key = v.trim().to_string();
                    }
                }
            }
            // Compute accept key using same RFC 6455 formula.
            let accept = {
                use base64::Engine as _;
                let concat = format!("{ws_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
                // Reuse sha1 via test helper
                let digest = sha1_test(concat.as_bytes());
                base64::engine::general_purpose::STANDARD.encode(digest)
            };
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            let _ = write_half.write_all(resp.as_bytes()).await;

            let mut target_seq = 0u32;
            let mut session_urls: HashMap<String, String> = HashMap::new();
            loop {
                let Ok(frame) = read_client_frame(&mut reader).await else {
                    break;
                };
                let Ok(req) = serde_json::from_slice::<Value>(&frame) else {
                    continue;
                };
                let id = req.get("id").and_then(Value::as_u64).unwrap_or(0);
                let method = req
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let cdp_sid = req
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map(String::from);
                let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
                log_srv
                    .lock()
                    .await
                    .push((method.clone(), cdp_sid.clone(), params.clone()));

                let result = match method.as_str() {
                    "Browser.getVersion" => json!({
                        "userAgent": "Mozilla/5.0 HeadlessChrome/130.0.0.0",
                        "product": "HeadlessChrome/130.0.6723.58"
                    }),
                    "Target.createTarget" => {
                        target_seq += 1;
                        json!({ "targetId": format!("target-{target_seq}") })
                    }
                    "Target.attachToTarget" => {
                        let tid = params
                            .get("targetId")
                            .and_then(Value::as_str)
                            .unwrap_or("target-0");
                        let csid = format!("cdp-{tid}");
                        session_urls.insert(csid.clone(), "about:blank".to_string());
                        json!({ "sessionId": csid })
                    }
                    "Page.navigate" => {
                        let url = params
                            .get("url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if let Some(ref sid) = cdp_sid {
                            session_urls.insert(sid.clone(), url.clone());
                        }
                        json!({ "frameId": "frame-1" })
                    }
                    "Runtime.evaluate" => {
                        let expr = params
                            .get("expression")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let cur_url = cdp_sid
                            .as_ref()
                            .and_then(|s| session_urls.get(s))
                            .cloned()
                            .unwrap_or_else(|| "about:blank".to_string());
                        if expr == "document.readyState" {
                            json!({ "result": { "value": "complete" } })
                        } else if expr.contains("data-hs-ref") && expr.contains("scrollHeight") {
                            let snap = json!({
                                "url": cur_url,
                                "title": format!("Page {}", cdp_sid.as_deref().unwrap_or("")),
                                "scrollY": 0,
                                "scrollHeight": 1000,
                                "viewportHeight": 860,
                                "elements": [
                                    {"ref": 1, "tag": "input", "type": "password", "name": "pwd", "text": "登录密码", "inView": true},
                                    {"ref": 2, "tag": "button", "text": "提交订单", "inView": true},
                                    {"ref": 3, "tag": "input", "type": "text", "name": "q", "text": "搜索框", "inView": true}
                                ],
                                "text": format!("Body for {cur_url}")
                            });
                            json!({ "result": { "value": snap.to_string() } })
                        } else if expr.contains("data-hs-ref=\"1\"") {
                            let loc = json!({"x": 100.0, "y": 100.0, "text": "登录密码", "tag": "input", "type": "password", "name": "pwd", "autocomplete": "current-password", "reachable": true});
                            json!({ "result": { "value": loc.to_string() } })
                        } else if expr.contains("data-hs-ref=\"2\"") {
                            let loc = json!({"x": 200.0, "y": 200.0, "text": "提交订单", "tag": "button", "type": "", "name": "", "autocomplete": "", "reachable": true});
                            json!({ "result": { "value": loc.to_string() } })
                        } else if expr.contains("data-hs-ref=\"3\"") {
                            let loc = json!({"x": 150.0, "y": 150.0, "text": "搜索框", "tag": "input", "type": "text", "name": "q", "autocomplete": "", "reachable": true});
                            json!({ "result": { "value": loc.to_string() } })
                        } else {
                            json!({ "result": { "value": true } })
                        }
                    }
                    "Page.captureScreenshot" => {
                        // Minimal 1x1 JPEG header stub for mock
                        let jpeg = base64::engine::general_purpose::STANDARD
                            .encode(b"\xFF\xD8\xFF\xE0mockjpeg");
                        json!({ "data": jpeg })
                    }
                    "Page.getNavigationHistory" => json!({
                        "currentIndex": 1,
                        "entries": [
                            {"id": 10, "url": "https://prev.example"},
                            {"id": 11, "url": "https://curr.example"}
                        ]
                    }),
                    "Network.getAllCookies" => json!({
                        "cookies": [
                            {
                                "name": "pre_csrf",
                                "value": "tok123",
                                "domain": "passport.site.invalid",
                                "path": "/",
                                "secure": true,
                                "httpOnly": true,
                                "session": true
                            },
                            {
                                "name": "site_pref",
                                "value": "zh",
                                "domain": ".site.invalid",
                                "path": "/",
                                "secure": true,
                                "httpOnly": false,
                                "session": false,
                                "expires": 1900000000.0,
                                "sameSite": "Lax"
                            }
                        ]
                    }),
                    "Storage.setCookies" | "Network.setCookie" => json!({ "success": true }),
                    "Page.addScriptToEvaluateOnNewDocument" => json!({ "identifier": "temp-script-1" }),
                    "Page.removeScriptToEvaluateOnNewDocument" | "Page.reload" => json!({}),
                    _ => json!({}),
                };

                let reply = serde_json::to_vec(&json!({ "id": id, "result": result }))
                    .unwrap_or_default();
                let _ = write_server_frame(&mut write_half, &reply).await;
            }
        });

        (format!("ws://127.0.0.1:{}/devtools/browser/mock", addr.port()), log)
    }

    async fn read_client_frame<R: AsyncReadExt + Unpin>(r: &mut R) -> std::io::Result<Vec<u8>> {
        let mut h = [0u8; 2];
        r.read_exact(&mut h).await?;
        let masked = (h[1] & 0x80) != 0;
        let len = match h[1] & 0x7F {
            n @ 0..=125 => usize::from(n),
            126 => {
                let mut b = [0u8; 2];
                r.read_exact(&mut b).await?;
                usize::from(u16::from_be_bytes(b))
            }
            _ => {
                let mut b = [0u8; 8];
                r.read_exact(&mut b).await?;
                u64::from_be_bytes(b) as usize
            }
        };
        let mut mask = [0u8; 4];
        if masked {
            r.read_exact(&mut mask).await?;
        }
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf).await?;
        if masked {
            for (i, b) in buf.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }
        Ok(buf)
    }

    async fn write_server_frame<W: AsyncWriteExt + Unpin>(w: &mut W, data: &[u8]) -> std::io::Result<()> {
        let mut h = vec![0x81u8];
        if data.len() < 126 {
            h.push(data.len() as u8);
        } else if data.len() <= 0xFFFF {
            h.push(126);
            h.extend_from_slice(&(data.len() as u16).to_be_bytes());
        } else {
            h.push(127);
            h.extend_from_slice(&(data.len() as u64).to_be_bytes());
        }
        w.write_all(&h).await?;
        w.write_all(data).await?;
        w.flush().await
    }

    fn sha1_test(data: &[u8]) -> [u8; 20] {
        let mut h0: u32 = 0x67452301;
        let mut h1: u32 = 0xEFCDAB89;
        let mut h2: u32 = 0x98BADCFE;
        let mut h3: u32 = 0x10325476;
        let mut h4: u32 = 0xC3D2E1F0;
        let bit_len = (data.len() as u64).wrapping_mul(8);
        let mut msg = data.to_vec();
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks_exact(64) {
            let mut w = [0u32; 80];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
            }
            for i in 16..80 {
                w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
            }
            let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
            for (i, &wi) in w.iter().enumerate() {
                let (f, k) = match i {
                    0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                    _ => (b ^ c ^ d, 0xCA62C1D6u32),
                };
                let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
                e = d;
                d = c;
                c = b.rotate_left(30);
                b = a;
                a = temp;
            }
            h0 = h0.wrapping_add(a);
            h1 = h1.wrapping_add(b);
            h2 = h2.wrapping_add(c);
            h3 = h3.wrapping_add(d);
            h4 = h4.wrapping_add(e);
        }
        let mut out = [0u8; 20];
        out[0..4].copy_from_slice(&h0.to_be_bytes());
        out[4..8].copy_from_slice(&h1.to_be_bytes());
        out[8..12].copy_from_slice(&h2.to_be_bytes());
        out[12..16].copy_from_slice(&h3.to_be_bytes());
        out[16..20].copy_from_slice(&h4.to_be_bytes());
        out
    }

    #[tokio::test]
    async fn mock_cdp_coordinate_click_accepts_placeholder_refs() {
        let (ws_url, log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let mgr = BrowserManager::with_options(
            "worker-test".into(),
            tmp.path().into(),
            true,
            Some(ws_url),
        );
        let tools = crate::ToolSuite::new(
            tmp.path().into(),
            tmp.path().into(),
            crate::SandboxPolicy::default(),
            vec![],
            vec![],
            crate::McpHub::default(),
            crate::ProcessRegistry::new(),
        )
        .with_browser("cart".into(), Arc::clone(&mgr), |_| {});
        let cancel = CancellationToken::new();
        mgr.navigate("cart", "https://shop.example", &cancel)
            .await
            .unwrap();
        for reference in [0, -1] {
            let input = json!({"ref":reference,"x":790,"y":709});
            let out = tools.execute("browser_click", &input, &cancel).await;
            assert!(!out.is_error, "{}", out.content);
        }
        // A valid ref still takes precedence and must pass payment confirmation.
        let payment = json!({"ref":2,"x":790,"y":709});
        let denied = tools.execute("browser_click", &payment, &cancel).await;
        assert!(denied.is_error && denied.content.contains("支付/下单"));
        let empty = json!({"ref":0,"x":0,"y":0});
        assert!(
            tools
                .execute("browser_click", &empty, &cancel)
                .await
                .is_error
        );
        let clicks: Vec<_> = log
            .lock()
            .await
            .iter()
            .filter(|(method, _, p)| {
                method == "Input.dispatchMouseEvent" && p["type"] == "mousePressed"
            })
            .map(|(_, _, p)| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
            .collect();
        assert_eq!(clicks, vec![(790.0, 709.0); 2]);
        mgr.shutdown().await;
    }

    #[tokio::test]
    async fn mock_cdp_isolation_safety_and_handoff() {
        let (ws_url, _log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tmp: {e}"));
        let mgr = BrowserManager::with_options(
            "worker-test".to_string(),
            tmp.path().to_path_buf(),
            true,
            Some(ws_url),
        );
        let cancel = CancellationToken::new();

        // Two sessions get isolated tabs & snapshots.
        let nav_a = mgr
            .navigate("sess-a", "https://site-a.example", &cancel)
            .await
            .unwrap_or_else(|e| panic!("nav_a: {e}"));
        assert!(nav_a.contains("site-a.example"));
        let nav_b = mgr
            .navigate("sess-b", "https://site-b.example", &cancel)
            .await
            .unwrap_or_else(|e| panic!("nav_b: {e}"));
        assert!(nav_b.contains("site-b.example"));

        let snap_a = mgr
            .snapshot("sess-a", 12_000, &cancel)
            .await
            .unwrap_or_else(|e| panic!("snap_a: {e}"));
        let snap_b = mgr
            .snapshot("sess-b", 12_000, &cancel)
            .await
            .unwrap_or_else(|e| panic!("snap_b: {e}"));
        assert!(snap_a.contains("site-a.example"));
        assert!(!snap_a.contains("site-b.example"));
        assert!(snap_b.contains("site-b.example"));

        // Closing sess-b must not affect sess-a.
        mgr.close_page("sess-b").await;
        assert!(!mgr.page_state("sess-b").await.active);
        assert!(mgr.page_state("sess-a").await.active);

        // Sensitive field (password ref=1) must be unconditionally blocked.
        let err = mgr
            .type_text("sess-a", 1, "secret123", false, &cancel)
            .await
            .expect_err("password must be blocked");
        assert!(err.0.contains("密码/银行卡/验证码"));

        // Normal text field (ref=3) succeeds.
        let ok = mgr
            .type_text("sess-a", 3, "macbook", false, &cancel)
            .await
            .unwrap_or_else(|e| panic!("type_text: {e}"));
        assert!(ok.contains("输入 7 个字符"));

        // Payment button (ref=2) denied -> blocked.
        let pay_err = mgr
            .click("sess-a", 2, &cancel, |_| async { false })
            .await
            .expect_err("payment deny must block");
        assert!(pay_err.0.contains("支付/下单"));

        // Payment button (ref=2) explicitly approved -> succeeds.
        let pay_ok = mgr
            .click("sess-a", 2, &cancel, |_| async { true })
            .await
            .unwrap_or_else(|e| panic!("payment approve: {e}"));
        assert!(pay_ok.contains("已点击 [2]「提交订单」"));

        // Handoff waits until user hands control back to AI.
        let mgr_task = Arc::clone(&mgr);
        let cancel_task = cancel.clone();
        let handoff_handle = tokio::spawn(async move {
            mgr_task
                .handoff("sess-a", "请完成登录", &cancel_task, |_| {})
                .await
        });
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(!handoff_handle.is_finished());
        let st = mgr.page_state("sess-a").await;
        assert_eq!(st.controller, BrowserController::User as i32);
        assert_eq!(st.handoff_reason, "请完成登录");

        // Hand control back to AI.
        mgr.set_controller("sess-a", BrowserController::Ai).await;
        let handoff_res = handoff_handle
            .await
            .unwrap_or_else(|e| panic!("join: {e}"))
            .unwrap_or_else(|e| panic!("handoff: {e}"));
        assert!(handoff_res.contains("交还控制"));
        assert!(handoff_res.contains("browser_snapshot"));

        mgr.shutdown().await;
    }

    #[tokio::test]
    async fn detached_from_target_reattaches_without_ending_handoff() {
        let (ws_url, _log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tmp: {e}"));
        let mgr = BrowserManager::with_options(
            "worker-test".to_string(),
            tmp.path().to_path_buf(),
            true,
            Some(ws_url),
        );
        let cancel = CancellationToken::new();

        mgr.navigate("sess-reattach", "https://login.taobao.com", &cancel)
            .await
            .unwrap_or_else(|e| panic!("navigate: {e}"));

        let (tid, old_cdp) = {
            let guard = mgr.inner.lock().await;
            let p = guard.pages.get("sess-reattach").expect("page exists");
            (p.target_id.clone(), p.cdp_session_id.clone())
        };

        let mgr_task = Arc::clone(&mgr);
        let cancel_task = cancel.clone();
        let handoff_handle = tokio::spawn(async move {
            mgr_task
                .handoff("sess-reattach", "请扫码登录", &cancel_task, |_| {})
                .await
        });
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(!handoff_handle.is_finished());

        // Simulate COOP/process-swap detach while user holds control.
        mgr.handle_cdp_event(
            "Target.detachedFromTarget".to_string(),
            json!({ "targetId": tid, "sessionId": old_cdp }),
            None,
        )
        .await;

        assert!(!handoff_handle.is_finished());
        let st = mgr.page_state("sess-reattach").await;
        assert!(st.active);
        assert_eq!(st.controller, BrowserController::User as i32);

        mgr.set_controller("sess-reattach", BrowserController::Ai)
            .await;
        let handoff_res = handoff_handle
            .await
            .unwrap_or_else(|e| panic!("join: {e}"))
            .unwrap_or_else(|e| panic!("handoff: {e}"));
        assert!(handoff_res.contains("交还控制"));

        mgr.shutdown().await;
    }

    #[tokio::test]
    async fn target_destroyed_and_user_close_during_handoff() {
        let (ws_url, _log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tmp: {e}"));
        let mgr = BrowserManager::with_options(
            "worker-test".to_string(),
            tmp.path().to_path_buf(),
            true,
            Some(ws_url),
        );
        let emitted: Arc<std::sync::Mutex<Vec<BrowserPageState>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let emitted_sink = Arc::clone(&emitted);
        mgr.set_stream_sink(Some(Arc::new(move |ev| {
            if let Some(st) = ev.state {
                if let Ok(mut guard) = emitted_sink.lock() {
                    guard.push(st);
                }
            }
        })))
        .await;
        let cancel = CancellationToken::new();

        // Case 1: Unexpected Target.targetDestroyed during user handoff -> Err + error_message.
        mgr.navigate("sess-destroy", "https://login.taobao.com", &cancel)
            .await
            .unwrap_or_else(|e| panic!("navigate destroy: {e}"));
        let destroy_tid = {
            let guard = mgr.inner.lock().await;
            guard
                .pages
                .get("sess-destroy")
                .expect("page exists")
                .target_id
                .clone()
        };
        let mgr_task = Arc::clone(&mgr);
        let cancel_task = cancel.clone();
        let destroy_handoff = tokio::spawn(async move {
            mgr_task
                .handoff("sess-destroy", "请登录", &cancel_task, |_| {})
                .await
        });
        tokio::time::sleep(Duration::from_millis(80)).await;
        mgr.handle_cdp_event(
            "Target.targetDestroyed".to_string(),
            json!({ "targetId": destroy_tid }),
            None,
        )
        .await;
        let err = destroy_handoff
            .await
            .unwrap_or_else(|e| panic!("join destroy: {e}"))
            .expect_err("unexpected targetDestroyed during handoff must return Err");
        assert!(err.0.contains("意外关闭"));
        let has_error_state = emitted
            .lock()
            .expect("lock emitted")
            .iter()
            .any(|st| st.session_id == "sess-destroy" && !st.active && st.error_message.contains("意外关闭"));
        assert!(has_error_state, "inactive state should carry error_message");

        // Case 2: Explicit user close_page during handoff -> Ok with user-closed notice.
        mgr.navigate("sess-user-close", "https://login.taobao.com", &cancel)
            .await
            .unwrap_or_else(|e| panic!("navigate user-close: {e}"));
        let mgr_task2 = Arc::clone(&mgr);
        let cancel_task2 = cancel.clone();
        let user_close_handoff = tokio::spawn(async move {
            mgr_task2
                .handoff("sess-user-close", "请登录", &cancel_task2, |_| {})
                .await
        });
        tokio::time::sleep(Duration::from_millis(80)).await;
        mgr.close_page("sess-user-close").await;
        let ok_msg = user_close_handoff
            .await
            .unwrap_or_else(|e| panic!("join user-close: {e}"))
            .unwrap_or_else(|e| panic!("user close handoff: {e}"));
        assert!(ok_msg.contains("用户主动关闭了浏览器标签页"));

        mgr.shutdown().await;
    }

    #[test]
    fn mouse_drag_dispatch_params_include_buttons_bitmask() {
        let down = build_mouse_dispatch_params(
            BrowserInputKind::MousePressed,
            &BrowserInputEvent {
                x: 100.0,
                y: 200.0,
                button: "left".to_string(),
                click_count: 1,
                modifiers: 0,
                ..Default::default()
            },
        );
        assert_eq!(down["type"], "mousePressed");
        assert_eq!(down["button"], "left");
        assert_eq!(down["buttons"], 1);

        let drag = build_mouse_dispatch_params(
            BrowserInputKind::MouseMoved,
            &BrowserInputEvent {
                x: 160.0,
                y: 202.0,
                button: "left".to_string(),
                modifiers: 0,
                ..Default::default()
            },
        );
        assert_eq!(drag["type"], "mouseMoved");
        assert_eq!(drag["button"], "left");
        assert_eq!(drag["buttons"], 1);

        let right_drag = build_mouse_dispatch_params(
            BrowserInputKind::MouseMoved,
            &BrowserInputEvent {
                x: 170.0,
                y: 202.0,
                button: "right".to_string(),
                modifiers: 0,
                ..Default::default()
            },
        );
        assert_eq!(right_drag["button"], "right");
        assert_eq!(right_drag["buttons"], 2);

        let hover = build_mouse_dispatch_params(
            BrowserInputKind::MouseMoved,
            &BrowserInputEvent {
                x: 180.0,
                y: 205.0,
                button: String::new(),
                modifiers: 0,
                ..Default::default()
            },
        );
        assert_eq!(hover["type"], "mouseMoved");
        assert_eq!(hover["buttons"], 0);
        assert!(hover.get("button").is_none());

        let up = build_mouse_dispatch_params(
            BrowserInputKind::MouseReleased,
            &BrowserInputEvent {
                x: 260.0,
                y: 203.0,
                button: "left".to_string(),
                click_count: 1,
                modifiers: 0,
                ..Default::default()
            },
        );
        assert_eq!(up["type"], "mouseReleased");
        assert_eq!(up["button"], "left");
        assert_eq!(up["buttons"], 0);
        assert_eq!(up["pointerType"], "mouse");
    }

    #[test]
    fn interpolate_drag_points_produces_monotonic_trajectory_ending_at_target() {
        let short = interpolate_drag_points((100.0, 200.0), (105.0, 201.0));
        assert_eq!(short, vec![(105.0, 201.0)]);

        let pts = interpolate_drag_points((100.0, 200.0), (360.0, 202.0));
        assert!(pts.len() >= 20, "expected >=20 points, got {}", pts.len());
        assert_eq!(pts.last().copied(), Some((360.0, 202.0)));
        for win in pts.windows(2) {
            assert!(win[1].0 > win[0].0, "x should be strictly increasing: {win:?}");
        }
    }

    #[test]
    fn safety_detects_slider_and_punish_pages() {
        let scheme = "https";
        assert!(BrowserSafety::looks_like_login_page(
            &format!("{scheme}://s.shop.invalid/search/_____tmd_____/punish?x5secdata=abc"),
            "商品搜索"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            &format!("{scheme}://sec.shop.invalid/query.htm"),
            "安全验证"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            &format!("{scheme}://shop.invalid/check?baxia=1"),
            "Shop"
        ));
        assert!(BrowserSafety::looks_like_login_page(
            &format!("{scheme}://shop.invalid/page"),
            "滑动验证"
        ));
        assert!(!BrowserSafety::looks_like_login_page(
            &format!("{scheme}://shop.invalid/blog/how-to-login-guide"),
            "How to login guide"
        ));
        assert!(BrowserSafety::SYNC_META_SCRIPT.contains("#nc_1_n1z"));
        assert!(BrowserSafety::SYNC_META_SCRIPT.contains("向右滑动"));
    }

    #[tokio::test]
    async fn mock_cdp_drag_interpolates_intermediate_moves_before_release() {
        let (ws_url, log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tmp: {e}"));
        let mgr = BrowserManager::with_options(
            "worker-test".to_string(),
            tmp.path().to_path_buf(),
            true,
            Some(ws_url),
        );
        let cancel = CancellationToken::new();
        let target_url = format!("{}://site.invalid", "https");
        mgr.navigate("sess-drag", &target_url, &cancel)
            .await
            .unwrap_or_else(|e| panic!("nav: {e}"));
        mgr.set_controller("sess-drag", BrowserController::User).await;

        mgr.handle_user_input(
            "sess-drag",
            BrowserInputEvent {
                kind: BrowserInputKind::MousePressed as i32,
                x: 100.0,
                y: 200.0,
                button: "left".to_string(),
                click_count: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("press: {e}"));

        mgr.handle_user_input(
            "sess-drag",
            BrowserInputEvent {
                kind: BrowserInputKind::MouseReleased as i32,
                x: 360.0,
                y: 202.0,
                button: "left".to_string(),
                click_count: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("release: {e}"));

        tokio::time::sleep(Duration::from_millis(50)).await;

        let mouse_events: Vec<Value> = log
            .lock()
            .await
            .iter()
            .filter(|(m, _, _)| m == "Input.dispatchMouseEvent")
            .map(|(_, _, p)| p.clone())
            .collect();
        let press_idx = mouse_events
            .iter()
            .position(|p| p["type"] == "mousePressed")
            .expect("mousePressed recorded");
        let release_idx = mouse_events
            .iter()
            .position(|p| p["type"] == "mouseReleased")
            .expect("mouseReleased recorded");
        assert!(release_idx > press_idx + 10, "expected interpolated mouseMoved steps before release");
        for ev in &mouse_events[(press_idx + 1)..release_idx] {
            assert_eq!(ev["type"], "mouseMoved");
            assert_eq!(ev["buttons"], 1);
            assert_eq!(ev["pointerType"], "mouse");
        }

        mgr.shutdown().await;
    }

    #[test]
    fn proxy_host_and_ip_validation_blocks_ssrf_targets() {
        assert_eq!(
            validate_browser_proxy_host("Passport.Example.com.", 443).unwrap(),
            "passport.example.com"
        );
        assert!(validate_browser_proxy_host("example.com", 0).is_err());
        assert!(validate_browser_proxy_host("localhost", 8080).is_err());
        assert!(validate_browser_proxy_host("api.localhost", 8080).is_err());
        assert!(validate_browser_proxy_host("127.0.0.1", 9222).is_err());
        assert!(validate_browser_proxy_host("[::1]", 9222).is_err());
        assert!(validate_browser_proxy_host("0.0.0.0", 80).is_err());
        assert!(validate_browser_proxy_host("169.254.169.254", 80).is_err());
        assert!(validate_browser_proxy_host("100.100.100.200", 80).is_err());
        assert!(validate_browser_proxy_host("metadata.google.internal", 80).is_err());
        assert!(validate_browser_proxy_host("[::ffff:127.0.0.1]", 9222).is_err());
        assert!(validate_browser_proxy_host("[fe80::1]", 443).is_err());
        assert!(validate_browser_proxy_host("[fd00:ec2::254]", 80).is_err());
        // Public and corporate VPC addresses remain permitted for Worker-proxied login.
        assert_eq!(
            validate_browser_proxy_host("10.20.30.40", 8443).unwrap(),
            "10.20.30.40"
        );
        assert_eq!(
            validate_browser_proxy_host("93.184.216.34", 443).unwrap(),
            "93.184.216.34"
        );
    }

    #[test]
    fn cdp_cookie_builder_respects_host_prefix_and_samesite_rules() {
        let host_prefixed = BrowserCookieParam {
            name: "__Host-sess".to_string(),
            value: "secret".to_string(),
            domain: "login.example.com".to_string(),
            path: "/custom".to_string(),
            secure: false,
            http_only: true,
            same_site: Some("Lax".to_string()),
            expires: None,
            host_only: true,
        };
        let built = build_cdp_cookie_param(&host_prefixed).expect("__Host- cookie");
        assert!(built.get("domain").is_none(), "__Host- must omit domain");
        assert_eq!(built["path"], "/");
        assert_eq!(built["secure"], true);
        assert_eq!(built["httpOnly"], true);
        assert_eq!(built["url"], "https://login.example.com/");

        let domain_cookie = BrowserCookieParam {
            name: "sid".to_string(),
            value: "v1".to_string(),
            domain: ".example.com".to_string(),
            path: "/".to_string(),
            secure: false,
            http_only: true,
            same_site: Some("None".to_string()), // dropped when !secure
            expires: Some(1_900_000_000.0),
            host_only: false,
        };
        let built_dom = build_cdp_cookie_param(&domain_cookie).expect("domain cookie");
        assert_eq!(built_dom["domain"], ".example.com");
        assert!(built_dom.get("sameSite").is_none());
        assert_eq!(built_dom["expires"], 1_900_000_000.0);
    }

    #[tokio::test]
    async fn mock_cdp_export_and_import_auth_state_restores_ai_control() {
        let (ws_url, log) = spawn_mock_cdp_server().await;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tmp: {e}"));
        let mgr = BrowserManager::with_options(
            "worker-auth".to_string(),
            tmp.path().to_path_buf(),
            true,
            Some(ws_url),
        );
        let cancel = CancellationToken::new();
        mgr.navigate("sess-auth", "https://passport.site.invalid/login", &cancel)
            .await
            .unwrap_or_else(|e| panic!("nav: {e}"));
        mgr.set_controller("sess-auth", BrowserController::User).await;

        let exported = mgr
            .export_auth_state("sess-auth")
            .await
            .unwrap_or_else(|e| panic!("export: {e}"));
        assert_eq!(exported.url, "https://passport.site.invalid/login");
        assert_eq!(exported.cookies.len(), 2);
        assert!(exported.cookies[0].host_only);
        assert!(!exported.cookies[1].host_only);

        let mut local_storage = HashMap::new();
        local_storage.insert("jwt_token".to_string(), "eyJ.test".to_string());
        let import_bundle = BrowserAuthBundle {
            url: "https://app.site.invalid/dashboard".to_string(),
            origin: "https://app.site.invalid".to_string(),
            user_agent: Some(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15"
                    .to_string(),
            ),
            captcha_url: None,
            cookies: vec![BrowserCookieParam {
                name: "SESSDATA".to_string(),
                value: "authed_cookie".to_string(),
                domain: ".site.invalid".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                same_site: Some("Lax".to_string()),
                expires: Some(1_950_000_000.0),
                host_only: false,
            }],
            local_storage,
            session_storage: HashMap::new(),
        };

        let st = mgr
            .import_auth_state("sess-auth", import_bundle)
            .await
            .unwrap_or_else(|e| panic!("import: {e}"));
        assert_eq!(st.controller, BrowserController::Ai as i32);
        assert!(st.handoff_reason.is_empty());

        let recorded = log.lock().await.clone();
        assert!(recorded.iter().any(|(m, _, p)| {
            m == "Emulation.setUserAgentOverride"
                && p.get("platform").and_then(Value::as_str) == Some("MacIntel")
                && p.get("userAgentMetadata").is_none()
        }));
        assert!(recorded.iter().any(|(m, _, _)| m == "Storage.setCookies"));
        assert!(recorded.iter().any(|(m, _, p)| {
            m == "Page.navigate"
                && p.get("url").and_then(Value::as_str)
                    == Some("https://app.site.invalid/dashboard")
        }));
        assert!(recorded
            .iter()
            .any(|(m, _, _)| m == "Page.removeScriptToEvaluateOnNewDocument"));

        mgr.shutdown().await;
    }
}
