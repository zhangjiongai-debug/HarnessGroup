use crate::browser_interaction::{self as interaction, Budget, Drag};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use harness_engine::{
    is_allowed_browser_proxy_ip, validate_browser_proxy_host, BrowserAuthBundle, BrowserManager,
    BrowserPointerEvent,
};
use harness_proto::harness::v1::{
    BrowserCommand, BrowserCommandKind, BrowserController, BrowserInputEvent, BrowserInputKind,
    BrowserPageState, BrowserStreamEvent,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, watch, Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const QUIC_ALPN: &str = "harness-quic/1";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

// Browser & PTY stream frame types (after JSON StreamOpenAck)
const FRAME_JSON_OR_DATA: u8 = 1;
const FRAME_BROWSER_JPEG_OR_PTY_RESIZE: u8 = 2;
const FRAME_PTY_EXIT: u8 = 3;
const FRAME_BROWSER_DELTA_JPEG: u8 = 4;

const DELTA_FLAG_KEYFRAME: u8 = 0x01;
const STALE_FRAME_MAX_AGE_MS: u64 = 350;
const STALE_FALLBACK_DELAY: Duration = Duration::from_millis(80);
const ACTIVE_STREAM_WINDOW: Duration = Duration::from_millis(120);
const QUIC_STATS_REPORT_INTERVAL: Duration = Duration::from_secs(3);

static CRYPTO_PROVIDER_INIT: OnceLock<()> = OnceLock::new();

fn ensure_crypto_provider() {
    CRYPTO_PROVIDER_INIT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Debug, Clone)]
pub struct QuicServerAdvertised {
    pub local_addr: SocketAddr,
    pub addrs: Vec<String>,
    pub cert_sha256: String,
    pub token: String,
    pub alpn: String,
}

/// Coordinates browser streaming reference counts across QUIC direct subscribers
/// and Control-Plane relay requests so `set_streaming(false)` is always called when
/// the last consumer disconnects.
pub struct BrowserStreamCoordinator {
    browser: Arc<BrowserManager>,
    sessions: Mutex<HashMap<String, (usize, bool)>>,
    last_probe: Mutex<HashMap<String, tokio::time::Instant>>,
}

impl BrowserStreamCoordinator {
    pub fn new(browser: Arc<BrowserManager>) -> Self {
        Self {
            browser,
            sessions: Mutex::new(HashMap::new()),
            last_probe: Mutex::new(HashMap::new()),
        }
    }

    pub async fn quic_enter(&self, session_id: &str) {
        let sid = session_id.trim();
        if sid.is_empty() {
            return;
        }
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let entry = guard.entry(sid.to_string()).or_insert((0, false));
            entry.0 += 1;
        }
        self.browser.set_streaming(sid, true).await;
    }

    pub async fn quic_leave(&self, session_id: &str) {
        let sid = session_id.trim();
        if sid.is_empty() {
            return;
        }
        let stop = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = guard.get_mut(sid) {
                entry.0 = entry.0.saturating_sub(1);
                if entry.0 == 0 && !entry.1 {
                    guard.remove(sid);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if stop {
            self.browser.set_streaming(sid, false).await;
        }
    }

    pub async fn set_relay_streaming(&self, session_id: &str, enabled: bool) {
        if !enabled {
            self.last_probe
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(session_id.trim());
        }
        let sid = session_id.trim();
        if sid.is_empty() {
            return;
        }
        let want = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if enabled {
                let entry = guard.entry(sid.to_string()).or_insert((0, false));
                entry.1 = true;
                true
            } else if let Some(entry) = guard.get_mut(sid) {
                entry.1 = false;
                let active = entry.0 > 0;
                if !active {
                    guard.remove(sid);
                }
                active
            } else {
                false
            }
        };
        self.browser.set_streaming(sid, want).await;
    }

    pub async fn clear_all_relay_streaming(&self) {
        self.last_probe
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let to_stop: Vec<String> = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let mut stop = Vec::new();
            guard.retain(|sid, (quic_subs, relay)| {
                *relay = false;
                if *quic_subs == 0 {
                    stop.push(sid.clone());
                    false
                } else {
                    true
                }
            });
            stop
        };
        for sid in to_stop {
            self.browser.set_streaming(&sid, false).await;
        }
    }

    // Sparse samples only when a relay subscriber actually exists alongside
    // QUIC. A normal direct session never sends JPEGs through Control.
    pub fn forward_relay_frame(&self, session_id: &str) -> bool {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        match sessions.get(session_id) {
            Some((0, _)) | None => true,
            Some((_, false)) => false,
            Some((_, true)) => {
                let mut times = self.last_probe.lock().unwrap_or_else(|e| e.into_inner());
                if times
                    .get(session_id)
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(400))
                {
                    return false;
                }
                times.insert(session_id.to_owned(), tokio::time::Instant::now());
                true
            }
        }
    }

    #[cfg(test)]
    pub fn has_quic_subscriber(&self, session_id: &str) -> bool {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(session_id).is_some_and(|(q, _)| *q > 0)
    }
}

pub struct QuicDirectServer {
    pub advertised: QuicServerAdvertised,
    endpoint: quinn::Endpoint,
    punch_socket: Arc<crate::nat_punch::NatPunchSocket>,
    browser_tx: broadcast::Sender<BrowserStreamEvent>,
}

#[derive(Debug, Deserialize)]
struct StreamOpenHeader {
    token: String,
    kind: String,
    #[serde(default)]
    subkind: String,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    artifact_id: String,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    target_host: String,
    #[serde(default)]
    target_port: u16,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    cols: u16,
    #[serde(default)]
    rows: u16,
    #[serde(default)]
    shell: String,
    #[serde(default)]
    supports_delta: bool,
    #[serde(default)]
    supports_regions: bool,
    #[serde(default)]
    supports_scaled_viewport: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct StreamOpenAck {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delta_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region_subscription: Option<u64>,
}

impl StreamOpenAck {
    fn ok() -> Self {
        Self {
            ok: true,
            code: None,
            error: None,
            total_size: None,
            offset: None,
            shell: None,
            cwd: None,
            delta_enabled: None,
            region_subscription: None,
        }
    }

    fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
            error: Some(error.into()),
            total_size: None,
            offset: None,
            shell: None,
            cwd: None,
            delta_enabled: None,
            region_subscription: None,
        }
    }
}

/// Wire JSON representation matching macOS `BrowserPageStateDTO` (camelCase).
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserStateWire {
    session_id: String,
    worker_id: String,
    active: bool,
    url: String,
    title: String,
    controller: String,
    handoff_reason: String,
    login_page: bool,
    payment_prompt_pending: bool,
    can_go_back: bool,
    can_go_forward: bool,
    viewport_width: f64,
    viewport_height: f64,
    updated_at_unix_ms: String,
    error_message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer_actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pointer_seq: Option<u64>,
}

impl From<&BrowserPageState> for BrowserStateWire {
    fn from(s: &BrowserPageState) -> Self {
        let controller = match BrowserController::try_from(s.controller) {
            Ok(BrowserController::User) => "BROWSER_CONTROLLER_USER",
            Ok(BrowserController::Ai) => "BROWSER_CONTROLLER_AI",
            _ => "BROWSER_CONTROLLER_UNSPECIFIED",
        };
        Self {
            session_id: s.session_id.clone(),
            worker_id: s.worker_id.clone(),
            active: s.active,
            url: s.url.clone(),
            title: s.title.clone(),
            controller: controller.to_string(),
            handoff_reason: s.handoff_reason.clone(),
            login_page: s.login_page,
            payment_prompt_pending: s.payment_prompt_pending,
            can_go_back: s.can_go_back,
            can_go_forward: s.can_go_forward,
            viewport_width: s.viewport_width,
            viewport_height: s.viewport_height,
            updated_at_unix_ms: s.updated_at_unix_ms.to_string(),
            error_message: s.error_message.clone(),
            pointer_x: None,
            pointer_y: None,
            pointer_kind: None,
            pointer_actor: None,
            pointer_seq: None,
        }
    }
}

impl BrowserStateWire {
    fn with_pointer(mut self, ptr: Option<&BrowserPointerEvent>) -> Self {
        if let Some(p) = ptr {
            self.pointer_x = Some(p.x);
            self.pointer_y = Some(p.y);
            self.pointer_kind = Some(p.kind.clone());
            self.pointer_actor = Some(p.actor.clone());
            self.pointer_seq = Some(p.seq);
        }
        self
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserClientCommand {
    action: String,
    #[serde(default)]
    controller: String,
    #[serde(default)]
    input: Option<BrowserInputWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserInputWire {
    kind: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    button: String,
    #[serde(default)]
    click_count: i32,
    #[serde(default)]
    delta_x: f64,
    #[serde(default)]
    delta_y: f64,
    #[serde(default)]
    key: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    modifiers: i32,
    #[serde(default)]
    command: String,
}

impl BrowserInputWire {
    fn into_proto(self) -> BrowserInputEvent {
        let kind = match self.kind.as_str() {
            "BROWSER_INPUT_KIND_MOUSE_PRESSED" => BrowserInputKind::MousePressed,
            "BROWSER_INPUT_KIND_MOUSE_RELEASED" => BrowserInputKind::MouseReleased,
            "BROWSER_INPUT_KIND_MOUSE_MOVED" => BrowserInputKind::MouseMoved,
            "BROWSER_INPUT_KIND_MOUSE_WHEEL" => BrowserInputKind::MouseWheel,
            "BROWSER_INPUT_KIND_KEY" => BrowserInputKind::Key,
            "BROWSER_INPUT_KIND_INSERT_TEXT" => BrowserInputKind::InsertText,
            "BROWSER_INPUT_KIND_EDIT_COMMAND" => BrowserInputKind::EditCommand,
            "BROWSER_INPUT_KIND_NAVIGATE" => BrowserInputKind::Navigate,
            "BROWSER_INPUT_KIND_BACK" => BrowserInputKind::Back,
            "BROWSER_INPUT_KIND_FORWARD" => BrowserInputKind::Forward,
            "BROWSER_INPUT_KIND_RELOAD" => BrowserInputKind::Reload,
            "BROWSER_INPUT_KIND_CLOSE" => BrowserInputKind::Close,
            _ => BrowserInputKind::Unspecified,
        };
        BrowserInputEvent {
            kind: kind as i32,
            x: self.x,
            y: self.y,
            button: self.button,
            click_count: self.click_count,
            delta_x: self.delta_x,
            delta_y: self.delta_y,
            key: self.key,
            text: self.text,
            modifiers: self.modifiers,
            command: self.command,
        }
    }
}

struct ServerContext {
    worker_id: String,
    ticket_key: ring::hmac::Key,
    browser: Arc<BrowserManager>,
    browser_tx: broadcast::Sender<BrowserStreamEvent>,
    browser_stream_coord: Arc<BrowserStreamCoordinator>,
    artifact_cache_dir: PathBuf,
    accepting: Arc<AtomicBool>,
}

impl QuicDirectServer {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        worker_id: &str,
        listen_addr: &str,
        explicit_advertise: &str,
        browser: Arc<BrowserManager>,
        browser_stream_coord: Arc<BrowserStreamCoordinator>,
        artifact_cache_dir: PathBuf,
        accepting: Arc<AtomicBool>,
        shutdown: CancellationToken,
    ) -> Result<Self> {
        ensure_crypto_provider();

        let (cert_der, key_der, cert_sha256) = generate_self_signed_cert()?;
        let mut tls_config = rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert_der], key_der)
            .context("build rustls server config")?;
        tls_config.alpn_protocols = vec![QUIC_ALPN.as_bytes().to_vec()];

        let quic_crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls_config)
            .map_err(|e| anyhow!("build quinn crypto config: {e}"))?;
        let mut server_config = quinn::ServerConfig::with_crypto(Arc::new(quic_crypto));
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(10)));
        transport.max_idle_timeout(Some(
            Duration::from_secs(60)
                .try_into()
                .map_err(|e| anyhow!("idle timeout: {e}"))?,
        ));
        // Use BBR congestion control and generous flow-control windows so cross-border / NAT UDP
        // paths with ~5-15% random packet loss do not collapse to a few KB/s under NewReno when
        // multiplexing local WebView HTTPS proxy streams or sending browser screencast frames.
        transport.congestion_controller_factory(Arc::new(quinn::congestion::BbrConfig::default()));
        transport.stream_receive_window((4 * 1024 * 1024u32).into());
        transport.receive_window((32 * 1024 * 1024u32).into());
        transport.send_window(32 * 1024 * 1024);
        // Only fresh, single-packet drag previews use DATAGRAM. Never queue a video backlog.
        transport.datagram_send_buffer_size(interaction::MAX_REGION);
        transport.max_concurrent_bidi_streams(512u32.into());
        server_config.transport_config(Arc::new(transport));

        let bind_addr: SocketAddr = listen_addr
            .parse()
            .with_context(|| format!("invalid quic listen address: {listen_addr}"))?;
        let punch_socket = crate::nat_punch::NatPunchSocket::bind(bind_addr)
            .with_context(|| format!("bind punchable QUIC UDP socket on {bind_addr}"))?;
        let endpoint = quinn::Endpoint::new_with_abstract_socket(
            quinn::EndpointConfig::default(),
            Some(server_config),
            punch_socket.clone() as Arc<dyn quinn::AsyncUdpSocket>,
            Arc::new(quinn::TokioRuntime),
        )
        .with_context(|| format!("create QUIC endpoint on {bind_addr}"))?;
        let local_addr = endpoint.local_addr().context("query QUIC local_addr")?;
        if !local_addr.ip().is_loopback() {
            punch_socket.spawn_keepalive(shutdown.clone());
        }

        let addrs = discover_advertised_addrs(local_addr, explicit_advertise);
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let (browser_tx, _) = broadcast::channel::<BrowserStreamEvent>(64);

        let ctx = Arc::new(ServerContext {
            worker_id: worker_id.to_string(),
            ticket_key: ring::hmac::Key::new(ring::hmac::HMAC_SHA256, token.as_bytes()),
            browser,
            browser_tx: browser_tx.clone(),
            browser_stream_coord,
            artifact_cache_dir,
            accepting,
        });

        let ep_accept = endpoint.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => {
                        ep_accept.close(0u32.into(), b"worker_shutdown");
                        break;
                    }
                    incoming = ep_accept.accept() => {
                        let Some(incoming) = incoming else {
                            break;
                        };
                        let ctx_conn = Arc::clone(&ctx);
                        let shut_conn = shutdown.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_connection(incoming, ctx_conn, shut_conn).await {
                                tracing::debug!("QUIC direct connection ended: {e}");
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            advertised: QuicServerAdvertised {
                local_addr,
                addrs,
                cert_sha256,
                token,
                alpn: QUIC_ALPN.to_string(),
            },
            endpoint,
            punch_socket,
            browser_tx,
        })
    }

    /// Refreshes STUN if stale, sends UDP NAT hole-punching packets toward `client_addrs`
    /// from the shared QUIC UDP socket, and returns the freshest candidate worker addresses
    /// (STUN reflexive public endpoint first, followed by advertised/LAN addresses).
    pub async fn punch_clients(&self, client_addrs: &[String]) -> Vec<String> {
        let need_refresh = self
            .punch_socket
            .reflexive_addr_age()
            .is_none_or(|age| age > Duration::from_secs(15));
        let stun_addr = if need_refresh && !self.advertised.local_addr.ip().is_loopback() {
            self.punch_socket
                .refresh_stun(Duration::from_millis(800))
                .await
        } else {
            self.punch_socket.cached_reflexive_addr()
        };

        self.punch_socket.punch_targets(client_addrs).await;

        let mut out = Vec::with_capacity(self.advertised.addrs.len() + 1);
        if let Some(reflexive) = stun_addr {
            out.push(reflexive.to_string());
        }
        for addr in &self.advertised.addrs {
            if !out.contains(addr) {
                out.push(addr.clone());
            }
        }
        out
    }

    #[cfg(test)]
    pub fn publish_browser_event(&self, ev: BrowserStreamEvent) {
        let _ = self.browser_tx.send(ev);
    }

    pub fn browser_broadcaster(&self) -> broadcast::Sender<BrowserStreamEvent> {
        self.browser_tx.clone()
    }

    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"worker_shutdown");
    }
}

fn generate_self_signed_cert() -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>, String)> {
    let cert = rcgen::generate_simple_self_signed(vec![
        "harness-worker.local".to_string(),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
    ])
    .context("generate ephemeral self-signed QUIC cert")?;
    let cert_der: CertificateDer<'static> = cert.cert.der().clone().into_owned();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        cert.key_pair.serialize_der(),
    ));
    let mut hasher = Sha256::new();
    hasher.update(cert_der.as_ref());
    let fingerprint = hex::encode(hasher.finalize());
    Ok((cert_der, key_der, fingerprint))
}

fn discover_advertised_addrs(local_addr: SocketAddr, explicit: &str) -> Vec<String> {
    let mut out = Vec::new();
    let port = local_addr.port();
    for raw in explicit.split(',') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let addr = if trimmed.contains(':') {
            trimmed.to_string()
        } else {
            format!("{trimmed}:{port}")
        };
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    if local_addr.ip().is_unspecified() {
        if let Some(lan_ip) = probe_primary_lan_ip() {
            let lan_addr = format!("{lan_ip}:{port}");
            if !out.contains(&lan_addr) {
                out.push(lan_addr);
            }
        }
        let loopback = format!("127.0.0.1:{port}");
        if !out.contains(&loopback) {
            out.push(loopback);
        }
    } else {
        let bound = local_addr.to_string();
        if !out.contains(&bound) {
            out.push(bound);
        }
    }
    out
}

fn probe_primary_lan_ip() -> Option<IpAddr> {
    // UDP connect does not send packets; it asks the OS routing table which local
    // interface would be used to reach the network.
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(ip)
}

async fn handle_connection(
    incoming: quinn::Incoming,
    ctx: Arc<ServerContext>,
    shutdown: CancellationToken,
) -> Result<()> {
    let conn = incoming.await.context("QUIC handshake failed")?;
    tracing::info!("Accepted QUIC direct connection from {}", conn.remote_address());

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                conn.close(0u32.into(), b"worker_shutdown");
                break;
            }
            bi = conn.accept_bi() => {
                let (send, recv) = match bi {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                let conn_stream = conn.clone();
                let ctx_stream = Arc::clone(&ctx);
                let shut_stream = shutdown.clone();
                tokio::spawn(async move {
                    if let Err(e) = handle_stream(conn_stream, send, recv, ctx_stream, shut_stream).await {
                        tracing::debug!("QUIC direct stream ended: {e}");
                    }
                });
            }
        }
    }
    Ok(())
}

async fn handle_stream(
    conn: quinn::Connection,
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    ctx: Arc<ServerContext>,
    shutdown: CancellationToken,
) -> Result<()> {
    let header: StreamOpenHeader = read_json_frame(&mut recv, MAX_HEADER_BYTES).await?;
    if !ctx.accepting.load(Ordering::Relaxed) {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("disabled", "QUIC direct is disabled by control plane"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }
    if !valid_ticket(
        &ctx.ticket_key,
        &ctx.worker_id,
        &header,
        crate::updater::now_unix_ms() / 1000,
    ) {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("unauthorized", "invalid direct token"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }

    match header.kind.as_str() {
        "browser" => match header.subkind.as_str() {
            "proxy" => {
                handle_browser_proxy_stream(
                    send,
                    recv,
                    header.session_id,
                    header.target_host,
                    header.target_port,
                )
                .await
            }
            "auth_export" => {
                handle_browser_auth_export_stream(send, ctx, header.session_id).await
            }
            "auth_import" => {
                handle_browser_auth_import_stream(send, recv, ctx, header.session_id).await
            }
            _ => {
                handle_browser_stream(
                    conn,
                    send,
                    recv,
                    ctx,
                    header.session_id,
                    header.supports_delta,
                    header.supports_regions,
                    header.supports_scaled_viewport,
                    shutdown,
                )
                .await
            }
        },
        "artifact" => {
            handle_artifact_stream(send, ctx, header.artifact_id, header.offset).await
        }
        "port_forward" => {
            handle_port_forward_stream(send, recv, header.target_host, header.target_port).await
        }
        "pty" => handle_pty_stream(send, recv, header.cwd, header.cols, header.rows, header.shell, shutdown).await,
        other => {
            write_json_frame(
                &mut send,
                &StreamOpenAck::err("unsupported_kind", format!("unknown stream kind: {other}")),
            )
            .await?;
            let _ = send.finish();
            Ok(())
        }
    }
}

// MARK: - Scenario 1: Live AI Browser Screencast & Takeover

#[derive(Debug, Default, Clone, Copy)]
struct QuicPathSnapshot {
    sent_packets: u64,
    lost_packets: u64,
    lost_bytes: u64,
    congestion_events: u64,
}

#[derive(Debug, Clone, Copy)]
struct QuicStatsSample {
    rtt_ms: u64,
    cwnd_bytes: u64,
    current_mtu: u16,
    interval_sent_packets: u64,
    interval_lost_packets: u64,
    interval_lost_bytes: u64,
    interval_congestion_events: u64,
    interval_loss_pct: f64,
    total_sent_packets: u64,
    total_lost_packets: u64,
    total_lost_bytes: u64,
    total_congestion_events: u64,
    total_loss_pct: f64,
}

/// Tracks per-interval and cumulative QUIC transport path statistics (RTT, cwnd, loss, retransmits).
struct QuicStatsTracker {
    prev: QuicPathSnapshot,
}

impl QuicStatsTracker {
    fn new(path: &quinn::PathStats) -> Self {
        Self::from_parts(
            path.sent_packets,
            path.lost_packets,
            path.lost_bytes,
            path.congestion_events,
        )
    }

    fn from_parts(
        sent_packets: u64,
        lost_packets: u64,
        lost_bytes: u64,
        congestion_events: u64,
    ) -> Self {
        Self {
            prev: QuicPathSnapshot {
                sent_packets,
                lost_packets,
                lost_bytes,
                congestion_events,
            },
        }
    }

    fn sample(&mut self, path: &quinn::PathStats) -> QuicStatsSample {
        self.sample_parts(
            path.rtt,
            path.cwnd,
            path.current_mtu,
            path.sent_packets,
            path.lost_packets,
            path.lost_bytes,
            path.congestion_events,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_parts(
        &mut self,
        rtt: Duration,
        cwnd_bytes: u64,
        current_mtu: u16,
        sent_packets: u64,
        lost_packets: u64,
        lost_bytes: u64,
        congestion_events: u64,
    ) -> QuicStatsSample {
        let interval_sent = sent_packets.saturating_sub(self.prev.sent_packets);
        let interval_lost = lost_packets.saturating_sub(self.prev.lost_packets);
        let interval_lost_bytes = lost_bytes.saturating_sub(self.prev.lost_bytes);
        let interval_congestion = congestion_events.saturating_sub(self.prev.congestion_events);
        self.prev = QuicPathSnapshot {
            sent_packets,
            lost_packets,
            lost_bytes,
            congestion_events,
        };
        let interval_loss_pct = if interval_sent > 0 {
            ((interval_lost as f64) * 100.0 / (interval_sent as f64)).min(100.0)
        } else {
            0.0
        };
        let total_loss_pct = if sent_packets > 0 {
            ((lost_packets as f64) * 100.0 / (sent_packets as f64)).min(100.0)
        } else {
            0.0
        };
        QuicStatsSample {
            rtt_ms: rtt.as_millis() as u64,
            cwnd_bytes,
            current_mtu,
            interval_sent_packets: interval_sent,
            interval_lost_packets: interval_lost,
            interval_lost_bytes,
            interval_congestion_events: interval_congestion,
            interval_loss_pct,
            total_sent_packets: sent_packets,
            total_lost_packets: lost_packets,
            total_lost_bytes: lost_bytes,
            total_congestion_events: congestion_events,
            total_loss_pct,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct BrowserFrameDeliveryStats {
    full_frames: u64,
    delta_frames: u64,
    unchanged_skipped: u64,
    stale_dropped: u64,
    coalesced_dropped: u64,
    bytes_sent: u64,
    raw_bytes_saved: u64,
}

impl BrowserFrameDeliveryStats {
    fn total_events(&self) -> u64 {
        self.full_frames
            + self.delta_frames
            + self.unchanged_skipped
            + self.stale_dropped
            + self.coalesced_dropped
    }
}

/// Returns `Some(age_ms)` when a frame carrying a real Unix-ms timestamp is older than
/// `STALE_FRAME_MAX_AGE_MS`. Ignores small synthetic test timestamps (`<= 1_000_000_000_000`).
fn is_frame_stale(timestamp_unix_ms: i64, now_unix_ms: i64) -> Option<u64> {
    if timestamp_unix_ms <= 1_000_000_000_000 || now_unix_ms <= timestamp_unix_ms {
        return None;
    }
    let age_ms = (now_unix_ms - timestamp_unix_ms) as u64;
    (age_ms > STALE_FRAME_MAX_AGE_MS).then_some(age_ms)
}

#[allow(clippy::too_many_arguments)]
async fn handle_browser_stream(
    conn: quinn::Connection,
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    ctx: Arc<ServerContext>,
    session_id: String,
    supports_delta: bool,
    supports_regions: bool,
    supports_scaled_viewport: bool,
    shutdown: CancellationToken,
) -> Result<()> {
    let session_id = session_id.trim().to_string();
    if session_id.is_empty() {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("invalid_request", "session_id required"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }

    let delta_enabled = supports_delta;
    let mut ack = StreamOpenAck::ok();
    if delta_enabled {
        ack.delta_enabled = Some(true);
    }
    // Bind unordered datagrams to this authenticated browser stream. Other services
    // and peers without negotiated DATAGRAM support keep the existing wire format.
    let subscription =
        (delta_enabled && supports_regions && conn.max_datagram_size().is_some_and(|n| n >= 900))
            .then(|| send.id().index() + 1);
    ack.region_subscription = subscription;
    write_json_frame(&mut send, &ack).await?;

    struct ActiveBrowserGuard {
        coord: Arc<BrowserStreamCoordinator>,
        session_id: String,
        released: AtomicBool,
    }
    impl Drop for ActiveBrowserGuard {
        fn drop(&mut self) {
            if !self.released.swap(true, Ordering::SeqCst) {
                let coord = Arc::clone(&self.coord);
                let sid = self.session_id.clone();
                tokio::spawn(async move {
                    coord.quic_leave(&sid).await;
                });
            }
        }
    }
    // Subscribe before Page.startScreencast: a static page may only produce one frame.
    let mut rx = ctx.browser_tx.subscribe();
    let mut pointer_rx = ctx.browser.subscribe_pointer();
    ctx.browser_stream_coord.quic_enter(&session_id).await;
    let active_guard = ActiveBrowserGuard {
        coord: Arc::clone(&ctx.browser_stream_coord),
        session_id: session_id.clone(),
        released: AtomicBool::new(false),
    };

    let initial_state = ctx.browser.page_state(&session_id).await;
    let mut latest_pointer = ctx.browser.latest_pointer(&session_id).await;
    send_browser_state(&mut send, &initial_state, latest_pointer.as_ref()).await?;

    // Tracks (encoded_w, encoded_h, css_viewport_w, css_viewport_h) so legacy clients
    // (!supports_scaled_viewport) that map clicks against encoded JPEG pixel size still
    // dispatch 1:1 into Chromium's CSS viewport coordinates.
    let coord_scale = Arc::new(Mutex::new((
        initial_state.viewport_width,
        initial_state.viewport_height,
        initial_state.viewport_width,
        initial_state.viewport_height,
    )));
    let coord_scale_in = Arc::clone(&coord_scale);
    let (drag_tx, mut drag_rx) = watch::channel(Drag::default());
    let browser_in = Arc::clone(&ctx.browser);
    let sid_in = session_id.clone();
    let read_task = tokio::spawn(async move {
        loop {
            let Ok((frame_type, payload)) = read_typed_frame(&mut recv, MAX_FRAME_BYTES).await
            else {
                break;
            };
            if frame_type != FRAME_JSON_OR_DATA {
                continue;
            }
            let Ok(cmd) = serde_json::from_slice::<BrowserClientCommand>(&payload) else {
                continue;
            };
            match cmd.action.as_str() {
                "set_controller" => {
                    let ctrl = match cmd.controller.as_str() {
                        "user" | "BROWSER_CONTROLLER_USER" => BrowserController::User,
                        _ => BrowserController::Ai,
                    };
                    if ctrl != BrowserController::User {
                        drag_tx.send_replace(Drag::default());
                    }
                    browser_in
                        .apply_command(BrowserCommand {
                            session_id: sid_in.clone(),
                            kind: BrowserCommandKind::SetController as i32,
                            controller: ctrl as i32,
                            streaming: false,
                            input: None,
                        })
                        .await;
                }
                "input" => {
                    if let Some(inp) = cmd.input {
                        let mut input = inp.into_proto();
                        if !supports_scaled_viewport {
                            let (enc_w, enc_h, css_w, css_h) =
                                *coord_scale_in.lock().unwrap_or_else(|e| e.into_inner());
                            if enc_w > 0.0
                                && enc_h > 0.0
                                && css_w > 0.0
                                && css_h > 0.0
                                && ((css_w - enc_w).abs() > 1.0 || (css_h - enc_h).abs() > 1.0)
                            {
                                input.x *= css_w / enc_w;
                                input.y *= css_h / enc_h;
                            }
                        }
                        if matches!(
                            input.kind(),
                            BrowserInputKind::MousePressed
                                | BrowserInputKind::MouseReleased
                                | BrowserInputKind::MouseMoved
                                | BrowserInputKind::Close
                        ) {
                            drag_tx.send_if_modified(|d| {
                                let before = d.pressed;
                                d.update(&input);
                                before != d.pressed
                            });
                        }
                        browser_in
                            .apply_command(BrowserCommand {
                                session_id: sid_in.clone(),
                                kind: BrowserCommandKind::Input as i32,
                                controller: 0,
                                streaming: false,
                                input: Some(input),
                            })
                            .await;
                    }
                }
                "close" => {
                    browser_in
                        .apply_command(BrowserCommand {
                            session_id: sid_in.clone(),
                            kind: BrowserCommandKind::ClosePage as i32,
                            controller: 0,
                            streaming: false,
                            input: None,
                        })
                        .await;
                }
                _ => {}
            }
        }
    });

    let mut read_done = read_task;
    // Quinn releases contiguous acknowledged prefixes. Count every release:
    // Notify would collapse multiple ACKs arriving in a single packet.
    let released = Arc::new(Semaphore::new(0));
    let mut in_flight: VecDeque<(u64, i64, usize, tokio::time::Instant)> = VecDeque::new();
    let mut page = initial_state;
    let mut scene = 0u64;
    let mut region_count = 0u64;
    let mut region_bytes = 0u64;
    let mut last_region = None::<tokio::time::Instant>;
    let mut region_seq = 0u64;
    let mut lossy = false;
    let mut recent_limit = None::<(usize, tokio::time::Instant)>;
    let mut refinements = 0u64;
    let mut needs_detail = false;
    let mut last_change = tokio::time::Instant::now();
    let mut last_refine_at = None::<tokio::time::Instant>;
    let mut last_pointer_sent_at = None::<tokio::time::Instant>;
    let mut last_sent = (0u64, 0i64);
    let mut slow_drag_until = None::<tokio::time::Instant>;
    let mut pending: Option<BrowserStreamEvent> = None;
    let mut stale_fallback: Option<(BrowserStreamEvent, tokio::time::Instant)> = None;
    let mut last_frame_rx_at: Option<tokio::time::Instant> = None;
    let mut dropped = 0u64;
    let mut last_report: Option<tokio::time::Instant> = None;
    let delta_encoder = delta_enabled
        .then(|| Arc::new(Mutex::new(crate::browser_delta::BrowserDeltaEncoder::new())));
    let mut quic_stats_tracker = QuicStatsTracker::new(&conn.stats().path);
    let mut delivery_stats = BrowserFrameDeliveryStats::default();
    let mut last_stats_events = 0u64;
    let mut stats_tick = tokio::time::interval(QUIC_STATS_REPORT_INTERVAL);
    stats_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    stats_tick.tick().await;

    loop {
        let mut promoted_stale: Option<BrowserStreamEvent> = None;
        let mut refine_now = false;
        let mut pointer_dirty = false;
        let allow_detail = needs_detail
            && !drag_rx.borrow().pressed
            && in_flight.is_empty()
            && pending.is_none()
            && stale_fallback.is_none();
        let refine_deadline = match last_refine_at {
            Some(at) if at > last_change => at + Duration::from_millis(35),
            _ => last_change + Duration::from_millis(140),
        };
        let resume_at = slow_drag_until.unwrap_or(last_change);

        let first = tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = &mut read_done => break,
            changed = drag_rx.changed() => {
                if changed.is_err() { break; }
                slow_drag_until = None;
                if !drag_rx.borrow().pressed { last_change = tokio::time::Instant::now(); }
                None
            }
            _ = tokio::time::sleep_until(resume_at), if slow_drag_until.is_some() && pending.is_some() => {
                slow_drag_until = None;
                None
            }
            _ = tokio::time::sleep_until(refine_deadline), if allow_detail => {
                refine_now = true;
                None
            }
            ptr = pointer_rx.recv() => {
                if let Ok(p) = ptr {
                    if p.session_id == session_id {
                        let is_motion = p.kind == "move" || p.kind == "drag";
                        let due = !is_motion
                            || last_pointer_sent_at
                                .is_none_or(|t| t.elapsed() >= Duration::from_millis(35));
                        latest_pointer = Some(p);
                        if due {
                            pointer_dirty = true;
                        }
                    }
                }
                None
            }
            _ = stats_tick.tick() => {
                let total_events = delivery_stats.total_events();
                if total_events > last_stats_events {
                    last_stats_events = total_events;
                    let sample = quic_stats_tracker.sample(&conn.stats().path);
                    lossy = sample.interval_sent_packets >= 10 && sample.interval_loss_pct >= 5.0;
                    tracing::info!(
                        session_id = %session_id,
                        delta_enabled,
                        rtt_ms = sample.rtt_ms,
                        cwnd_bytes = sample.cwnd_bytes,
                        current_mtu = sample.current_mtu,
                        interval_sent_packets = sample.interval_sent_packets,
                        interval_lost_packets = sample.interval_lost_packets,
                        interval_lost_bytes = sample.interval_lost_bytes,
                        interval_congestion_events = sample.interval_congestion_events,
                        interval_loss_pct = sample.interval_loss_pct,
                        total_sent_packets = sample.total_sent_packets,
                        total_lost_packets = sample.total_lost_packets,
                        total_lost_bytes = sample.total_lost_bytes,
                        total_congestion_events = sample.total_congestion_events,
                        total_loss_pct = sample.total_loss_pct,
                        full_frames = delivery_stats.full_frames,
                        delta_frames = delivery_stats.delta_frames,
                        unchanged_skipped = delivery_stats.unchanged_skipped,
                        stale_dropped = delivery_stats.stale_dropped,
                        coalesced_dropped = delivery_stats.coalesced_dropped,
                        bytes_sent = delivery_stats.bytes_sent,
                        raw_bytes_saved = delivery_stats.raw_bytes_saved,
                        regions_enabled = subscription.is_some(), region_count, region_bytes, refinements,
                        "browser_quic_stats"
                    );
                }
                None
            }
            _ = async {
                if let Some((_, deadline)) = stale_fallback {
                    tokio::time::sleep_until(deadline).await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if stale_fallback.is_some() && in_flight.is_empty() => {
                promoted_stale = stale_fallback.take().map(|(frame, _)| frame);
                None
            }
            permit = released.acquire(), if !in_flight.is_empty() => {
                let Ok(permit) = permit else { break; };
                permit.forget();
                if let Some((seq, captured_at_ms, size, started)) = in_flight.pop_front() {
                    let elapsed = tokio::time::Instant::now().duration_since(started);
                    if let Some(limit) = Budget::slow_release(size, elapsed) {
                        recent_limit = Some((limit, tokio::time::Instant::now()));
                    }
                    if (dropped > 0 || elapsed >= Duration::from_millis(250))
                        && last_report.is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
                    {
                        let path = conn.stats().path;
                        let total_loss_pct = if path.sent_packets > 0 {
                            ((path.lost_packets as f64) * 100.0 / (path.sent_packets as f64)).min(100.0)
                        } else {
                            0.0
                        };
                        tracing::info!(
                            session_id = %session_id, frame_seq = seq, jpeg_bytes = size,
                            captured_at_ms, transport_hold_ms = elapsed.as_millis() as u64,
                            skipped_frames = dropped,
                            stale_dropped = delivery_stats.stale_dropped,
                            rtt_ms = path.rtt.as_millis() as u64,
                            cwnd_bytes = path.cwnd,
                            total_lost_packets = path.lost_packets,
                            total_lost_bytes = path.lost_bytes,
                            total_loss_pct,
                            "browser_stream_coalesced"
                        );
                        dropped = 0;
                        last_report = Some(tokio::time::Instant::now());
                    }
                }
                None
            }
            ev = rx.recv() => match ev {
                Ok(ev) => Some(ev),
                Err(broadcast::error::RecvError::Lagged(_)) => None,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        };

        // Drain the broadcast backlog too, including updates received during a
        // flow-controlled write. State changes don't wait for the next JPEG.
        let mut latest_state = None;
        let mut absorb = |mut event: BrowserStreamEvent| {
            if event.session_id != session_id {
                return;
            }
            if let Some(state) = event.state.take() {
                let active = state.active;
                if interaction::scene_changed(&page, &state) || !active {
                    scene = 0;
                    region_seq = 0;
                    last_region = None;
                    needs_detail = false;
                    slow_drag_until = None;
                    pending = None;
                    stale_fallback = None;
                    if let Some(enc) = &delta_encoder {
                        enc.lock().unwrap_or_else(|e| e.into_inner()).reset();
                    }
                }
                page = state;
                latest_state = Some(page.clone());
                if !active {
                    return;
                }
            }
            if event.jpeg_frame.is_empty() {
                return;
            }
            last_frame_rx_at = Some(tokio::time::Instant::now());
            if pending
                .as_ref()
                .is_some_and(|old| old.frame_seq >= event.frame_seq)
            {
                return;
            }
            if let Some((stale_ev, _)) = stale_fallback.as_ref() {
                if event.frame_seq > stale_ev.frame_seq {
                    stale_fallback = None;
                    delivery_stats.stale_dropped += 1;
                }
            }
            if pending.replace(event).is_some() {
                dropped += 1;
                delivery_stats.coalesced_dropped += 1;
            }
        };
        if let Some(event) = first {
            absorb(event);
        }
        loop {
            match rx.try_recv() {
                Ok(event) => absorb(event),
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        loop {
            match pointer_rx.try_recv() {
                Ok(p) if p.session_id == session_id => {
                    let is_motion = p.kind == "move" || p.kind == "drag";
                    if !is_motion
                        || last_pointer_sent_at
                            .is_none_or(|t| t.elapsed() >= Duration::from_millis(35))
                    {
                        pointer_dirty = true;
                    }
                    latest_pointer = Some(p);
                }
                Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        if let Some(state) = latest_state {
            if state.viewport_width > 0.0 && state.viewport_height > 0.0 {
                let mut g = coord_scale.lock().unwrap_or_else(|e| e.into_inner());
                g.2 = state.viewport_width;
                g.3 = state.viewport_height;
            }
            last_pointer_sent_at = Some(tokio::time::Instant::now());
            if send_browser_state(&mut send, &state, latest_pointer.as_ref())
                .await
                .is_err()
            {
                break;
            }
        } else if pointer_dirty && page.active {
            last_pointer_sent_at = Some(tokio::time::Instant::now());
            if send_browser_state(&mut send, &page, latest_pointer.as_ref())
                .await
                .is_err()
            {
                break;
            }
        }
        let drag = *drag_rx.borrow();
        let dragging = drag.pressed && page.controller == BrowserController::User as i32;
        let path = conn.stats().path;
        let budget = Budget::new(
            path.rtt,
            path.cwnd,
            lossy,
            interaction::interactive(&page),
            dragging,
        );
        // This path runs even while an earlier reliable full frame is still in flight.
        // It never mutates the reference used for reliable JPEG differences.
        if let (Some(id), Some(frame), Some(limit)) =
            (subscription, &pending, conn.max_datagram_size())
        {
            if dragging
                && scene != 0
                && frame.frame_seq > region_seq
                && last_region.is_none_or(|t| t.elapsed() >= Duration::from_millis(45))
            {
                last_region = Some(tokio::time::Instant::now());
                let raw = frame.jpeg_frame.clone();
                let viewport = (frame.frame_width, frame.frame_height);
                let seq = frame.frame_seq;
                let ts = frame.timestamp_unix_ms;
                let packet = tokio::task::spawn_blocking(move || {
                    interaction::region_packet(&raw, viewport, drag, id, scene, seq, ts, limit)
                })
                .await;
                if let Ok(Some(data)) = packet {
                    let len = data.len();
                    if conn.send_datagram(data.into()).is_ok() {
                        region_seq = seq;
                        region_count += 1;
                        region_bytes += len as u64;
                    }
                }
            }
        }
        if slow_drag_until.is_some_and(|t| t <= tokio::time::Instant::now()) || !dragging {
            slow_drag_until = None;
        }
        let outstanding = in_flight.iter().map(|x| x.2).sum();
        let can_send = if delta_enabled {
            budget.can_send(
                in_flight.len(),
                outstanding,
                in_flight.iter().map(|x| x.2).max().unwrap_or_default(),
            )
        } else {
            in_flight.is_empty()
        };
        if can_send && (slow_drag_until.is_none() || promoted_stale.is_some()) {
            let frame_to_send = if let Some(frame) = pending.take() {
                let now_ms = crate::updater::now_unix_ms();
                let stream_is_active =
                    last_frame_rx_at.is_some_and(|at| at.elapsed() < ACTIVE_STREAM_WINDOW);
                if is_frame_stale(frame.timestamp_unix_ms, now_ms).is_some() && stream_is_active {
                    if stale_fallback
                        .replace((frame, tokio::time::Instant::now() + STALE_FALLBACK_DELAY))
                        .is_some()
                    {
                        delivery_stats.stale_dropped += 1;
                    }
                    None
                } else {
                    if stale_fallback.take().is_some() {
                        delivery_stats.stale_dropped += 1;
                    }
                    Some(frame)
                }
            } else {
                promoted_stale
            };

            let refine =
                refine_now && needs_detail && frame_to_send.is_none() && stale_fallback.is_none();
            let frame_to_send = frame_to_send.or_else(|| {
                refine.then(|| BrowserStreamEvent {
                    frame_seq: last_sent.0,
                    timestamp_unix_ms: last_sent.1,
                    ..Default::default()
                })
            });
            if let Some(frame) = frame_to_send {
                let seq = frame.frame_seq;
                let ts = frame.timestamp_unix_ms;
                if let Some(encoder) = &delta_encoder {
                    use crate::browser_delta::EncodedBrowserFrame;
                    let limit = budget.frame_limit(
                        outstanding,
                        recent_limit
                            .filter(|(_, at)| at.elapsed() < Duration::from_secs(5))
                            .map(|(limit, _)| limit),
                    );
                    let enc = Arc::clone(encoder);
                    let (w, h) = (frame.frame_width as u32, frame.frame_height as u32);
                    let raw = frame.jpeg_frame;
                    let confirm_region = region_seq > last_sent.0 && seq >= region_seq;
                    let result = tokio::task::spawn_blocking(move || {
                        let mut enc = enc.lock().unwrap_or_else(|e| e.into_inner());
                        let encoded = if refine {
                            enc.next_refinement(limit.clamp(8192, 24_576))
                                .unwrap_or(EncodedBrowserFrame::Unchanged)
                        } else {
                            match enc.encode_budgeted(raw, w, h, limit) {
                                EncodedBrowserFrame::Unchanged if confirm_region => enc
                                    .confirm_unchanged()
                                    .unwrap_or(EncodedBrowserFrame::Unchanged),
                                encoded => encoded,
                            }
                        };
                        (encoded, enc.needs_refinement())
                    })
                    .await;
                    let Ok((encoded, more)) = result else {
                        break;
                    };
                    needs_detail = more;
                    let (fw, fh, x, y, rw, rh, flags, jpeg) = match encoded {
                        EncodedBrowserFrame::Unchanged => {
                            delivery_stats.unchanged_skipped += 1;
                            continue;
                        }
                        EncodedBrowserFrame::Keyframe {
                            full_width,
                            full_height,
                            jpeg,
                        } => {
                            delivery_stats.full_frames += 1;
                            let mut flags = DELTA_FLAG_KEYFRAME;
                            if scene == 0 && subscription.is_some() {
                                scene = seq;
                                flags |= interaction::SCENE_START;
                            }
                            (
                                full_width,
                                full_height,
                                0,
                                0,
                                full_width,
                                full_height,
                                flags,
                                jpeg,
                            )
                        }
                        EncodedBrowserFrame::Patch {
                            full_width,
                            full_height,
                            x,
                            y,
                            w,
                            h,
                            jpeg,
                            raw_full_bytes,
                        } => {
                            delivery_stats.delta_frames += 1;
                            delivery_stats.raw_bytes_saved +=
                                raw_full_bytes.saturating_sub(jpeg.len()) as u64;
                            (full_width, full_height, x, y, w, h, 0, jpeg)
                        }
                    };
                    if fw > 0 && fh > 0 {
                        let mut g = coord_scale.lock().unwrap_or_else(|e| e.into_inner());
                        g.0 = f64::from(fw);
                        g.1 = f64::from(fh);
                        if page.viewport_width > 0.0 && page.viewport_height > 0.0 {
                            g.2 = page.viewport_width;
                            g.3 = page.viewport_height;
                        }
                    }
                    if refine {
                        refinements += 1;
                        last_refine_at = Some(tokio::time::Instant::now());
                    } else {
                        last_change = tokio::time::Instant::now();
                        last_refine_at = None;
                        last_sent = (seq, ts);
                    }
                    let size = jpeg.len();
                    delivery_stats.bytes_sent += size as u64;
                    in_flight.push_back((seq, ts, size, tokio::time::Instant::now()));
                    // Brief pacing only on genuinely lossy high-RTT links so reliable Q78 delta
                    // patches continue updating slider tracks smoothly during normal NAT drags.
                    if dragging
                        && subscription.is_some()
                        && lossy
                        && path.rtt >= Duration::from_millis(180)
                    {
                        slow_drag_until =
                            Some(tokio::time::Instant::now() + Duration::from_millis(75));
                    }
                    // Refinements share a sequence with their original frame. Omit
                    // timestamps so idle-time upgrades don't distort latency metrics.
                    if send_browser_delta_frame(
                        &mut send,
                        seq,
                        if refine { 0 } else { ts },
                        fw,
                        fh,
                        x,
                        y,
                        rw,
                        rh,
                        flags,
                        jpeg,
                        Arc::clone(&released),
                    )
                    .await
                    .is_err()
                    {
                        break;
                    }
                } else {
                    let size = frame.jpeg_frame.len();
                    delivery_stats.full_frames += 1;
                    delivery_stats.bytes_sent += size as u64;
                    in_flight.push_back((seq, ts, size, tokio::time::Instant::now()));
                    if send_browser_jpeg(&mut send, frame, Arc::clone(&released))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    }

    let final_sample = quic_stats_tracker.sample(&conn.stats().path);
    tracing::info!(
        session_id = %session_id,
        delta_enabled,
        rtt_ms = final_sample.rtt_ms,
        cwnd_bytes = final_sample.cwnd_bytes,
        current_mtu = final_sample.current_mtu,
        total_sent_packets = final_sample.total_sent_packets,
        total_lost_packets = final_sample.total_lost_packets,
        total_lost_bytes = final_sample.total_lost_bytes,
        total_congestion_events = final_sample.total_congestion_events,
        total_loss_pct = final_sample.total_loss_pct,
        full_frames = delivery_stats.full_frames,
        delta_frames = delivery_stats.delta_frames,
        unchanged_skipped = delivery_stats.unchanged_skipped,
        stale_dropped = delivery_stats.stale_dropped,
        coalesced_dropped = delivery_stats.coalesced_dropped,
        bytes_sent = delivery_stats.bytes_sent,
        raw_bytes_saved = delivery_stats.raw_bytes_saved,
        regions_enabled = subscription.is_some(), region_count, region_bytes, refinements,
        "browser_quic_stats_final"
    );

    read_done.abort();
    if !active_guard.released.swap(true, Ordering::SeqCst) {
        ctx.browser_stream_coord.quic_leave(&session_id).await;
    }
    let _ = send.finish();
    Ok(())
}

async fn send_browser_state(
    send: &mut quinn::SendStream,
    st: &BrowserPageState,
    ptr: Option<&BrowserPointerEvent>,
) -> Result<()> {
    let wire = BrowserStateWire::from(st).with_pointer(ptr);
    let json = serde_json::to_vec(&wire)?;
    write_typed_frame(send, FRAME_JSON_OR_DATA, &json).await
}

// Quinn retains the Bytes backing a write_chunk until it releases the last
// unacknowledged segment. Tie the slot to that storage, not the write future.
// No change to the wire format or the connection-wide window for other streams.
struct InFlightJpeg {
    data: Vec<u8>,
    released: Arc<Semaphore>,
}

impl Drop for InFlightJpeg {
    fn drop(&mut self) {
        self.released.add_permits(1);
    }
}

impl AsRef<[u8]> for InFlightJpeg {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}

async fn send_browser_jpeg(
    send: &mut quinn::SendStream,
    frame: BrowserStreamEvent,
    released: Arc<Semaphore>,
) -> Result<()> {
    let len = u32::try_from(16 + frame.jpeg_frame.len()).context("browser frame too large")?;
    let mut header = [0u8; 21];
    header[0] = FRAME_BROWSER_JPEG_OR_PTY_RESIZE;
    header[1..5].copy_from_slice(&len.to_be_bytes());
    header[5..13].copy_from_slice(&frame.frame_seq.to_be_bytes());
    header[13..17].copy_from_slice(&(frame.frame_width as u32).to_be_bytes());
    header[17..21].copy_from_slice(&(frame.frame_height as u32).to_be_bytes());
    send.write_all(&header).await?;
    send.write_chunk(bytes::Bytes::from_owner(InFlightJpeg {
        data: frame.jpeg_frame,
        released,
    }))
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn send_browser_delta_frame(
    send: &mut quinn::SendStream,
    frame_seq: u64,
    timestamp_unix_ms: i64,
    full_width: u32,
    full_height: u32,
    rect_x: u32,
    rect_y: u32,
    rect_w: u32,
    rect_h: u32,
    flags: u8,
    jpeg: Vec<u8>,
    released: Arc<Semaphore>,
) -> Result<()> {
    let len = u32::try_from(41 + jpeg.len()).context("browser delta frame too large")?;
    let ts_u64 = u64::try_from(timestamp_unix_ms).unwrap_or(0);
    let mut header = [0u8; 46];
    header[0] = FRAME_BROWSER_DELTA_JPEG;
    header[1..5].copy_from_slice(&len.to_be_bytes());
    header[5..13].copy_from_slice(&frame_seq.to_be_bytes());
    header[13..21].copy_from_slice(&ts_u64.to_be_bytes());
    header[21..25].copy_from_slice(&full_width.to_be_bytes());
    header[25..29].copy_from_slice(&full_height.to_be_bytes());
    header[29..33].copy_from_slice(&rect_x.to_be_bytes());
    header[33..37].copy_from_slice(&rect_y.to_be_bytes());
    header[37..41].copy_from_slice(&rect_w.to_be_bytes());
    header[41..45].copy_from_slice(&rect_h.to_be_bytes());
    header[45] = flags;
    send.write_all(&header).await?;
    send.write_chunk(bytes::Bytes::from_owner(InFlightJpeg {
        data: jpeg,
        released,
    }))
    .await?;
    Ok(())
}

// MARK: - Scenario 2: Direct Artifact Pull (Zero-Hop + Offset Resume)

async fn handle_artifact_stream(
    mut send: quinn::SendStream,
    ctx: Arc<ServerContext>,
    artifact_id: String,
    offset: u64,
) -> Result<()> {
    let artifact_id = artifact_id.trim();
    if artifact_id.is_empty()
        || !artifact_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        write_json_frame(&mut send, &StreamOpenAck::err("invalid_id", "invalid artifact_id"))
            .await?;
        let _ = send.finish();
        return Ok(());
    }

    let path = ctx.artifact_cache_dir.join(artifact_id);
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => {
            write_json_frame(
                &mut send,
                &StreamOpenAck::err("not_found", "artifact not cached on this worker"),
            )
            .await?;
            let _ = send.finish();
            return Ok(());
        }
    };

    let meta = file.metadata().await.context("stat cached artifact")?;
    let total_size = meta.len();
    let effective_offset = offset.min(total_size);
    if effective_offset > 0 {
        file.seek(std::io::SeekFrom::Start(effective_offset))
            .await
            .context("seek cached artifact")?;
    }

    let mut ack = StreamOpenAck::ok();
    ack.total_size = Some(total_size);
    ack.offset = Some(effective_offset);
    write_json_frame(&mut send, &ack).await?;

    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).await.context("read cached artifact")?;
        if n == 0 {
            break;
        }
        send.write_all(&buf[..n]).await.context("write artifact chunk")?;
    }
    let _ = send.finish();
    Ok(())
}

// MARK: - Scenario 3A: Remote Dev Server TCP Port Forwarding

async fn handle_port_forward_stream(
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    target_host: String,
    target_port: u16,
) -> Result<()> {
    if target_port == 0 {
        write_json_frame(&mut send, &StreamOpenAck::err("invalid_port", "target_port must be > 0"))
            .await?;
        let _ = send.finish();
        return Ok(());
    }
    let host = if target_host.trim().is_empty() {
        "127.0.0.1"
    } else {
        target_host.trim()
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("forbidden_host", "only loopback hosts are allowed for port forwarding"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }

    let tcp = match TcpStream::connect((host, target_port)).await {
        Ok(s) => s,
        Err(e) => {
            write_json_frame(
                &mut send,
                &StreamOpenAck::err("connect_failed", format!("cannot connect to {host}:{target_port}: {e}")),
            )
            .await?;
            let _ = send.finish();
            return Ok(());
        }
    };
    let _ = tcp.set_nodelay(true);
    write_json_frame(&mut send, &StreamOpenAck::ok()).await?;

    let (mut tcp_read, mut tcp_write) = tcp.into_split();
    let quic_to_tcp = async {
        let _ = tokio::io::copy(&mut recv, &mut tcp_write).await;
        let _ = tcp_write.shutdown().await;
    };
    let tcp_to_quic = async {
        let _ = tokio::io::copy(&mut tcp_read, &mut send).await;
        let _ = send.finish();
    };
    let _ = tokio::join!(quic_to_tcp, tcp_to_quic);
    Ok(())
}

// MARK: - Scenario 1B: Worker-Egress Forward Proxy & Auth State Sync for Local Verification WebView

const MAX_AUTH_BUNDLE_BYTES: usize = 4 * 1024 * 1024;
const PROXY_DNS_CACHE_TTL: Duration = Duration::from_secs(60);
const PROXY_DNS_CACHE_MAX_ENTRIES: usize = 512;
const PROXY_HALF_CLOSE_IDLE_TIMEOUT: Duration = Duration::from_secs(15);

type DnsCacheMap = HashMap<(String, u16), (std::time::Instant, Vec<SocketAddr>)>;
static PROXY_DNS_CACHE: OnceLock<Mutex<DnsCacheMap>> = OnceLock::new();

async fn resolve_proxy_host_cached(host: &str, port: u16) -> Result<Vec<SocketAddr>, (&'static str, String)> {
    let cache = PROXY_DNS_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (host.to_string(), port);
    if let Ok(guard) = cache.lock() {
        if let Some((ts, addrs)) = guard.get(&key) {
            if ts.elapsed() < PROXY_DNS_CACHE_TTL && !addrs.is_empty() {
                return Ok(addrs.clone());
            }
        }
    }

    let resolved: Vec<SocketAddr> = match tokio::time::timeout(
        Duration::from_secs(6),
        tokio::net::lookup_host((host, port)),
    )
    .await
    {
        Ok(Ok(addrs)) => addrs.collect(),
        Ok(Err(e)) => return Err(("dns_failed", format!("cannot resolve {host}: {e}"))),
        Err(_) => return Err(("dns_timeout", format!("DNS lookup timed out for {host}"))),
    };

    if !resolved.is_empty() {
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= PROXY_DNS_CACHE_MAX_ENTRIES {
                guard.retain(|_, (ts, _)| ts.elapsed() < PROXY_DNS_CACHE_TTL);
                if guard.len() >= PROXY_DNS_CACHE_MAX_ENTRIES {
                    guard.clear();
                }
            }
            guard.insert(key, (std::time::Instant::now(), resolved.clone()));
        }
    }
    Ok(resolved)
}

/// Connects to candidate addresses using Happy-Eyeballs staggering (IPv4 preferred ahead of IPv6
/// so cloud VMs without routed IPv6 egress never stall 10s on blackholed `AAAA` records).
async fn connect_proxy_tcp_happy_eyeballs(addrs: &[SocketAddr]) -> std::io::Result<TcpStream> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "no candidate addresses",
        ));
    }
    if addrs.len() == 1 {
        return match tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(addrs[0])).await {
            Ok(res) => res,
            Err(_) => Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "TCP connect timeout",
            )),
        };
    }

    let mut ordered = addrs.to_vec();
    ordered.sort_by_key(|a| if a.is_ipv4() { 0u8 } else { 1u8 });

    let mut set = tokio::task::JoinSet::new();
    for (idx, addr) in ordered.into_iter().take(6).enumerate() {
        set.spawn(async move {
            if idx > 0 {
                tokio::time::sleep(Duration::from_millis(220 * idx as u64)).await;
            }
            match tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(addr)).await {
                Ok(res) => res,
                Err(_) => Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "TCP connect timeout",
                )),
            }
        });
    }

    let mut last_err: Option<std::io::Error> = None;
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(stream)) => {
                set.abort_all();
                return Ok(stream);
            }
            Ok(Err(e)) => last_err = Some(e),
            Err(_) => {}
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::TimedOut, "no reachable address")
    }))
}

async fn relay_stream_with_half_close_idle<R, W>(
    mut reader: R,
    mut writer: W,
    peer_half_closed: Arc<AtomicBool>,
    peer_closed_notify: Arc<tokio::sync::Notify>,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let read_res = if peer_half_closed.load(Ordering::Relaxed) {
            match tokio::time::timeout(PROXY_HALF_CLOSE_IDLE_TIMEOUT, reader.read(&mut buf)).await {
                Ok(res) => res,
                Err(_) => break,
            }
        } else {
            tokio::select! {
                res = reader.read(&mut buf) => res,
                _ = peer_closed_notify.notified() => {
                    match tokio::time::timeout(PROXY_HALF_CLOSE_IDLE_TIMEOUT, reader.read(&mut buf)).await {
                        Ok(res) => res,
                        Err(_) => break,
                    }
                }
            }
        };
        match read_res {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if writer.write_all(&buf[..n]).await.is_err() {
                    break;
                }
            }
        }
    }
    peer_half_closed.store(true, Ordering::Relaxed);
    peer_closed_notify.notify_waiters();
}

async fn handle_browser_proxy_stream(
    send: quinn::SendStream,
    recv: quinn::RecvStream,
    session_id: String,
    target_host: String,
    target_port: u16,
) -> Result<()> {
    handle_browser_proxy_stream_inner(send, recv, session_id, target_host, target_port, false).await
}

async fn handle_browser_proxy_stream_inner(
    mut send: quinn::SendStream,
    recv: quinn::RecvStream,
    session_id: String,
    target_host: String,
    target_port: u16,
    allow_loopback_for_test: bool,
) -> Result<()> {
    if session_id.trim().is_empty() {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("invalid_request", "session_id required"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }
    let clean_host = if allow_loopback_for_test && target_host.trim() == "127.0.0.1" && target_port > 0 {
        "127.0.0.1".to_string()
    } else {
        match validate_browser_proxy_host(&target_host, target_port) {
            Ok(h) => h,
            Err(msg) => {
                write_json_frame(&mut send, &StreamOpenAck::err("forbidden_host", msg)).await?;
                let _ = send.finish();
                return Ok(());
            }
        }
    };

    let resolved = match resolve_proxy_host_cached(&clean_host, target_port).await {
        Ok(addrs) => addrs,
        Err((code, msg)) => {
            write_json_frame(&mut send, &StreamOpenAck::err(code, msg)).await?;
            let _ = send.finish();
            return Ok(());
        }
    };

    let allowed_addrs: Vec<SocketAddr> = resolved
        .into_iter()
        .filter(|a| {
            (allow_loopback_for_test && a.ip().is_loopback()) || is_allowed_browser_proxy_ip(a.ip())
        })
        .collect();
    if allowed_addrs.is_empty() {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err(
                "forbidden_host",
                format!("{clean_host} resolved exclusively to loopback or blocked addresses"),
            ),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }

    let tcp = match connect_proxy_tcp_happy_eyeballs(&allowed_addrs).await {
        Ok(s) => s,
        Err(e) => {
            write_json_frame(
                &mut send,
                &StreamOpenAck::err(
                    "connect_failed",
                    format!("cannot connect to {clean_host}:{target_port}: {e}"),
                ),
            )
            .await?;
            let _ = send.finish();
            return Ok(());
        }
    };
    let _ = tcp.set_nodelay(true);
    write_json_frame(&mut send, &StreamOpenAck::ok()).await?;

    let (tcp_read, mut tcp_write) = tcp.into_split();
    let half_closed = Arc::new(AtomicBool::new(false));
    let half_notify = Arc::new(tokio::sync::Notify::new());

    let hc1 = Arc::clone(&half_closed);
    let hn1 = Arc::clone(&half_notify);
    let quic_to_tcp = async move {
        relay_stream_with_half_close_idle(recv, &mut tcp_write, hc1, hn1).await;
        let _ = tcp_write.shutdown().await;
    };
    let tcp_to_quic = async move {
        relay_stream_with_half_close_idle(tcp_read, &mut send, half_closed, half_notify).await;
        let _ = send.finish();
    };
    let _ = tokio::join!(quic_to_tcp, tcp_to_quic);
    Ok(())
}

async fn handle_browser_auth_export_stream(
    mut send: quinn::SendStream,
    ctx: Arc<ServerContext>,
    session_id: String,
) -> Result<()> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("invalid_request", "session_id required"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }
    match ctx.browser.export_auth_state(session_id).await {
        Ok(bundle) => {
            write_json_frame(&mut send, &StreamOpenAck::ok()).await?;
            write_json_frame(&mut send, &bundle).await?;
        }
        Err(e) => {
            write_json_frame(&mut send, &StreamOpenAck::err("export_failed", e.to_string()))
                .await?;
        }
    }
    let _ = send.finish();
    Ok(())
}

async fn handle_browser_auth_import_stream(
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    ctx: Arc<ServerContext>,
    session_id: String,
) -> Result<()> {
    let session_id = session_id.trim().to_string();
    if session_id.is_empty() {
        write_json_frame(
            &mut send,
            &StreamOpenAck::err("invalid_request", "session_id required"),
        )
        .await?;
        let _ = send.finish();
        return Ok(());
    }
    write_json_frame(&mut send, &StreamOpenAck::ok()).await?;
    let bundle: BrowserAuthBundle =
        read_json_frame(&mut recv, MAX_AUTH_BUNDLE_BYTES).await?;
    match ctx.browser.import_auth_state(&session_id, bundle).await {
        Ok(st) => {
            let wire = BrowserStateWire::from(&st);
            write_json_frame(&mut send, &wire).await?;
        }
        Err(e) => {
            write_json_frame(&mut send, &StreamOpenAck::err("import_failed", e.to_string()))
                .await?;
        }
    }
    let _ = send.finish();
    Ok(())
}

// MARK: - Scenario 3B: Interactive PTY Terminal over QUIC Stream

#[cfg(unix)]
async fn handle_pty_stream(
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    cwd: String,
    cols: u16,
    rows: u16,
    shell: String,
    shutdown: CancellationToken,
) -> Result<()> {
    use std::os::fd::{FromRawFd, RawFd};

    let cols = if cols == 0 { 100 } else { cols.clamp(20, 400) };
    let rows = if rows == 0 { 30 } else { rows.clamp(5, 200) };
    let shell_path = resolve_shell(&shell);
    let work_dir = resolve_cwd(&cwd);

    let (master_fd, slave_fd) = open_unix_pty(cols, rows)?;

    let mut cmd = tokio::process::Command::new(&shell_path);
    cmd.arg("-l");
    cmd.current_dir(&work_dir);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    // SAFETY: slave_fd is a valid PTY slave descriptor returned by openpty.
    let (stdin_file, stdout_file, stderr_file) = unsafe {
        let dup_out = libc::dup(slave_fd);
        let dup_err = libc::dup(slave_fd);
        if dup_out < 0 || dup_err < 0 {
            if dup_out >= 0 {
                libc::close(dup_out);
            }
            if dup_err >= 0 {
                libc::close(dup_err);
            }
            libc::close(master_fd);
            libc::close(slave_fd);
            return Err(anyhow!("dup PTY slave fd failed"));
        }
        (
            std::fs::File::from_raw_fd(slave_fd),
            std::fs::File::from_raw_fd(dup_out),
            std::fs::File::from_raw_fd(dup_err),
        )
    };
    cmd.stdin(std::process::Stdio::from(stdin_file));
    cmd.stdout(std::process::Stdio::from(stdout_file));
    cmd.stderr(std::process::Stdio::from(stderr_file));

    // SAFETY: pre_exec runs in the forked child before exec; setsid + TIOCSCTTY only call async-signal-safe syscalls.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let _ = libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            unsafe {
                libc::close(master_fd);
            }
            write_json_frame(
                &mut send,
                &StreamOpenAck::err("pty_spawn_failed", format!("failed to spawn {shell_path}: {e}")),
            )
            .await?;
            let _ = send.finish();
            return Ok(());
        }
    };

    let child_pgid = child.id().map(|pid| pid as libc::pid_t);

    let mut ack = StreamOpenAck::ok();
    ack.shell = Some(shell_path);
    ack.cwd = Some(work_dir.display().to_string());
    write_json_frame(&mut send, &ack).await?;

    // Duplicate master_fd so blocking reader and writer threads own independent descriptors.
    let write_fd: RawFd = unsafe { libc::dup(master_fd) };
    if write_fd < 0 {
        unsafe {
            libc::close(master_fd);
            if let Some(pgid) = child_pgid {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(anyhow!("dup PTY master fd failed"));
    }

    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let reader_handle = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut reader = unsafe { std::fs::File::from_raw_fd(master_fd) };
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out_tx.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let (in_tx, mut in_rx) = tokio::sync::mpsc::channel::<PtyControlMsg>(64);
    let writer_handle = tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let mut writer = unsafe { std::fs::File::from_raw_fd(write_fd) };
        while let Some(msg) = in_rx.blocking_recv() {
            match msg {
                PtyControlMsg::Data(bytes) => {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                    let _ = writer.flush();
                }
                PtyControlMsg::Resize { cols, rows } => {
                    let ws = libc::winsize {
                        ws_row: rows,
                        ws_col: cols,
                        ws_xpixel: 0,
                        ws_ypixel: 0,
                    };
                    unsafe {
                        let _ = libc::ioctl(write_fd, libc::TIOCSWINSZ as _, &ws);
                    }
                }
            }
        }
    });

    let recv_task = tokio::spawn(async move {
        loop {
            let Ok((frame_type, payload)) = read_typed_frame(&mut recv, MAX_FRAME_BYTES).await else {
                break;
            };
            match frame_type {
                FRAME_JSON_OR_DATA => {
                    if in_tx.send(PtyControlMsg::Data(payload)).await.is_err() {
                        break;
                    }
                }
                FRAME_BROWSER_JPEG_OR_PTY_RESIZE if payload.len() >= 4 => {
                    let c = u16::from_be_bytes([payload[0], payload[1]]).clamp(20, 400);
                    let r = u16::from_be_bytes([payload[2], payload[3]]).clamp(5, 200);
                    let _ = in_tx.send(PtyControlMsg::Resize { cols: c, rows: r }).await;
                }
                _ => {}
            }
        }
    });

    let mut recv_done = recv_task;
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = &mut recv_done => break,
            chunk = out_rx.recv() => {
                match chunk {
                    Some(bytes) => {
                        if write_typed_frame(&mut send, FRAME_JSON_OR_DATA, &bytes).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }

    recv_done.abort();
    let exit_code = match child.try_wait() {
        Ok(Some(status)) => status.code().unwrap_or(0),
        _ => {
            if let Some(pgid) = child_pgid {
                unsafe {
                    libc::kill(-pgid, libc::SIGKILL);
                }
            }
            let _ = child.kill().await;
            child
                .wait()
                .await
                .ok()
                .and_then(|s| s.code())
                .unwrap_or(-1)
        }
    };
    let exit_json = serde_json::to_vec(&serde_json::json!({ "exit_code": exit_code }))
        .unwrap_or_default();
    let _ = write_typed_frame(&mut send, FRAME_PTY_EXIT, &exit_json).await;
    let _ = send.finish();
    let _ = reader_handle.await;
    let _ = writer_handle.await;
    Ok(())
}

#[cfg(not(unix))]
async fn handle_pty_stream(
    mut send: quinn::SendStream,
    _recv: quinn::RecvStream,
    _cwd: String,
    _cols: u16,
    _rows: u16,
    _shell: String,
    _shutdown: CancellationToken,
) -> Result<()> {
    write_json_frame(
        &mut send,
        &StreamOpenAck::err("unsupported_os", "PTY over QUIC is currently supported on Unix workers"),
    )
    .await?;
    let _ = send.finish();
    Ok(())
}

#[cfg(unix)]
pub(crate) enum PtyControlMsg {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

#[cfg(unix)]
pub(crate) fn open_unix_pty(cols: u16, rows: u16) -> Result<(std::os::fd::RawFd, std::os::fd::RawFd)> {
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    let mut ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    };
    if rc != 0 || master < 0 || slave < 0 {
        return Err(anyhow!("openpty failed: {}", std::io::Error::last_os_error()));
    }
    Ok((master, slave))
}

fn is_allowed_shell(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || !trimmed.starts_with('/') || !Path::new(trimmed).is_file() {
        return false;
    }
    let mut allowed: Vec<String> = vec![
        "/bin/sh",
        "/bin/bash",
        "/bin/zsh",
        "/usr/bin/zsh",
        "/usr/bin/bash",
        "/opt/homebrew/bin/bash",
        "/opt/homebrew/bin/zsh",
        "/usr/local/bin/bash",
        "/usr/local/bin/zsh",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    if let Ok(etc_shells) = std::fs::read_to_string("/etc/shells") {
        for line in etc_shells.lines() {
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') && line.starts_with('/') {
                allowed.push(line.to_string());
            }
        }
    }
    if allowed.iter().any(|a| a == trimmed) {
        return true;
    }
    if let Ok(canon) = std::fs::canonicalize(trimmed) {
        return allowed
            .iter()
            .filter_map(|a| std::fs::canonicalize(a).ok())
            .any(|a| a == canon);
    }
    false
}

pub(crate) fn resolve_shell(requested: &str) -> String {
    let req = requested.trim();
    if is_allowed_shell(req) {
        return req.to_string();
    }
    if let Ok(env_shell) = std::env::var("SHELL") {
        let trimmed = env_shell.trim();
        if is_allowed_shell(trimmed) {
            return trimmed.to_string();
        }
    }
    for candidate in ["/bin/zsh", "/bin/bash", "/bin/sh"] {
        if Path::new(candidate).is_file() {
            return candidate.to_string();
        }
    }
    "/bin/sh".to_string()
}

pub(crate) fn resolve_cwd(requested: &str) -> PathBuf {
    let trimmed = requested.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home);
        if p.is_dir() {
            return p;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/tmp"))
}

// MARK: - Wire Framing Helpers

async fn read_json_frame<T: for<'de> Deserialize<'de>>(
    recv: &mut quinn::RecvStream,
    max_len: usize,
) -> Result<T> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(anyhow!("invalid JSON frame length: {len}"));
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await?;
    serde_json::from_slice(&buf).context("decode JSON frame")
}

async fn write_json_frame<T: Serialize>(send: &mut quinn::SendStream, val: &T) -> Result<()> {
    let bytes = serde_json::to_vec(val)?;
    let len = u32::try_from(bytes.len()).map_err(|_| anyhow!("JSON frame too large"))?;
    send.write_all(&len.to_be_bytes()).await?;
    send.write_all(&bytes).await?;
    Ok(())
}

async fn write_typed_frame(
    send: &mut quinn::SendStream,
    frame_type: u8,
    payload: &[u8],
) -> Result<()> {
    let len = u32::try_from(payload.len()).map_err(|_| anyhow!("frame too large"))?;
    let mut header = [0u8; 5];
    header[0] = frame_type;
    header[1..5].copy_from_slice(&len.to_be_bytes());
    send.write_all(&header).await?;
    if !payload.is_empty() {
        send.write_all(payload).await?;
    }
    Ok(())
}

async fn read_typed_frame(
    recv: &mut quinn::RecvStream,
    max_len: usize,
) -> Result<(u8, Vec<u8>)> {
    let mut header = [0u8; 5];
    recv.read_exact(&mut header).await?;
    let frame_type = header[0];
    let len = u32::from_be_bytes([header[1], header[2], header[3], header[4]]) as usize;
    if len > max_len {
        return Err(anyhow!("typed frame too large: {len}"));
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        recv.read_exact(&mut payload).await?;
    }
    Ok((frame_type, payload))
}

#[derive(Deserialize, Serialize)]
struct Ticket {
    worker_id: String,
    session_id: String,
    capability: String,
    expires_at: i64,
}

fn valid_ticket(
    key: &ring::hmac::Key,
    worker_id: &str,
    header: &StreamOpenHeader,
    now: i64,
) -> bool {
    let Some((body, signature)) = header.token.split_once('.') else {
        return false;
    };
    let (Ok(body), Ok(signature)) = (hex::decode(body), hex::decode(signature)) else {
        return false;
    };
    if ring::hmac::verify(key, &body, &signature).is_err() {
        return false;
    }
    let Ok(ticket) = serde_json::from_slice::<Ticket>(&body) else {
        return false;
    };
    ticket.worker_id == worker_id
        && !ticket.session_id.is_empty()
        && ticket.session_id == header.session_id
        && ticket.capability == header.kind
        && ticket.expires_at > now
        && ticket.expires_at <= now + 60
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};
    use tokio::net::TcpListener;

    #[test]
    fn verify_go_ticket_scope_and_expiry() -> Result<()> {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"batch1-test-key");
        let mut header: StreamOpenHeader = serde_json::from_value(serde_json::json!({
            "kind":"browser", "session_id":"s", "token":"7b22776f726b65725f6964223a2261222c2273657373696f6e5f6964223a2273222c226361706162696c697479223a2262726f77736572222c22657870697265735f6174223a313036307d.00b50e30476fc3ae1a14b61b254907eb6b102bf97f171cb145645d818586fe80"
        }))?;
        assert!(valid_ticket(&key, "a", &header, 1000));
        assert!(!valid_ticket(&key, "a", &header, 1060));
        assert!(!valid_ticket(&key, "b", &header, 1001));
        header.kind = "pty".into();
        assert!(!valid_ticket(&key, "a", &header, 1001));
        header.kind = "browser".into();
        header.session_id = "different".into();
        assert!(!valid_ticket(&key, "a", &header, 1001));
        header.session_id = "s".into();
        header.token.push_str("00");
        assert!(!valid_ticket(&key, "a", &header, 1001));
        header.token = "batch1-test-key".into();
        assert!(!valid_ticket(&key, "a", &header, 1001));
        Ok(())
    }

    #[derive(Debug)]
    struct PinnedSha256Verifier {
        expected_hex: String,
    }

    impl ServerCertVerifier for PinnedSha256Verifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> std::result::Result<ServerCertVerified, rustls::Error> {
            let mut hasher = Sha256::new();
            hasher.update(end_entity.as_ref());
            let actual = hex::encode(hasher.finalize());
            if actual == self.expected_hex {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::General(format!(
                    "cert pin mismatch: expected {}, got {actual}",
                    self.expected_hex
                )))
            }
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ECDSA_NISTP384_SHA384,
                SignatureScheme::ED25519,
                SignatureScheme::RSA_PSS_SHA256,
            ]
        }
    }

    async fn connect_test_client(adv: &QuicServerAdvertised) -> Result<quinn::Connection> {
        ensure_crypto_provider();
        let mut tls = rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedSha256Verifier {
                expected_hex: adv.cert_sha256.clone(),
            }))
            .with_no_client_auth();
        tls.alpn_protocols = vec![adv.alpn.as_bytes().to_vec()];
        let quic_crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls)
            .map_err(|e| anyhow!("client crypto: {e}"))?;
        let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
        endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(quic_crypto)));
        let conn = endpoint.connect(adv.local_addr, "localhost")?.await?;
        Ok(conn)
    }

    // Pause packets on the wire without blocking Quinn's local send buffer. This
    // reproduces slow delivery even when the broadcast queue is always empty.
    async fn browser_test_proxy(
        adv: &QuicServerAdvertised,
    ) -> Result<(
        QuicServerAdvertised,
        Arc<tokio::sync::Semaphore>,
        tokio::task::JoinHandle<()>,
    )> {
        let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await?;
        let mut proxied = adv.clone();
        proxied.local_addr = udp.local_addr()?;
        let server = adv.local_addr;
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let open = Arc::clone(&gate);
        let relay = tokio::spawn(async move {
            let mut client = None;
            let mut buf = vec![0u8; 65536];
            while let Ok((n, from)) = udp.recv_from(&mut buf).await {
                let _permit = open.acquire().await.unwrap();
                let peer = if from == server {
                    client.unwrap()
                } else {
                    client = Some(from);
                    server
                };
                udp.send_to(&buf[..n], peer).await.unwrap();
            }
        });
        Ok((proxied, gate, relay))
    }

    #[tokio::test]
    async fn quic_direct_all_three_scenarios_loopback() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache_dir = tmp.path().join("artifact-cache");
        std::fs::create_dir_all(&cache_dir)?;
        std::fs::write(cache_dir.join("art-123"), b"0123456789abcdef_payload")?;

        let browser = BrowserManager::new("worker-test".to_string());
        let browser_stream_coord = Arc::new(BrowserStreamCoordinator::new(Arc::clone(&browser)));
        let shutdown = CancellationToken::new();
        let accepting = Arc::new(AtomicBool::new(false));
        let server = QuicDirectServer::start(
            "worker-test",
            "127.0.0.1:0",
            "",
            Arc::clone(&browser),
            browser_stream_coord,
            cache_dir,
            Arc::clone(&accepting),
            shutdown.clone(),
        )?;
        let conn = connect_test_client(&server.advertised).await?;

        // When accepting gate is false, stream open is rejected without closing UDP listener.
        {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({"token": "any", "kind": "artifact", "artifact_id": "art-123"}),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(!ack.ok);
            assert_eq!(ack.code.as_deref(), Some("disabled"));
        }
        accepting.store(true, Ordering::Relaxed);

        let ticket = |kind: &str| {
            let key =
                ring::hmac::Key::new(ring::hmac::HMAC_SHA256, server.advertised.token.as_bytes());
            let body = serde_json::to_vec(&Ticket {
                worker_id: "worker-test".into(),
                session_id: "sess-quic-1".into(),
                capability: kind.into(),
                expires_at: crate::updater::now_unix_ms() / 1000 + 60,
            })
            .unwrap();
            format!(
                "{}.{}",
                hex::encode(&body),
                hex::encode(ring::hmac::sign(&key, &body))
            )
        };
        // 0. Reject invalid token.
        {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({"token": "wrong", "kind": "artifact", "artifact_id": "art-123"}),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(!ack.ok);
            assert_eq!(ack.code.as_deref(), Some("unauthorized"));
        }

        // 1. Browser stream receives state + binary JPEG frames.
        {
            let (proxied, gate, relay) = browser_test_proxy(&server.advertised).await?;
            let browser_conn = connect_test_client(&proxied).await?;
            let (mut s, mut r) = browser_conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": ticket("browser"),
                    "kind": "browser",
                    "session_id": "sess-quic-1"
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok);
            // Initial state frame
            let (ftype, state_bytes) = read_typed_frame(&mut r, MAX_FRAME_BYTES).await?;
            assert_eq!(ftype, FRAME_JSON_OR_DATA);
            let st: BrowserStateWire = serde_json::from_slice(&state_bytes)?;
            assert_eq!(st.session_id, "sess-quic-1");

            // Do not allow frame 42 to be acknowledged until 43 and 44 have
            // both been consumed by the server in separate iterations.
            let paused = gate.acquire().await?;
            for frame_seq in 42..=44 {
                server.publish_browser_event(BrowserStreamEvent {
                    session_id: st.session_id.clone(),
                    state: (frame_seq == 43).then(|| BrowserPageState {
                        session_id: st.session_id.clone(),
                        active: true,
                        title: "ready".into(),
                        ..Default::default()
                    }),
                    jpeg_frame: b"\xFF\xD8\xFFtestjpeg".to_vec(),
                    frame_width: 1280.0,
                    frame_height: 800.0,
                    frame_seq,
                    timestamp_unix_ms: 1000,
                });
                tokio::time::timeout(Duration::from_secs(2), async {
                    while !server.browser_tx.is_empty() {
                        tokio::task::yield_now().await;
                    }
                })
                .await?;
            }
            drop(paused);

            // Preserve metadata from the skipped frame and deliver the final
            // static image even though no further screencast event arrives.
            for expected in [42u64, 44] {
                if expected == 44 {
                    let (kind, data) = tokio::time::timeout(
                        Duration::from_secs(2),
                        read_typed_frame(&mut r, MAX_FRAME_BYTES),
                    )
                    .await??;
                    assert_eq!(kind, FRAME_JSON_OR_DATA);
                    assert_eq!(
                        serde_json::from_slice::<BrowserStateWire>(&data)?.title,
                        "ready"
                    );
                }
                let (kind, data) = tokio::time::timeout(
                    Duration::from_secs(2),
                    read_typed_frame(&mut r, MAX_FRAME_BYTES),
                )
                .await??;
                assert_eq!(kind, FRAME_BROWSER_JPEG_OR_PTY_RESIZE);
                assert_eq!(&data[..8], &expected.to_be_bytes());
                assert_eq!(&data[8..12], &1280u32.to_be_bytes());
                assert_eq!(&data[12..16], &800u32.to_be_bytes());
                assert_eq!(&data[16..], b"\xFF\xD8\xFFtestjpeg");
            }
            let _ = s.finish();
            relay.abort();
        }

        // Verify the negotiated datagram header and reliable recovery on release.
        {
            let quic = connect_test_client(&server.advertised).await?;
            let (mut s, mut r) = quic.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": ticket("browser"), "kind": "browser", "session_id": "sess-quic-1",
                    "supports_delta": true, "supports_regions": true,
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            let sub = ack
                .region_subscription
                .context("missing region capability")?;
            let _ = read_typed_frame(&mut r, MAX_FRAME_BYTES).await?;
            let publish = |seq: u64, color: u8| -> Result<()> {
                let mut jpeg = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 60).encode(
                    &vec![color; 160 * 80 * 3],
                    160,
                    80,
                    image::ExtendedColorType::Rgb8,
                )?;
                server.publish_browser_event(BrowserStreamEvent {
                    session_id: "sess-quic-1".into(),
                    state: (seq == 50).then(|| BrowserPageState {
                        session_id: "sess-quic-1".into(),
                        active: true,
                        controller: BrowserController::User as i32,
                        viewport_width: 160.,
                        viewport_height: 80.,
                        ..Default::default()
                    }),
                    frame_seq: seq,
                    jpeg_frame: jpeg,
                    frame_width: 160.,
                    frame_height: 80.,
                    timestamp_unix_ms: crate::updater::now_unix_ms(),
                });
                Ok(())
            };
            publish(50, 28)?;
            let _ = read_typed_frame(&mut r, MAX_FRAME_BYTES).await?;
            let (kind, base) = read_typed_frame(&mut r, MAX_FRAME_BYTES).await?;
            assert_eq!(kind, FRAME_BROWSER_DELTA_JPEG);
            assert_eq!(base[40], DELTA_FLAG_KEYFRAME | interaction::SCENE_START);
            write_typed_frame(
                &mut s,
                FRAME_JSON_OR_DATA,
                br#"{"action":"input","input":{"kind":"BROWSER_INPUT_KIND_MOUSE_PRESSED","button":"left","x":14,"y":36}}"#,
            )
            .await?;
            let region = tokio::time::timeout(Duration::from_secs(3), async {
                let mut seq = 51;
                loop {
                    tokio::select! {
                        result = quic.read_datagram() => return Ok::<_, anyhow::Error>(result?),
                        _ = tokio::time::sleep(Duration::from_millis(65)) => {
                            publish(seq, seq as u8)?;
                            seq += 1;
                        }
                    }
                }
            })
            .await??;
            assert_eq!(&region[0..8], &sub.to_be_bytes());
            assert_eq!(&region[8..16], &50u64.to_be_bytes());
            assert_eq!(region[56], interaction::REGION);
            assert!(region.len() <= interaction::MAX_REGION);
            write_typed_frame(
                &mut s,
                FRAME_JSON_OR_DATA,
                br#"{"action":"input","input":{"kind":"BROWSER_INPUT_KIND_MOUSE_RELEASED","button":"left","x":120,"y":36}}"#,
            )
            .await?;
            publish(200, 180)?;
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let (kind, data) = read_typed_frame(&mut r, MAX_FRAME_BYTES).await?;
                    if kind == FRAME_BROWSER_DELTA_JPEG && data[..8] == 200u64.to_be_bytes() {
                        break;
                    }
                }
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            let _ = s.finish();
        }

        // 2. Artifact direct pull with offset resume.
        {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": ticket("artifact"),
                    "kind": "artifact",
                    "session_id": "sess-quic-1",
                    "artifact_id": "art-123",
                    "offset": 10
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok);
            assert_eq!(ack.total_size, Some(24));
            assert_eq!(ack.offset, Some(10));
            let rest = r.read_to_end(1024).await?;
            assert_eq!(rest, b"abcdef_payload");
            let _ = s.finish();
        }

        // 3A. Port forward to local loopback TCP echo server.
        {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let echo_port = listener.local_addr()?.port();
            tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 64];
                    if let Ok(n) = sock.read(&mut buf).await {
                        let _ = sock.write_all(&buf[..n]).await;
                    }
                }
            });

            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": ticket("port_forward"),
                    "kind": "port_forward",
                    "session_id": "sess-quic-1",
                    "target_host": "127.0.0.1",
                    "target_port": echo_port
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok);
            s.write_all(b"hello_dev_server").await?;
            let _ = s.finish();
            let echoed = r.read_to_end(1024).await?;
            assert_eq!(echoed, b"hello_dev_server");
        }

        // 3B. Interactive PTY session executes command and returns output.
        #[cfg(unix)]
        {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": ticket("pty"),
                    "kind": "pty",
                    "session_id": "sess-quic-1",
                    "shell": "/bin/sh",
                    "cols": 80,
                    "rows": 24
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok);
            write_typed_frame(&mut s, FRAME_JSON_OR_DATA, b"echo quic_pty_ok\nexit\n").await?;
            let mut collected = String::new();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while tokio::time::Instant::now() < deadline {
                let frame = tokio::time::timeout(
                    Duration::from_secs(2),
                    read_typed_frame(&mut r, MAX_FRAME_BYTES),
                )
                .await;
                match frame {
                    Ok(Ok((FRAME_JSON_OR_DATA, bytes))) => {
                        collected.push_str(&String::from_utf8_lossy(&bytes));
                        if collected.contains("quic_pty_ok") {
                            break;
                        }
                    }
                    Ok(Ok((FRAME_PTY_EXIT, _))) => break,
                    _ => break,
                }
            }
            assert!(
                collected.contains("quic_pty_ok"),
                "expected PTY output to contain quic_pty_ok, got: {collected:?}"
            );
            let _ = s.finish();
        }

        shutdown.cancel();
        server.close();
        Ok(())
    }

    #[test]
    fn resolve_shell_enforces_allowlist() {
        assert_eq!(resolve_shell("/bin/sh"), "/bin/sh");
        let rejected = resolve_shell("/usr/bin/python3");
        assert_ne!(rejected, "/usr/bin/python3");
        assert!(is_allowed_shell(&rejected));
        let rejected_ls = resolve_shell("/bin/ls");
        assert_ne!(rejected_ls, "/bin/ls");
        assert!(is_allowed_shell(&rejected_ls));
    }

    #[tokio::test]
    async fn browser_stream_coordinator_tracks_quic_and_relay_refs() {
        let browser = BrowserManager::new("worker-coord".to_string());
        let coord = Arc::new(BrowserStreamCoordinator::new(Arc::clone(&browser)));
        assert!(!coord.has_quic_subscriber("s1"));

        coord.quic_enter("s1").await;
        assert!(coord.has_quic_subscriber("s1"));
        assert!(!coord.forward_relay_frame("s1"));
        coord.set_relay_streaming("s1", true).await;
        assert!(coord.forward_relay_frame("s1"));
        assert!(!coord.forward_relay_frame("s1"));
        coord.quic_leave("s1").await;
        assert!(coord.forward_relay_frame("s1"));
        assert!(!coord.has_quic_subscriber("s1"));
        {
            let guard = coord.sessions.lock().unwrap();
            assert_eq!(guard.get("s1"), Some(&(0, true)));
        }
        coord.clear_all_relay_streaming().await;
        {
            let guard = coord.sessions.lock().unwrap();
            assert!(!guard.contains_key("s1"));
        }
    }

    #[test]
    fn quic_stats_tracker_computes_interval_and_total_loss_rates() {
        let mut tracker = QuicStatsTracker::from_parts(100, 2, 2400, 1);
        let s1 = tracker.sample_parts(Duration::from_millis(42), 65_536, 1200, 200, 7, 8400, 3);
        assert_eq!(s1.rtt_ms, 42);
        assert_eq!(s1.cwnd_bytes, 65_536);
        assert_eq!(s1.current_mtu, 1200);
        assert_eq!(s1.interval_sent_packets, 100);
        assert_eq!(s1.interval_lost_packets, 5);
        assert_eq!(s1.interval_lost_bytes, 6000);
        assert_eq!(s1.interval_congestion_events, 2);
        assert!((s1.interval_loss_pct - 5.0).abs() < 0.001);
        assert!((s1.total_loss_pct - 3.5).abs() < 0.001);

        let s2 = tracker.sample_parts(Duration::from_millis(30), 131_072, 1200, 200, 7, 8400, 3);
        assert_eq!(s2.interval_sent_packets, 0);
        assert_eq!(s2.interval_loss_pct, 0.0);
        assert!((s2.total_loss_pct - 3.5).abs() < 0.001);
    }

    #[test]
    fn stale_frame_detection_respects_threshold_and_synthetic_timestamps() {
        let now = 1_767_000_005_000i64;
        assert_eq!(is_frame_stale(1000, now), None);
        assert_eq!(is_frame_stale(now - 200, now), None);
        assert_eq!(is_frame_stale(now - (STALE_FRAME_MAX_AGE_MS as i64), now), None);
        assert_eq!(
            is_frame_stale(now - (STALE_FRAME_MAX_AGE_MS as i64) - 50, now),
            Some(STALE_FRAME_MAX_AGE_MS + 50)
        );
        assert_eq!(is_frame_stale(now + 100, now), None);
    }

    #[tokio::test]
    async fn browser_proxy_blocks_ssrf_and_exports_empty_auth_bundle() -> Result<()> {
        ensure_crypto_provider();
        let tmp = tempfile::tempdir()?;
        let browser = BrowserManager::new("worker-proxy-test".to_string());
        let coord = Arc::new(BrowserStreamCoordinator::new(Arc::clone(&browser)));
        let accepting = Arc::new(AtomicBool::new(true));
        let shutdown = CancellationToken::new();
        let server = QuicDirectServer::start(
            "worker-proxy-test",
            "127.0.0.1:0",
            "",
            Arc::clone(&browser),
            coord,
            tmp.path().to_path_buf(),
            accepting,
            shutdown.clone(),
        )?;

        let mut roots = rustls::RootCertStore::empty();
        let _ = &mut roots;
        let client_tls = rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedSha256Verifier {
                expected_hex: server.advertised.cert_sha256.clone(),
            }))
            .with_no_client_auth();
        let mut client_tls = client_tls;
        client_tls.alpn_protocols = vec![QUIC_ALPN.as_bytes().to_vec()];
        let quic_client_cfg = quinn::ClientConfig::new(Arc::new(
            quinn::crypto::rustls::QuicClientConfig::try_from(client_tls).unwrap(),
        ));
        let mut client_ep = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
        client_ep.set_default_client_config(quic_client_cfg);
        let conn = client_ep
            .connect(server.advertised.local_addr, "harness-worker.local")?
            .await?;

        let make_ticket = |cap: &str| -> String {
            let exp = crate::updater::now_unix_ms() / 1000 + 45;
            let body = serde_json::to_vec(&Ticket {
                worker_id: "worker-proxy-test".to_string(),
                session_id: "sess-p1".to_string(),
                capability: cap.to_string(),
                expires_at: exp,
            })
            .unwrap();
            let key = ring::hmac::Key::new(
                ring::hmac::HMAC_SHA256,
                server.advertised.token.as_bytes(),
            );
            let sig = ring::hmac::sign(&key, &body);
            format!("{}.{}", hex::encode(&body), hex::encode(sig.as_ref()))
        };

        // 1. Loopback and cloud metadata targets must be rejected on browser proxy streams.
        for (bad_host, bad_port) in [("127.0.0.1", 9222u16), ("169.254.169.254", 80u16)] {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": make_ticket("browser"),
                    "kind": "browser",
                    "subkind": "proxy",
                    "session_id": "sess-p1",
                    "target_host": bad_host,
                    "target_port": bad_port,
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(!ack.ok);
            assert_eq!(ack.code.as_deref(), Some("forbidden_host"));
            let _ = s.finish();
        }

        // 2. Verify bidirectional byte forwarding through `handle_browser_proxy_stream_inner`
        // over a real QUIC stream (using loopback test override so local TUN/VPN interfaces like
        // 198.18.0.1 do not hijack the test socket).
        {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let target_addr = listener.local_addr()?;
            tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 4];
                    if sock.read_exact(&mut buf).await.is_ok() && &buf == b"ping" {
                        let _ = sock.write_all(b"pong").await;
                    }
                }
            });

            let (cert_der, key_der, cert_sha) = generate_self_signed_cert()?;
            let server_ep = quinn::Endpoint::server(
                {
                    let mut sc = rustls::ServerConfig::builder()
                        .with_no_client_auth()
                        .with_single_cert(vec![cert_der], key_der)?;
                    sc.alpn_protocols = vec![QUIC_ALPN.as_bytes().to_vec()];
                    quinn::ServerConfig::with_crypto(Arc::new(
                        quinn::crypto::rustls::QuicServerConfig::try_from(sc).unwrap(),
                    ))
                },
                "127.0.0.1:0".parse()?,
            )?;
            let srv_addr = server_ep.local_addr()?;
            tokio::spawn(async move {
                if let Some(inc) = server_ep.accept().await {
                    if let Ok(c) = inc.await {
                        if let Ok((s, mut r)) = c.accept_bi().await {
                            let _: serde_json::Value =
                                read_json_frame(&mut r, MAX_HEADER_BYTES).await.unwrap();
                            let _ = handle_browser_proxy_stream_inner(
                                s,
                                r,
                                "sess-p1".to_string(),
                                "127.0.0.1".to_string(),
                                target_addr.port(),
                                true,
                            )
                            .await;
                        }
                        c.closed().await;
                    }
                }
            });

            let mut pinned_tls = rustls::ClientConfig::builder()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedSha256Verifier {
                    expected_hex: cert_sha,
                }))
                .with_no_client_auth();
            pinned_tls.alpn_protocols = vec![QUIC_ALPN.as_bytes().to_vec()];
            let mut ep2 = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
            ep2.set_default_client_config(quinn::ClientConfig::new(Arc::new(
                quinn::crypto::rustls::QuicClientConfig::try_from(pinned_tls).unwrap(),
            )));
            let c2 = ep2.connect(srv_addr, "harness-worker.local")?.await?;
            let (mut s, mut r) = c2.open_bi().await?;
            write_json_frame(&mut s, &serde_json::json!({ "open": true })).await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok, "proxy stream should connect: {ack:?}");
            s.write_all(b"ping").await?;
            let _ = s.finish();
            let reply = r.read_to_end(1024).await?;
            assert_eq!(reply, b"pong");
        }

        // 3. Auth export succeeds cleanly under the standard "browser" ticket capability.
        {
            let (mut s, mut r) = conn.open_bi().await?;
            write_json_frame(
                &mut s,
                &serde_json::json!({
                    "token": make_ticket("browser"),
                    "kind": "browser",
                    "subkind": "auth_export",
                    "session_id": "sess-p1",
                }),
            )
            .await?;
            let ack: StreamOpenAck = read_json_frame(&mut r, MAX_HEADER_BYTES).await?;
            assert!(ack.ok);
            let bundle: BrowserAuthBundle =
                read_json_frame(&mut r, MAX_AUTH_BUNDLE_BYTES).await?;
            assert!(bundle.cookies.is_empty());
            let _ = s.finish();
        }

        shutdown.cancel();
        server.close();
        Ok(())
    }
}
