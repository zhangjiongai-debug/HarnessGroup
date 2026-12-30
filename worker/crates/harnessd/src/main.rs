mod browser_delta;
mod nat_punch;
mod quic_server;
mod relay_stream;
mod runtime_log;
mod updater;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand};
use dashmap::DashMap;
use harness_engine::{
    execute_stateless_run_with_browser, execute_workspace_action, BrowserManager, InterruptBridge,
};
use harness_llm::LlmClient;
use harness_proto::harness::v1::worker_tunnel_service_client::WorkerTunnelServiceClient;
use harness_proto::harness::v1::{
    control_to_worker_frame, run_event, worker_to_control_frame, BrowserCommandKind, RunEvent,
    RunFailed, SandboxCapabilities, TaskCommitBundle, UpdatePhase, UpdateStatus, WorkerHeartbeat,
    WorkerHello, WorkerToControlFrame, WorkerUpdateReport,
};
use harness_proto::API_VERSION;
use prost::Message;
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::transport::{ClientTlsConfig, Endpoint};
use uuid::Uuid;

const EVENT_WINDOW_BYTES: usize = 64 * 1024 * 1024;
const MAX_TUNNEL_FRAME_BYTES: usize = 120 * 1024 * 1024;

#[derive(Parser, Debug)]
#[command(
    name = "harnessd",
    version,
    about = "HarnessGroup Stateless Rust Worker"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    #[command(flatten)]
    worker: WorkerArgs,
}

#[derive(Args, Debug, Clone)]
struct WorkerArgs {
    #[arg(
        long,
        env = "HARNESS_CONTROL_URL",
        default_value = "http://127.0.0.1:8080"
    )]
    control_url: String,

    #[arg(long, env = "HARNESS_WORKER_ID", default_value = "")]
    worker_id: String,

    #[arg(long, env = "HARNESS_WORKER_LABELS", default_value = "")]
    labels: String,

    #[arg(long, env = "HARNESS_MAX_CONCURRENCY", default_value_t = 4)]
    max_concurrency: i32,

    #[arg(long, env = "HARNESS_ONESHOT", default_value_t = false)]
    oneshot: bool,

    #[arg(long, env = "HARNESS_ONESHOT_RUN_ID", default_value = "")]
    oneshot_run_id: String,

    #[arg(long, env = "HARNESS_QUIC_LISTEN", default_value = "0.0.0.0:0")]
    quic_listen: String,

    #[arg(long, env = "HARNESS_QUIC_ADVERTISE", default_value = "")]
    quic_advertise: String,

    /// Enable QUIC direct / NAT hole-punching server by default (can still be toggled live by harness-control or disabled via --quic-disable).
    #[arg(long, env = "HARNESS_QUIC_ENABLE", default_value_t = true)]
    quic_enable: bool,

    #[arg(long, env = "HARNESS_QUIC_DISABLE", default_value_t = false)]
    quic_disable: bool,

    #[arg(long, env = "HARNESS_WORKER_AUTH_TOKEN", default_value = "")]
    auth_token: String,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Connect to a Go Control Plane over a reverse bidirectional gRPC tunnel
    Worker(WorkerArgs),
}

/// The tunnel loop is the sole owner of the replay cursor. Appending new
/// frames and switching transports cannot race with taking a replay snapshot.
#[derive(Default)]
struct Outbox {
    frames: VecDeque<WorkerToControlFrame>,
    sent: usize,
    bytes: usize,
}

impl Outbox {
    // Never evict a missing sequence. Apply backpressure to producers when
    // the ordinary event window fills. Terminal events have to be followed
    // by their commits before either can be acknowledged.
    fn event_bytes(frame: &WorkerToControlFrame) -> usize {
        use harness_proto::harness::v1::run_event::Payload;
        match &frame.frame {
            Some(worker_to_control_frame::Frame::RunEvent(ev)) => match &ev.payload {
                Some(
                    Payload::RunCompleted(_)
                    | Payload::RunFailed(_)
                    | Payload::RunPaused(_)
                    | Payload::StatusChanged(_),
                ) => 0,
                _ => frame.encoded_len().max(64),
            },
            _ => 0,
        }
    }

    fn push(&mut self, mut frame: WorkerToControlFrame) {
        if frame.encoded_len() > MAX_TUNNEL_FRAME_BYTES {
            let original_bytes = frame.encoded_len();
            if matches!(
                frame.frame,
                Some(worker_to_control_frame::Frame::RunCommit(_))
            ) {
                while frame.encoded_len() > MAX_TUNNEL_FRAME_BYTES {
                    let Some(worker_to_control_frame::Frame::RunCommit(c)) = frame.frame.as_mut()
                    else {
                        break;
                    };
                    if c.checkpoint_blobs.pop().is_some() {
                        continue;
                    }
                    let mut compacted_diff = false;
                    for fc in &mut c.file_changes {
                        if fc.unified_diff.len() > 256 {
                            fc.unified_diff = format!(
                                "[diff omitted to stay under tunnel frame limit (+{}/-{} lines)]",
                                fc.added_lines, fc.removed_lines
                            );
                            compacted_diff = true;
                        }
                    }
                    if compacted_diff {
                        continue;
                    }
                    if !c.checkpoints.is_empty() {
                        c.checkpoints.clear();
                        continue;
                    }
                    break;
                }
                if frame.encoded_len() > MAX_TUNNEL_FRAME_BYTES {
                    // Still exceeds tunnel frame limit: emit a compact structured failure commit
                    // with empty final_messages so server-side history is preserved instead of
                    // entering an infinite reconnect/replay loop (item 31).
                    if let Some(worker_to_control_frame::Frame::RunCommit(c)) = frame.frame.as_mut() {
                        let run_id = c.run_id.clone();
                        let session_id = c.session_id.clone();
                        let commit_version = c.commit_version;
                        let usage_records = std::mem::take(&mut c.usage_records);
                        let activity_logs = std::mem::take(&mut c.activity_logs);
                        *c = harness_proto::harness::v1::TaskCommitBundle {
                            run_id,
                            session_id,
                            commit_version,
                            usage_records,
                            activity_logs,
                            error_message: format!(
                                "提交包大小（{} MiB）超出隧道传输上限（{} MiB），已保留原有会话历史并中止本次提交",
                                original_bytes / (1024 * 1024),
                                MAX_TUNNEL_FRAME_BYTES / (1024 * 1024)
                            ),
                            ..Default::default()
                        };
                    }
                }
                tracing::warn!(
                    original_bytes,
                    trimmed_bytes = frame.encoded_len(),
                    limit = MAX_TUNNEL_FRAME_BYTES,
                    "Trimmed oversized RunCommit frame before queuing to tunnel outbox"
                );
            } else {
                tracing::warn!(
                    original_bytes,
                    limit = MAX_TUNNEL_FRAME_BYTES,
                    "Tunnel frame exceeds MAX_TUNNEL_FRAME_BYTES"
                );
            }
        }
        self.bytes += Self::event_bytes(&frame);
        self.frames.push_back(frame);
    }

    fn acknowledge(&mut self, ack: &harness_proto::harness::v1::RunAck) -> bool {
        use worker_to_control_frame::Frame;
        let mut committed = false;
        let mut index = 0;
        let sent = self.sent;
        self.frames.retain(|frame| {
            index += 1;
            if index > sent {
                return true;
            }
            let remove = match &frame.frame {
                Some(Frame::RunEvent(ev)) => {
                    ev.run_id == ack.run_id
                        && (ev.seq <= ack.event_seq || (ack.rejected && ack.commit_version != 0))
                }
                Some(Frame::RunCommit(c))
                    if c.run_id == ack.run_id && c.commit_version == ack.commit_version =>
                {
                    committed = true;
                    true
                }
                _ => false,
            };
            if remove {
                self.sent -= 1;
                self.bytes -= Self::event_bytes(frame);
            }
            !remove
        });
        committed
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_writer(runtime_log::make_writer())
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    harness_llm::diagnostics::log(
        "worker_startup",
        &harness_llm::diagnostics::DiagCtx::default(),
        serde_json::json!({
            "version": updater::BUILD_VERSION,
            "commit": updater::BUILD_COMMIT,
            "exe": std::env::current_exe().ok().map(|p| p.display().to_string()),
            "args": std::env::args().skip(1).collect::<Vec<_>>(),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        }),
    );

    let cli = Cli::parse();
    let shutdown = CancellationToken::new();
    let shut_sig = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shut_sig.cancel();
    });

    let args = match cli.command {
        Some(Commands::Worker(w)) => w,
        None => cli.worker,
    };

    run_worker_tunnel_loop(
        args.control_url,
        args.worker_id,
        args.labels,
        args.max_concurrency,
        args.oneshot,
        args.oneshot_run_id,
        args.quic_listen,
        args.quic_advertise,
        args.quic_enable,
        args.quic_disable,
        args.auth_token,
        shutdown,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_worker_tunnel_loop(
    control_url: String,
    explicit_worker_id: String,
    raw_labels: String,
    max_concurrency: i32,
    oneshot: bool,
    oneshot_run_id: String,
    quic_listen: String,
    quic_advertise: String,
    quic_enable: bool,
    quic_disable: bool,
    auth_token: String,
    shutdown: CancellationToken,
) {
    let hostname = read_hostname();
    let worker_id = if !explicit_worker_id.trim().is_empty() {
        explicit_worker_id.trim().to_string()
    } else {
        load_or_create_worker_id(&hostname)
    };
    let mut labels = parse_labels(&raw_labels);
    labels.insert("exact_workspace_paths".into(), "v1".into());
    labels.insert("collaboration".into(), "v1".into());
    labels.insert("boot_id".into(), Uuid::new_v4().to_string());

    let mut outbox = Outbox::default();
    let active_runs: Arc<DashMap<String, CancellationToken>> = Arc::new(DashMap::new());
    let update_in_progress = Arc::new(AtomicBool::new(false));
    let draining = Arc::new(AtomicBool::new(false));
    let interrupts = InterruptBridge::new().with_commit_ack();
    let llm = LlmClient::new();
    let refreshes = Arc::new(DashMap::<
        String,
        tokio::sync::oneshot::Sender<Result<harness_llm::RefreshedToken, String>>,
    >::new());
    let browser = BrowserManager::new(worker_id.clone());
    let browser_stream_coord = Arc::new(quic_server::BrowserStreamCoordinator::new(Arc::clone(&browser)));
    let browser_cmd_queues: Arc<
        std::sync::Mutex<
            HashMap<String, mpsc::UnboundedSender<harness_proto::harness::v1::BrowserCommand>>,
        >,
    > = Arc::new(std::sync::Mutex::new(HashMap::new()));

    let quic_accepting = Arc::new(AtomicBool::new(quic_enable && !quic_disable));

    // Bind QUIC direct server once at boot (unless --quic-disable or oneshot) behind an
    // in-memory AtomicBool gate controlled live by Control Plane. This avoids hot-start /
    // hot-stop socket churn so container liveness probes remain unaffected.
    let quic_server = if !quic_disable && !oneshot && oneshot_run_id.is_empty() {
        let cache_dir = harness_engine::artifacts::default_artifact_cache_dir();
        match quic_server::QuicDirectServer::start(
            &worker_id,
            &quic_listen,
            &quic_advertise,
            Arc::clone(&browser),
            Arc::clone(&browser_stream_coord),
            cache_dir,
            Arc::clone(&quic_accepting),
            shutdown.clone(),
        ) {
            Ok(srv) => {
                let srv = Arc::new(srv);
                labels.insert("quic_addrs".into(), srv.advertised.addrs.join(","));
                labels.insert("quic_cert_sha256".into(), srv.advertised.cert_sha256.clone());
                labels.insert("quic_token".into(), srv.advertised.token.clone());
                labels.insert("quic_alpn".into(), srv.advertised.alpn.clone());
                tracing::info!(
                    "QUIC direct server bound on {} (accepting={}, advertised={:?}, alpn={})",
                    srv.advertised.local_addr,
                    quic_accepting.load(Ordering::Relaxed),
                    srv.advertised.addrs,
                    srv.advertised.alpn
                );
                Some(srv)
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to start QUIC direct server ({e}); continuing with Control Plane relay only"
                );
                None
            }
        }
    } else {
        None
    };

    if !oneshot && oneshot_run_id.is_empty() {
        let relay_url = control_url.clone();
        let relay_wid = worker_id.clone();
        let relay_tok = auth_token.clone();
        let relay_quic_gate = Arc::clone(&quic_accepting);
        let relay_quic_srv = quic_server.clone();
        let relay_shut = shutdown.clone();
        tokio::spawn(async move {
            relay_stream::run_relay_worker_loop(
                relay_url,
                relay_wid,
                relay_tok,
                relay_quic_gate,
                relay_quic_srv,
                relay_shut,
            )
            .await;
        });
    }

    let (task_out_tx, mut task_out_rx) = mpsc::channel::<WorkerToControlFrame>(64);
    let live_tunnel_tx: Arc<Mutex<Option<mpsc::Sender<WorkerToControlFrame>>>> =
        Arc::new(Mutex::new(None));

    // Isolate high-bandwidth browser JPEG frames from control-plane RunEvents:
    // 1. Always fan out to QUIC direct subscribers.
    // 2. Pure state updates (no JPEG) go directly to the live Control Plane tunnel.
    // 3. JPEG frames are skipped on the Control Plane tunnel while a QUIC direct
    //    subscriber is active for the session, and otherwise stored in a latest-frame
    //    slot drained at lowest priority so they can never head-of-line block RunEvents.
    let relay_browser_frame: Arc<std::sync::Mutex<Option<WorkerToControlFrame>>> =
        Arc::new(std::sync::Mutex::new(None));
    let relay_browser_notify = Arc::new(tokio::sync::Notify::new());
    {
        let live_tx_browser = Arc::clone(&live_tunnel_tx);
        let quic_browser_tx = quic_server.as_ref().map(|s| s.browser_broadcaster());
        let coord_for_sink = Arc::clone(&browser_stream_coord);
        let relay_slot = Arc::clone(&relay_browser_frame);
        let relay_notify = Arc::clone(&relay_browser_notify);
        browser
            .set_stream_sink(Some(Arc::new(move |ev| {
                if let Some(ref qtx) = quic_browser_tx {
                    let _ = qtx.send(ev.clone());
                }
                let is_jpeg = !ev.jpeg_frame.is_empty();
                if is_jpeg {
                    let has_quic = coord_for_sink.has_quic_subscriber(&ev.session_id);
                    if has_quic {
                        return;
                    }
                    let frame = WorkerToControlFrame {
                        frame: Some(worker_to_control_frame::Frame::BrowserStream(ev)),
                    };
                    if let Ok(mut slot) = relay_slot.lock() {
                        *slot = Some(frame);
                    }
                    relay_notify.notify_one();
                    return;
                }
                let frame = WorkerToControlFrame {
                    frame: Some(worker_to_control_frame::Frame::BrowserStream(ev)),
                };
                if let Ok(guard) = live_tx_browser.try_lock() {
                    if let Some(ref tx) = *guard {
                        let _ = tx.try_send(frame);
                    }
                }
            })))
            .await;
    }

    let backoffs = [
        Duration::from_millis(500),
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(5),
    ];
    let mut attempt = 0usize;

    tracing::info!(
        "Starting stateless Rust worker '{}' ({}/{}) -> {}",
        worker_id,
        std::env::consts::OS,
        std::env::consts::ARCH,
        control_url
    );

    while !shutdown.is_cancelled() {
        let connect_res = async {
            let mut ep = Endpoint::from_shared(control_url.clone())
                .map_err(|e| e.to_string())?
                .tcp_keepalive(Some(Duration::from_secs(15)))
                .http2_keep_alive_interval(Duration::from_secs(15));
            if control_url.starts_with("https://") {
                ep = ep
                    .tls_config(ClientTlsConfig::new().with_webpki_roots())
                    .map_err(|e| e.to_string())?;
            }
            let channel = ep.connect().await.map_err(|e| e.to_string())?;
            Ok::<_, String>(
                WorkerTunnelServiceClient::new(channel)
                    .max_decoding_message_size(128 * 1024 * 1024)
                    .max_encoding_message_size(128 * 1024 * 1024),
            )
        }
        .await;

        let mut client = match connect_res {
            Ok(c) => c,
            Err(e) => {
                let wait = backoffs[attempt.min(backoffs.len() - 1)];
                attempt += 1;
                tracing::warn!("Control Plane unreachable ({e}); retrying in {wait:?}…");
                harness_llm::diagnostics::log("control_connect_failed", &Default::default(), serde_json::json!({
                    "worker_id": worker_id, "control_url": control_url, "attempt": attempt,
                    "retry_in_ms": wait.as_millis() as u64,
                    "error": e.chars().take(500).collect::<String>(),
                }));
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(wait) => continue,
                }
            }
        };

        let (stream_tx, stream_rx) = mpsc::channel::<WorkerToControlFrame>(512);
        let probed_sandbox = harness_sandbox::probe_sandbox_capabilities();
        let mut hello_labels = labels.clone();
        if draining.load(Ordering::SeqCst) {
            hello_labels.insert("draining".into(), "true".into());
        }
        let hello = WorkerToControlFrame {
            frame: Some(worker_to_control_frame::Frame::Hello(WorkerHello {
                worker_id: worker_id.clone(),
                hostname: hostname.clone(),
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                labels: hello_labels,
                max_concurrency,
                api_version: API_VERSION.to_string(),
                build_version: updater::BUILD_VERSION.to_string(),
                oneshot_run_id: oneshot_run_id.clone(),
                auth_token: auth_token.clone(),
                build_commit: updater::BUILD_COMMIT.to_string(),
                sandbox_capabilities: Some(SandboxCapabilities {
                    backend: probed_sandbox.backend.as_str().to_string(),
                    filesystem_isolation: probed_sandbox.filesystem_isolation,
                    network_isolation: probed_sandbox.network_isolation,
                    in_container: probed_sandbox.in_container,
                    detail: probed_sandbox.detail,
                    landlock_abi: probed_sandbox.landlock_abi,
                    bwrap_available: probed_sandbox.bwrap_available,
                }),
                browser_capabilities: Some(BrowserManager::probe_capabilities()),
            })),
        };
        if stream_tx.send(hello).await.is_err() {
            continue;
        }

        // Only this capture contract makes an empty GitOutcome patch authoritative.
        // Older workers also returned an empty string when git diff failed.
        let mut request = tonic::Request::new(ReceiverStream::new(stream_rx));
        request.metadata_mut().insert(
            "x-harness-git-snapshot",
            tonic::metadata::MetadataValue::from_static("v1"),
        );
        request.metadata_mut().insert(
            "x-harness-run-ack",
            tonic::metadata::MetadataValue::from_static("v1"),
        );
        let response = match client.open_tunnel(request).await {
            Ok(r) => r,
            Err(e) => {
                let wait = backoffs[attempt.min(backoffs.len() - 1)];
                attempt += 1;
                tracing::warn!("OpenTunnel handshake failed ({e}); retrying in {wait:?}…");
                harness_llm::diagnostics::log("tunnel_handshake_failed", &Default::default(), serde_json::json!({
                    "worker_id": worker_id, "control_url": control_url, "attempt": attempt,
                    "retry_in_ms": wait.as_millis() as u64, "grpc_code": format!("{:?}", e.code()),
                    "error": e.message().chars().take(500).collect::<String>(),
                }));
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(wait) => continue,
                }
            }
        };

        let connected_at = std::time::Instant::now();
        let mut made_progress = false;
        let mut inbound = response.into_inner();

        let mut ready = false;
        outbox.sent = 0;
        *live_tunnel_tx.lock().await = Some(stream_tx.clone());
        let mut hb_interval = tokio::time::interval(Duration::from_secs(10));
        loop {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                Some(frame) = task_out_rx.recv(), if outbox.sent == outbox.frames.len() && outbox.bytes < EVENT_WINDOW_BYTES => {
                    outbox.push(frame);
                }
                permit = stream_tx.reserve(), if ready && outbox.sent < outbox.frames.len() => {
                    let Ok(permit) = permit else { break };
                    permit.send(outbox.frames[outbox.sent].clone());
                    outbox.sent += 1;
                }
                _ = hb_interval.tick() => {
                    let active_ids: Vec<String> = active_runs.iter().map(|e| e.key().clone()).collect();
                    let hb = WorkerToControlFrame {
                        frame: Some(worker_to_control_frame::Frame::Heartbeat(WorkerHeartbeat {
                            worker_id: worker_id.clone(),
                            active_run_ids: active_ids,
                            cpu_percent: 0.0,
                            memory_bytes: 0,
                            timestamp_unix_ms: now_ms(),
                        })),
                    };
                    if matches!(stream_tx.try_send(hb), Err(mpsc::error::TrySendError::Closed(_))) {
                        break;
                    }
                    if draining.load(Ordering::SeqCst) {
                        let report = WorkerToControlFrame {
                            frame: Some(worker_to_control_frame::Frame::UpdateReport(
                                WorkerUpdateReport {
                                    worker_id: worker_id.clone(),
                                    status: Some(UpdateStatus {
                                        phase: UpdatePhase::Updating as i32,
                                        message: "工作节点正在排空等待重启…".into(),
                                        ..Default::default()
                                    }),
                                },
                            )),
                        };
                        let _ = stream_tx.try_send(report);
                    }
                }
                msg_res = inbound.message() => {
                    let frame = match msg_res {
                        Ok(Some(f)) => f,
                        Ok(None) => {
                            tracing::warn!("Control Plane closed tunnel stream");
                            harness_llm::diagnostics::log("tunnel_closed", &Default::default(), serde_json::json!({"worker_id": worker_id, "reason": "control_closed_stream"}));
                            break;
                        }
                        Err(e) => {
                            tracing::warn!("Tunnel stream error: {e}");
                            harness_llm::diagnostics::log("tunnel_closed", &Default::default(), serde_json::json!({"worker_id": worker_id, "reason": "stream_error", "grpc_code": format!("{:?}", e.code()), "error": e.message().chars().take(500).collect::<String>()}));
                            break;
                        }
                    };

                    // Item C15: do not emit unused AckControlSeq frames (control plane ignores them).

                    match frame.frame {
                        Some(control_to_worker_frame::Frame::Welcome(w)) => {
                            if !w.supports_run_ack {
                                tracing::error!("Control plane lacks run-scoped acknowledgements. Upgrade the control plane first.");
                                return;
                            }
                            ready = true;
                            harness_llm::diagnostics::log("tunnel_connected", &Default::default(), serde_json::json!({
                                "worker_id": worker_id, "control_url": control_url,
                                "control_instance_id": w.instance_id, "api_version": w.api_version,
                                "version": updater::BUILD_VERSION, "commit": updater::BUILD_COMMIT,
                            }));
                            tracing::info!(
                                "Connected to Control Plane replica '{}' (api_version={})",
                                w.instance_id,
                                w.api_version
                            );
                        }
                        Some(control_to_worker_frame::Frame::AckEventSeq(_)) => {}
                        Some(control_to_worker_frame::Frame::RunAck(ack)) => {
                            made_progress = true;
                            if ack.rejected && ack.commit_version == 0 {
                                if let Some(tok) = active_runs.get(&ack.run_id) { tok.cancel(); }
                            }
                            if outbox.acknowledge(&ack) {
                                if ack.rejected {
                                    tracing::error!("Control plane rejected stale commit for {}", ack.run_id);
                                }
                                if !ack.rejected {interrupts.committed(&ack.run_id);}
                                active_runs.remove(&ack.run_id);
                                if oneshot || !oneshot_run_id.is_empty() {
                                    shutdown.cancel();
                                }
                            }
                        }
                        Some(control_to_worker_frame::Frame::ResolveInterrupt(res)) => {
                            let _ = interrupts.resolve(res);
                        }
                        Some(control_to_worker_frame::Frame::RevokeGrant(cmd)) => {
                            interrupts.revoke_grant(cmd);
                        }
                        Some(control_to_worker_frame::Frame::CancelTask(cmd))=>interrupts.cancel_task(cmd),
                        Some(control_to_worker_frame::Frame::RetryMcp(cmd)) => {
                            let _ = interrupts.retry_mcp(&cmd.run_id, cmd.server_id);
                        }
                        Some(control_to_worker_frame::Frame::CancelRunId(run_id)) => {
                            if let Some(tok) = active_runs.get(&run_id) {
                                tok.cancel();
                            }
                        }
                        Some(control_to_worker_frame::Frame::UpdateWorker(cmd)) => {
                            if !cmd.target_version.is_empty() && !updater::is_valid_version(&cmd.target_version) {
                                tracing::warn!("rejected invalid worker update version");
                                continue;
                            }
                            if update_in_progress
                                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                .is_ok()
                            {
                                let target_ver = cmd.target_version.clone();
                                harness_llm::diagnostics::log("worker_update_requested", &Default::default(), serde_json::json!({
                                    "worker_id": worker_id, "target_version": target_ver,
                                    "current_version": updater::BUILD_VERSION, "current_commit": updater::BUILD_COMMIT,
                                }));
                                let wid = worker_id.clone();
                                let live_tx = Arc::clone(&live_tunnel_tx);
                                let runs_ref = Arc::clone(&active_runs);
                                let drain_flag = Arc::clone(&draining);
                                let in_prog_flag = Arc::clone(&update_in_progress);
                                let shut_upd = shutdown.clone();

                                tokio::spawn(async move {
                                    let send_report = |live_tx: Arc<Mutex<Option<mpsc::Sender<WorkerToControlFrame>>>>,
                                                       wid: String,
                                                       status: harness_proto::harness::v1::UpdateStatus| async move {
                                        if let Some(tx) = live_tx.lock().await.as_ref() {
                                            let _ = tx
                                                .send(WorkerToControlFrame {
                                                    frame: Some(worker_to_control_frame::Frame::UpdateReport(
                                                        WorkerUpdateReport {
                                                            worker_id: wid,
                                                            status: Some(status),
                                                        },
                                                    )),
                                                })
                                                .await;
                                        }
                                    };

                                    let cfg = match updater::UpdateConfig::from_env() {
                                        Ok(c) => c,
                                        Err(e) => {
                                            tracing::error!("Worker update init failed: {e}");
                                            harness_llm::diagnostics::log("worker_update_failed", &Default::default(), serde_json::json!({"stage": "init", "target_version": target_ver, "error": e.to_string().chars().take(1000).collect::<String>()}));
                                            in_prog_flag.store(false, Ordering::SeqCst);
                                            return;
                                        }
                                    };

                                    let (status_tx, mut status_rx) = mpsc::unbounded_channel();
                                    let fwd_tx = Arc::clone(&live_tx);
                                    let fwd_wid = wid.clone();
                                    let fwd_task = tokio::spawn(async move {
                                        while let Some(st) = status_rx.recv().await {
                                            send_report(Arc::clone(&fwd_tx), fwd_wid.clone(), st).await;
                                        }
                                    });

                                    let res = updater::perform_worker_update(&cfg, &target_ver, |st| {
                                        let _ = status_tx.send(st);
                                    })
                                    .await;
                                    drop(status_tx);
                                    let _ = fwd_task.await;

                                    match res {
                                        Ok(new_ver) => {
                                            drain_flag.store(true, Ordering::SeqCst);
                                            if !runs_ref.is_empty() {
                                                let st = updater::make_status(
                                                    &cfg,
                                                    UpdatePhase::Updating,
                                                    &new_ver,
                                                    0,
                                                    0,
                                                    100.0,
                                                    format!("等待 {} 个运行中的任务排空…", runs_ref.len()),
                                                    "",
                                                );
                                                send_report(Arc::clone(&live_tx), wid.clone(), st).await;
                                                while !runs_ref.is_empty() && !shut_upd.is_cancelled() {
                                                    tokio::time::sleep(Duration::from_millis(250)).await;
                                                }
                                            }

                                            let st = updater::make_status(
                                                &cfg,
                                                UpdatePhase::Updating,
                                                &new_ver,
                                                0,
                                                0,
                                                100.0,
                                                format!("已替换二进制，正在重启至 v{new_ver}…"),
                                                "",
                                            );
                                            send_report(Arc::clone(&live_tx), wid.clone(), st).await;
                                            tokio::time::sleep(Duration::from_millis(300)).await;

                                            if std::env::var("HARNESS_MANAGED_RESTART").ok().as_deref() == Some("1") {
                                                harness_llm::diagnostics::log("worker_update_restart", &Default::default(), serde_json::json!({"new_version": new_ver, "mode": "supervisor_exit", "previous_version": updater::BUILD_VERSION}));
                                            tracing::info!("Worker updated to v{new_ver}; exiting for supervisor restart.");
                                                shut_upd.cancel();
                                                return;
                                            }
                                            harness_llm::diagnostics::log("worker_update_restart", &Default::default(), serde_json::json!({"new_version": new_ver, "mode": "exec_self", "previous_version": updater::BUILD_VERSION, "exe": cfg.exe_path.display().to_string()}));
                                            tracing::info!("Re-executing updated harnessd binary: {}", cfg.exe_path.display());
                                            if let Err(e) = updater::exec_self(&cfg.exe_path) {
                                                tracing::error!("Failed to exec updated worker: {e}");
                                                harness_llm::diagnostics::log("worker_update_failed", &Default::default(), serde_json::json!({"stage": "exec_self", "new_version": new_ver, "error": e.to_string().chars().take(1000).collect::<String>()}));
                                                let err_st = updater::make_status(
                                                    &cfg,
                                                    UpdatePhase::Failed,
                                                    &new_ver,
                                                    0,
                                                    0,
                                                    0.0,
                                                    "工作节点重启失败",
                                                    e.to_string(),
                                                );
                                                send_report(Arc::clone(&live_tx), wid.clone(), err_st).await;
                                                drain_flag.store(false, Ordering::SeqCst);
                                                in_prog_flag.store(false, Ordering::SeqCst);
                                            }
                                        }
                                        Err(e) => {
                                            tracing::error!("Worker self-update failed: {e}");
                                            harness_llm::diagnostics::log("worker_update_failed", &Default::default(), serde_json::json!({"stage": "download_or_replace", "target_version": target_ver, "current_version": updater::BUILD_VERSION, "error": e.to_string().chars().take(1000).collect::<String>()}));
                                            let err_st = updater::make_status(
                                                &cfg,
                                                UpdatePhase::Failed,
                                                &target_ver,
                                                0,
                                                0,
                                                0.0,
                                                "工作节点更新失败",
                                                e.to_string(),
                                            );
                                            send_report(Arc::clone(&live_tx), wid.clone(), err_st).await;
                                            in_prog_flag.store(false, Ordering::SeqCst);
                                        }
                                    }
                                });
                            }
                        }
                        Some(control_to_worker_frame::Frame::WorkspaceAction(req)) => {
                            let live_tx = Arc::clone(&live_tunnel_tx);
                            tokio::spawn(async move {
                                let resp = execute_workspace_action(req).await;
                                let frame = WorkerToControlFrame {
                                    frame: Some(worker_to_control_frame::Frame::WorkspaceActionResult(resp)),
                                };
                                let tx_opt = live_tx.lock().await.clone();
                                if let Some(tx) = tx_opt {
                                    let _ = tx.send(frame).await;
                                }
                            });
                        }
                        Some(control_to_worker_frame::Frame::Refreshed(r)) => {
                            if let Some((_, tx)) = refreshes.remove(&r.request_id) {
                                let _ = tx.send(if r.access_token.is_empty() {
                                    Err(r.error)
                                } else {
                                    // On success the Control Plane carries the token expiry in `error`.
                                    Ok(harness_llm::RefreshedToken {
                                        expires_at_unix_ms: harness_llm::parse_refresh_expiry(&r.error),
                                        access_token: r.access_token,
                                    })
                                });
                            }
                        }
                        Some(control_to_worker_frame::Frame::BrowserCommand(cmd)) => {
                            if BrowserCommandKind::try_from(cmd.kind)
                                == Ok(BrowserCommandKind::SetStreaming)
                            {
                                let coord = Arc::clone(&browser_stream_coord);
                                tokio::spawn(async move {
                                    coord
                                        .set_relay_streaming(&cmd.session_id, cmd.streaming)
                                        .await;
                                });
                            } else {
                                let sid = cmd.session_id.clone();
                                let tx_opt = browser_cmd_queues
                                    .lock()
                                    .ok()
                                    .and_then(|q| q.get(&sid).cloned());
                                let failed_cmd = match tx_opt {
                                    Some(tx) => tx.send(cmd).err().map(|e| e.0),
                                    None => Some(cmd),
                                };
                                if let Some(cmd) = failed_cmd {
                                    let (tx, mut rx) = mpsc::unbounded_channel();
                                    let _ = tx.send(cmd);
                                    if let Ok(mut q) = browser_cmd_queues.lock() {
                                        q.insert(sid, tx);
                                    }
                                    let b = Arc::clone(&browser);
                                    tokio::spawn(async move {
                                        while let Some(c) = rx.recv().await {
                                            b.apply_command(c).await;
                                        }
                                    });
                                }
                            }
                        }
                        Some(control_to_worker_frame::Frame::DispatchRun(mut bundle)) => {
                            if draining.load(Ordering::SeqCst) {
                                let run_id = bundle.run_id.clone();
                                let session_id = bundle.session_id.clone();
                                tracing::warn!(
                                    "Rejecting DispatchRun {} because worker is draining for update",
                                    run_id
                                );
                                let out_tx = task_out_tx.clone();
                                tokio::spawn(async move {
                                    let msg = "工作节点正在排空升级，无法接收新任务";
                                    let _ = out_tx
                                        .send(WorkerToControlFrame {
                                            frame: Some(worker_to_control_frame::Frame::RunEvent(
                                                RunEvent {
                                                    run_id: run_id.clone(),
                                                    session_id: session_id.clone(),
                                                    seq: 1,
                                                    timestamp_unix_ms: now_ms(),
                                                    payload: Some(run_event::Payload::RunFailed(
                                                        RunFailed {
                                                            code: "WORKER_DRAINING".into(),
                                                            message: msg.into(),
                                                            retryable: true,
                                                        },
                                                    )),
                                                },
                                            )),
                                        })
                                        .await;
                                    let _ = out_tx
                                        .send(WorkerToControlFrame {
                                            frame: Some(worker_to_control_frame::Frame::RunCommit(
                                                TaskCommitBundle {
                                                    run_id,
                                                    session_id,
                                                    commit_version: 1,
                                                    error_message: msg.into(),
                                                    ..Default::default()
                                                },
                                            )),
                                        })
                                        .await;
                                });
                                continue;
                            }
                            // Use the actual tunnel origin, including when the advertised
                            // public URL is loopback or the request uses inline dispatch.
                            bundle.artifact_upload_base_url = format!("{}/api/v1/artifacts", control_url.trim_end_matches('/'));
                            let run_id = bundle.run_id.clone();
                            tracing::info!("Accepted stateless run {} (session={})", run_id, bundle.session_id);
                            let run_cancel = CancellationToken::new();
                            if active_runs.contains_key(&run_id) { continue; }
                            active_runs.insert(run_id.clone(), run_cancel.clone());

                            let wid = worker_id.clone();
                            let llm_cl = client_for_run(&llm, run_id, refreshes.clone(), live_tunnel_tx.clone());
                            let int_br = interrupts.clone();
                            let browser_cl = Arc::clone(&browser);
                            let out_tx = task_out_tx.clone();
                            let out_tx_events = task_out_tx.clone();
                            let live_tx_events = Arc::clone(&live_tunnel_tx);
                            tokio::spawn(async move {
                                let commit = execute_stateless_run_with_browser(
                                    bundle,
                                    wid,
                                    llm_cl,
                                    int_br,
                                    Some(browser_cl),
                                    run_cancel,
                                    move |ev| {
                                        let is_ephemeral_delta = ev.seq == 0
                                            && matches!(
                                                ev.payload,
                                                Some(harness_proto::harness::v1::run_event::Payload::StreamDelta(_))
                                            );
                                        let frame = WorkerToControlFrame {
                                            frame: Some(worker_to_control_frame::Frame::RunEvent(ev)),
                                        };
                                        if is_ephemeral_delta {
                                            if let Ok(guard) = live_tx_events.try_lock() {
                                                if let Some(ref tx) = *guard {
                                                    let _ = tx.try_send(frame);
                                                }
                                            }
                                            return;
                                        }
                                        if let Err(mpsc::error::TrySendError::Full(frame)) = out_tx_events.try_send(frame) {
                                            tokio::task::block_in_place(|| {
                                                let _ = out_tx_events.blocking_send(frame);
                                            });
                                        }
                                    },
                                ).await;

                                let _ = out_tx.send(WorkerToControlFrame {
                                    frame: Some(worker_to_control_frame::Frame::RunCommit(commit)),
                                }).await;
                            });
                        }
                        None => {}
                    }
                }
                _ = relay_browser_notify.notified(), if ready && stream_tx.capacity() >= 508 => {
                    let latest = relay_browser_frame.lock().ok().and_then(|mut s| s.take());
                    if let Some(frame) = latest {
                        let _ = stream_tx.try_send(frame);
                    }
                }
            }
        }

        *live_tunnel_tx.lock().await = None;
        browser_stream_coord.clear_all_relay_streaming().await;
        if ready && (made_progress || connected_at.elapsed() >= Duration::from_secs(10)) {
            attempt = 0;
        }
        if !shutdown.is_cancelled() {
            let wait = backoffs[attempt.min(backoffs.len() - 1)];
            attempt = attempt.saturating_add(1);
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }
    if let Some(srv) = quic_server {
        srv.close();
    }
    browser.shutdown().await;
}

type RefreshWaiters =
    Arc<DashMap<String, tokio::sync::oneshot::Sender<Result<harness_llm::RefreshedToken, String>>>>;
struct RefreshGuard(RefreshWaiters, String);
impl Drop for RefreshGuard {
    fn drop(&mut self) {
        self.0.remove(&self.1);
    }
}

// Refresh frames are transient. Never enqueue credentials in the replay outbox.
fn client_for_run(
    llm: &LlmClient,
    run_id: String,
    pending: RefreshWaiters,
    live: Arc<Mutex<Option<mpsc::Sender<WorkerToControlFrame>>>>,
) -> LlmClient {
    llm.clone().with_refresh(Arc::new(move |profile_id| {
        let live = live.clone();
        let pending = pending.clone();
        let run_id = run_id.clone();
        Box::pin(async move {
            let tx = live.lock().await.clone().ok_or("控制端离线")?;
            let request_id = Uuid::new_v4().to_string();
            let (send, recv) = tokio::sync::oneshot::channel();
            pending.insert(request_id.clone(), send);
            let _guard = RefreshGuard(pending, request_id.clone());
            let request = harness_proto::harness::v1::TokenRefreshRequest {
                run_id,
                profile_id,
                request_id,
            };
            tx.try_send(WorkerToControlFrame {
                frame: Some(worker_to_control_frame::Frame::Refresh(request)),
            })
            .map_err(|_| "控制端不可用")?;
            tokio::time::timeout(Duration::from_secs(25), recv)
                .await
                .map_err(|_| "刷新超时")?
                .map_err(|_| "连接关闭")?
        })
    }))
}

fn parse_labels(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert("os".to_string(), std::env::consts::OS.to_string());
    map.insert("arch".to_string(), std::env::consts::ARCH.to_string());
    for pair in raw.split(',') {
        let trimmed = pair.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty() && !v.is_empty() {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map
}

fn read_hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "macos-node".to_string())
}

fn load_or_create_worker_id(hostname: &str) -> String {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()));
    let id_file = home.join(".harness").join("worker-id");
    if let Ok(existing) = std::fs::read_to_string(&id_file) {
        let t = existing.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let generated = format!(
        "{}-{}",
        hostname.to_lowercase(),
        &Uuid::new_v4().simple().to_string()[..6]
    );
    if let Some(parent) = id_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&id_file, &generated);
    generated
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_proto::harness::v1::{
        worker_to_control_frame::Frame, RunAck, RunEvent, TaskCommitBundle,
    };

    #[test]
    fn acks_are_scoped_to_run_sent_prefix_and_version() {
        let mut outbox = Outbox::default();
        for (id, seq) in [("a", 1), ("b", 1), ("a", 2), ("b", 2)] {
            outbox.push(WorkerToControlFrame {
                frame: Some(Frame::RunEvent(RunEvent {
                    run_id: id.into(),
                    seq,
                    ..Default::default()
                })),
            });
        }
        outbox.push(WorkerToControlFrame {
            frame: Some(Frame::RunCommit(TaskCommitBundle {
                run_id: "a".into(),
                commit_version: 1,
                ..Default::default()
            })),
        });
        outbox.sent = 3;
        let mut ack = RunAck {
            run_id: "a".into(),
            event_seq: 2,
            ..Default::default()
        };
        assert!(!outbox.acknowledge(&ack));
        assert_eq!((outbox.sent, outbox.frames.len()), (1, 3));
        outbox.sent = 0;
        ack.run_id = "b".into();
        assert!(!outbox.acknowledge(&ack));
        assert_eq!(outbox.frames.len(), 3);
        outbox.sent = 3;
        ack.run_id = "a".into();
        ack.commit_version = 2;
        assert!(!outbox.acknowledge(&ack));
        ack.commit_version = 1;
        assert!(outbox.acknowledge(&ack));
        assert_eq!(outbox.frames.len(), 2);
        ack.run_id = "b".into();
        ack.commit_version = 0;
        assert!(!outbox.acknowledge(&ack));
        assert_eq!((outbox.sent, outbox.frames.len(), outbox.bytes), (0, 0, 0));
    }

    #[test]
    fn outbox_trims_oversized_run_commit_below_tunnel_limit() {
        use harness_proto::harness::v1::{CheckpointBlob, FileChangeDiff};
        let mut outbox = Outbox::default();
        let big_blobs = (0..7)
            .map(|i| CheckpointBlob {
                sha256: format!("blob-{i}"),
                content: vec![b'x'; 20 * 1024 * 1024],
            })
            .collect();
        let commit = TaskCommitBundle {
            run_id: "run-big".into(),
            commit_version: 1,
            checkpoint_blobs: big_blobs,
            file_changes: vec![FileChangeDiff {
                path: "src/app.rs".into(),
                unified_diff: "+a\n".repeat(1000),
                added_lines: 1000,
                ..Default::default()
            }],
            ..Default::default()
        };
        let frame = WorkerToControlFrame {
            frame: Some(Frame::RunCommit(commit)),
        };
        assert!(frame.encoded_len() > MAX_TUNNEL_FRAME_BYTES);
        outbox.push(frame);
        assert_eq!(outbox.frames.len(), 1);
        assert!(outbox.frames[0].encoded_len() <= MAX_TUNNEL_FRAME_BYTES);
    }
}
