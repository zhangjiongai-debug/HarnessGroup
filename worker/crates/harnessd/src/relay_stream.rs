use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use dashmap::DashMap;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const RELAY_WIRE_KEEPALIVE: u8 = 0;
const RELAY_WIRE_CONTROL_JSON: u8 = 1;
const RELAY_WIRE_DATA: u8 = 2;
const MAX_RELAY_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RelayControlMsg {
    #[serde(default)]
    op: String,
    #[serde(default)]
    stream_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    worker_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    target_host: String,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    target_port: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    cwd: String,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    cols: u16,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    rows: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    shell: String,
    #[serde(default)]
    ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    error: String,
    #[serde(default)]
    exit_code: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quic_direct_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    run_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    since_unix_ms: i64,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    until_unix_ms: i64,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    max_bytes: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    client_addrs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    worker_addrs: Vec<String>,
}

fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

enum RelayInbound {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    HalfClose,
    Close,
}

#[derive(Default)]
struct RelayFrameDecoder {
    buf: Vec<u8>,
}

impl RelayFrameDecoder {
    fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    fn next_frame(&mut self) -> Result<Option<(u8, Vec<u8>)>> {
        if self.buf.len() < 5 {
            return Ok(None);
        }
        let frame_type = self.buf[0];
        let len = u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]]) as usize;
        if len > MAX_RELAY_FRAME_BYTES {
            return Err(anyhow!("relay frame exceeds limit: {len}"));
        }
        if self.buf.len() < 5 + len {
            return Ok(None);
        }
        let payload = self.buf[5..5 + len].to_vec();
        self.buf.drain(..5 + len);
        Ok(Some((frame_type, payload)))
    }
}

#[derive(Clone)]
struct RelayPoster {
    client: reqwest::Client,
    send_url: String,
    worker_id: String,
    auth_token: String,
}

impl RelayPoster {
    async fn post(&self, stream_id: &str, op: &str, body: Vec<u8>) -> Result<()> {
        let mut req = self
            .client
            .post(&self.send_url)
            .header("X-Harness-Worker-Id", &self.worker_id)
            .header("X-Harness-Relay-Stream-Id", stream_id)
            .header("X-Harness-Relay-Op", op)
            .body(body);
        if !self.auth_token.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", self.auth_token));
        }
        let resp = req.send().await?;
        if !resp.status().is_success() {
            return Err(anyhow!("relay worker send failed: HTTP {}", resp.status()));
        }
        Ok(())
    }

    async fn post_json(&self, stream_id: &str, op: &str, msg: &RelayControlMsg) -> Result<()> {
        let bytes = serde_json::to_vec(msg)?;
        self.post(stream_id, op, bytes).await
    }
}

/// Maintains a persistent HTTP/2 relay channel to `harness-control` so port forwarding
/// and interactive PTY sessions work entirely through control-plane relay without QUIC direct.
pub async fn run_relay_worker_loop(
    control_url: String,
    worker_id: String,
    auth_token: String,
    quic_accepting: Arc<AtomicBool>,
    quic_server: Option<Arc<crate::quic_server::QuicDirectServer>>,
    shutdown: CancellationToken,
) {
    let base = control_url.trim_end_matches('/').to_string();
    let stream_url = format!("{base}/api/v1/relay/worker/stream");
    let send_url = format!("{base}/api/v1/relay/worker/send");

    let client = match reqwest::Client::builder()
        .tcp_keepalive(Some(Duration::from_secs(15)))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("Failed to build relay HTTP client: {e}");
            return;
        }
    };

    let poster = RelayPoster {
        client: client.clone(),
        send_url,
        worker_id: worker_id.clone(),
        auth_token: auth_token.trim().to_string(),
    };

    let backoffs = [
        Duration::from_millis(500),
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(5),
    ];
    let mut attempt = 0usize;

    while !shutdown.is_cancelled() {
        let mut req = client
            .post(&stream_url)
            .header("X-Harness-Worker-Id", &worker_id);
        if !poster.auth_token.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", poster.auth_token));
        }

        let resp = tokio::select! {
            _ = shutdown.cancelled() => break,
            res = req.send() => res,
        };

        let resp = match resp {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                let status = r.status();
                let wait = backoffs[attempt.min(backoffs.len() - 1)];
                attempt = attempt.saturating_add(1);
                tracing::debug!(
                    "Control-plane relay channel returned HTTP {status}; retrying in {wait:?}"
                );
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(wait) => continue,
                }
            }
            Err(e) => {
                let wait = backoffs[attempt.min(backoffs.len() - 1)];
                attempt = attempt.saturating_add(1);
                tracing::debug!("Control-plane relay connect failed ({e}); retrying in {wait:?}");
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(wait) => continue,
                }
            }
        };

        attempt = 0;
        tracing::info!("Connected to Control Plane relay channel ({stream_url})");

        let conn_cancel = shutdown.child_token();
        let streams: Arc<DashMap<String, mpsc::Sender<RelayInbound>>> = Arc::new(DashMap::new());
        let mut decoder = RelayFrameDecoder::default();
        let mut body = resp.bytes_stream();

        loop {
            let next_chunk = tokio::select! {
                _ = shutdown.cancelled() => None,
                c = body.next() => c,
            };
            let Some(chunk_res) = next_chunk else {
                break;
            };
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    tracing::debug!("Control-plane relay stream ended: {e}");
                    break;
                }
            };
            decoder.push(&chunk);

            loop {
                match decoder.next_frame() {
                    Ok(Some((frame_type, payload))) => {
                        dispatch_relay_frame(
                            frame_type,
                            payload,
                            &streams,
                            &poster,
                            &quic_accepting,
                            &quic_server,
                            &conn_cancel,
                        );
                    }
                    Ok(None) => break,
                    Err(e) => {
                        tracing::warn!("Control-plane relay decode error: {e}");
                        conn_cancel.cancel();
                        break;
                    }
                }
            }
            if conn_cancel.is_cancelled() {
                break;
            }
        }

        conn_cancel.cancel();
        streams.clear();

        if !shutdown.is_cancelled() {
            let wait = backoffs[attempt.min(backoffs.len() - 1)];
            attempt = attempt.saturating_add(1);
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }
}

fn dispatch_relay_frame(
    frame_type: u8,
    payload: Vec<u8>,
    streams: &Arc<DashMap<String, mpsc::Sender<RelayInbound>>>,
    poster: &RelayPoster,
    quic_accepting: &Arc<AtomicBool>,
    quic_server: &Option<Arc<crate::quic_server::QuicDirectServer>>,
    conn_cancel: &CancellationToken,
) {
    match frame_type {
        RELAY_WIRE_KEEPALIVE => {}
        RELAY_WIRE_CONTROL_JSON => {
            let Ok(msg) = serde_json::from_slice::<RelayControlMsg>(&payload) else {
                return;
            };
            match msg.op.as_str() {
                "open" => {
                    let stream_id = msg.stream_id.clone();
                    if stream_id.is_empty() {
                        return;
                    }
                    let (tx, rx) = mpsc::channel::<RelayInbound>(128);
                    streams.insert(stream_id.clone(), tx);
                    let streams_cl = Arc::clone(streams);
                    let poster_cl = poster.clone();
                    let cancel_cl = conn_cancel.clone();
                    tokio::spawn(async move {
                        match msg.kind.as_str() {
                            "port_forward" => {
                                handle_relay_port_forward(msg, rx, poster_cl, cancel_cl).await;
                            }
                            "pty" => {
                                handle_relay_pty(msg, rx, poster_cl, cancel_cl).await;
                            }
                            "diagnostics" => {
                                handle_relay_diagnostics(msg, poster_cl).await;
                            }
                            other => {
                                let ack = RelayControlMsg {
                                    op: "open_ack".into(),
                                    stream_id: stream_id.clone(),
                                    worker_id: poster_cl.worker_id.clone(),
                                    ok: false,
                                    error: format!("unsupported relay kind: {other}"),
                                    ..Default::default()
                                };
                                let _ = poster_cl.post_json(&stream_id, "open_ack", &ack).await;
                            }
                        }
                        streams_cl.remove(&stream_id);
                    });
                }
                "resize" => {
                    if let Some(tx) = streams.get(&msg.stream_id) {
                        let _ = tx.try_send(RelayInbound::Resize {
                            cols: msg.cols.clamp(20, 400),
                            rows: msg.rows.clamp(5, 200),
                        });
                    }
                }
                "half_close" => {
                    if let Some(tx) = streams.get(&msg.stream_id) {
                        let _ = tx.try_send(RelayInbound::HalfClose);
                    }
                }
                "close" => {
                    if let Some((_, tx)) = streams.remove(&msg.stream_id) {
                        let _ = tx.try_send(RelayInbound::Close);
                    }
                }
                "quic_config" => {
                    if let Some(enabled) = msg.quic_direct_enabled {
                        let prev = quic_accepting.swap(enabled, Ordering::Relaxed);
                        if prev != enabled {
                            tracing::info!(
                                "Control Plane updated QUIC direct accepting state: {} -> {}",
                                prev,
                                enabled
                            );
                        }
                    }
                }
                "nat_punch" => {
                    let stream_id = msg.stream_id.clone();
                    if stream_id.is_empty() {
                        return;
                    }
                    let client_addrs = msg.client_addrs.clone();
                    let poster_cl = poster.clone();
                    let quic_cl = quic_server.clone();
                    tokio::spawn(async move {
                        let ack = if let Some(srv) = quic_cl {
                            let worker_addrs = srv.punch_clients(&client_addrs).await;
                            RelayControlMsg {
                                op: "nat_punch_ack".into(),
                                stream_id: stream_id.clone(),
                                worker_id: poster_cl.worker_id.clone(),
                                ok: true,
                                worker_addrs,
                                ..Default::default()
                            }
                        } else {
                            RelayControlMsg {
                                op: "nat_punch_ack".into(),
                                stream_id: stream_id.clone(),
                                worker_id: poster_cl.worker_id.clone(),
                                ok: false,
                                error: "QUIC direct server not active on this worker".into(),
                                ..Default::default()
                            }
                        };
                        let _ = poster_cl.post_json(&stream_id, "nat_punch_ack", &ack).await;
                    });
                }
                _ => {}
            }
        }
        RELAY_WIRE_DATA => {
            if payload.is_empty() {
                return;
            }
            let sid_len = payload[0] as usize;
            if payload.len() < 1 + sid_len {
                return;
            }
            let Ok(stream_id) = std::str::from_utf8(&payload[1..1 + sid_len]) else {
                return;
            };
            let data = payload[1 + sid_len..].to_vec();
            if let Some(tx) = streams.get(stream_id) {
                let tx_cl = tx.clone();
                tokio::spawn(async move {
                    let _ = tx_cl.send(RelayInbound::Data(data)).await;
                });
            }
        }
        _ => {}
    }
}

async fn handle_relay_port_forward(
    msg: RelayControlMsg,
    mut rx: mpsc::Receiver<RelayInbound>,
    poster: RelayPoster,
    cancel: CancellationToken,
) {
    let stream_id = msg.stream_id.clone();
    let host = if msg.target_host.trim().is_empty() {
        "127.0.0.1".to_string()
    } else {
        msg.target_host.trim().to_string()
    };

    if msg.target_port == 0 {
        let _ = poster
            .post_json(
                &stream_id,
                "open_ack",
                &RelayControlMsg {
                    op: "open_ack".into(),
                    stream_id: stream_id.clone(),
                    worker_id: poster.worker_id.clone(),
                    ok: false,
                    error: "target_port must be > 0".into(),
                    ..Default::default()
                },
            )
            .await;
        return;
    }

    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        let _ = poster
            .post_json(
                &stream_id,
                "open_ack",
                &RelayControlMsg {
                    op: "open_ack".into(),
                    stream_id: stream_id.clone(),
                    worker_id: poster.worker_id.clone(),
                    ok: false,
                    error: "only loopback hosts are allowed for port forwarding".into(),
                    ..Default::default()
                },
            )
            .await;
        return;
    }

    let tcp = match TcpStream::connect((host.as_str(), msg.target_port)).await {
        Ok(s) => s,
        Err(e) => {
            let _ = poster
                .post_json(
                    &stream_id,
                    "open_ack",
                    &RelayControlMsg {
                        op: "open_ack".into(),
                        stream_id: stream_id.clone(),
                        worker_id: poster.worker_id.clone(),
                        ok: false,
                        error: format!("cannot connect to {host}:{}: {e}", msg.target_port),
                        ..Default::default()
                    },
                )
                .await;
            return;
        }
    };
    let _ = tcp.set_nodelay(true);

    if poster
        .post_json(
            &stream_id,
            "open_ack",
            &RelayControlMsg {
                op: "open_ack".into(),
                stream_id: stream_id.clone(),
                worker_id: poster.worker_id.clone(),
                ok: true,
                ..Default::default()
            },
        )
        .await
        .is_err()
    {
        return;
    }

    let (mut tcp_read, mut tcp_write) = tcp.into_split();
    let cancel_in = cancel.clone();
    let inbound_task = tokio::spawn(async move {
        loop {
            let ev = tokio::select! {
                _ = cancel_in.cancelled() => break,
                e = rx.recv() => e,
            };
            match ev {
                Some(RelayInbound::Data(bytes)) => {
                    if tcp_write.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Some(RelayInbound::HalfClose) => {
                    let _ = tcp_write.shutdown().await;
                    break;
                }
                Some(RelayInbound::Close) | None => break,
                Some(RelayInbound::Resize { .. }) => {}
            }
        }
        let _ = tcp_write.shutdown().await;
    });

    let poster_out = poster.clone();
    let sid_out = stream_id.clone();
    let cancel_out = cancel.clone();
    let outbound_task = tokio::spawn(async move {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = tokio::select! {
                _ = cancel_out.cancelled() => break,
                res = tcp_read.read(&mut buf) => match res {
                    Ok(n) => n,
                    Err(_) => break,
                }
            };
            if n == 0 {
                let _ = poster_out
                    .post_json(
                        &sid_out,
                        "half_close",
                        &RelayControlMsg {
                            op: "half_close".into(),
                            stream_id: sid_out.clone(),
                            ..Default::default()
                        },
                    )
                    .await;
                break;
            }
            if poster_out
                .post(&sid_out, "data", buf[..n].to_vec())
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let _ = tokio::join!(inbound_task, outbound_task);
    let _ = poster
        .post_json(
            &stream_id,
            "close",
            &RelayControlMsg {
                op: "close".into(),
                stream_id: stream_id.clone(),
                ..Default::default()
            },
        )
        .await;
}

#[cfg(unix)]
async fn handle_relay_pty(
    msg: RelayControlMsg,
    mut rx: mpsc::Receiver<RelayInbound>,
    poster: RelayPoster,
    cancel: CancellationToken,
) {
    use crate::quic_server::{open_unix_pty, resolve_cwd, resolve_shell, PtyControlMsg};
    use std::os::fd::{FromRawFd, RawFd};

    let stream_id = msg.stream_id.clone();
    let cols = if msg.cols == 0 {
        100
    } else {
        msg.cols.clamp(20, 400)
    };
    let rows = if msg.rows == 0 {
        30
    } else {
        msg.rows.clamp(5, 200)
    };
    let shell_path = resolve_shell(&msg.shell);
    let work_dir = resolve_cwd(&msg.cwd);

    let (master_fd, slave_fd) = match open_unix_pty(cols, rows) {
        Ok(pair) => pair,
        Err(e) => {
            let _ = poster
                .post_json(
                    &stream_id,
                    "open_ack",
                    &RelayControlMsg {
                        op: "open_ack".into(),
                        stream_id: stream_id.clone(),
                        worker_id: poster.worker_id.clone(),
                        ok: false,
                        error: format!("openpty failed: {e}"),
                        ..Default::default()
                    },
                )
                .await;
            return;
        }
    };

    let mut cmd = tokio::process::Command::new(&shell_path);
    cmd.arg("-l");
    cmd.current_dir(&work_dir);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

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
            let _ = poster
                .post_json(
                    &stream_id,
                    "open_ack",
                    &RelayControlMsg {
                        op: "open_ack".into(),
                        stream_id: stream_id.clone(),
                        worker_id: poster.worker_id.clone(),
                        ok: false,
                        error: "dup PTY slave fd failed".into(),
                        ..Default::default()
                    },
                )
                .await;
            return;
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
            let _ = poster
                .post_json(
                    &stream_id,
                    "open_ack",
                    &RelayControlMsg {
                        op: "open_ack".into(),
                        stream_id: stream_id.clone(),
                        worker_id: poster.worker_id.clone(),
                        ok: false,
                        error: format!("failed to spawn {shell_path}: {e}"),
                        ..Default::default()
                    },
                )
                .await;
            return;
        }
    };

    let child_pgid = child.id().map(|pid| pid as libc::pid_t);

    if poster
        .post_json(
            &stream_id,
            "open_ack",
            &RelayControlMsg {
                op: "open_ack".into(),
                stream_id: stream_id.clone(),
                worker_id: poster.worker_id.clone(),
                ok: true,
                shell: shell_path,
                cwd: work_dir.display().to_string(),
                ..Default::default()
            },
        )
        .await
        .is_err()
    {
        unsafe {
            libc::close(master_fd);
            if let Some(pgid) = child_pgid {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
        let _ = child.kill().await;
        let _ = child.wait().await;
        return;
    }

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
        return;
    }

    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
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

    let (in_tx, mut in_rx) = mpsc::channel::<PtyControlMsg>(64);
    let writer_handle = tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let mut writer = unsafe { std::fs::File::from_raw_fd(write_fd) };
        while let Some(m) = in_rx.blocking_recv() {
            match m {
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
        while let Some(ev) = rx.recv().await {
            match ev {
                RelayInbound::Data(bytes) => {
                    if in_tx.send(PtyControlMsg::Data(bytes)).await.is_err() {
                        break;
                    }
                }
                RelayInbound::Resize { cols, rows } => {
                    let _ = in_tx.send(PtyControlMsg::Resize { cols, rows }).await;
                }
                RelayInbound::Close => break,
                RelayInbound::HalfClose => {}
            }
        }
    });

    let mut recv_done = recv_task;
    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = &mut recv_done => break,
            chunk = out_rx.recv() => {
                match chunk {
                    Some(bytes) => {
                        if poster.post(&stream_id, "data", bytes).await.is_err() {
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

    let _ = poster
        .post_json(
            &stream_id,
            "exit",
            &RelayControlMsg {
                op: "exit".into(),
                stream_id: stream_id.clone(),
                exit_code,
                ..Default::default()
            },
        )
        .await;
    let _ = reader_handle.await;
    let _ = writer_handle.await;
}

#[cfg(not(unix))]
async fn handle_relay_pty(
    msg: RelayControlMsg,
    _rx: mpsc::Receiver<RelayInbound>,
    poster: RelayPoster,
    _cancel: CancellationToken,
) {
    let _ = poster
        .post_json(
            &msg.stream_id,
            "open_ack",
            &RelayControlMsg {
                op: "open_ack".into(),
                stream_id: msg.stream_id.clone(),
                worker_id: poster.worker_id.clone(),
                ok: false,
                error: "PTY relay is currently supported on Unix workers".into(),
                ..Default::default()
            },
        )
        .await;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct WorkerDiagnosticsPayload {
    worker_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    diagnostics_log_path: String,
    diagnostics_line_count: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    diagnostics_truncated: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    diagnostics_jsonl: String,
    runtime_log_line_count: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    runtime_log_truncated: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    runtime_log: String,
}

const DEFAULT_DIAG_MAX_BYTES: usize = 1024 * 1024;
const MAX_DIAG_MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DIAG_TAIL_READ_BYTES: u64 = 16 * 1024 * 1024;
const DIAG_CHUNK_BYTES: usize = 256 * 1024;

async fn handle_relay_diagnostics(msg: RelayControlMsg, poster: RelayPoster) {
    let stream_id = msg.stream_id.clone();
    if poster
        .post_json(
            &stream_id,
            "open_ack",
            &RelayControlMsg {
                op: "open_ack".into(),
                stream_id: stream_id.clone(),
                worker_id: poster.worker_id.clone(),
                ok: true,
                ..Default::default()
            },
        )
        .await
        .is_err()
    {
        return;
    }

    let max_bytes = if msg.max_bytes == 0 {
        DEFAULT_DIAG_MAX_BYTES
    } else {
        msg.max_bytes.min(MAX_DIAG_MAX_BYTES)
    };
    let worker_id = poster.worker_id.clone();
    let session_id = msg.session_id.clone();
    let run_ids = msg.run_ids.clone();
    let since_ms = msg.since_unix_ms;
    let until_ms = msg.until_unix_ms;

    let payload_res = tokio::task::spawn_blocking(move || {
        collect_worker_diagnostics(&worker_id, &session_id, &run_ids, since_ms, until_ms, max_bytes)
    })
    .await;

    match payload_res {
        Ok(payload) => match serde_json::to_vec(&payload) {
            Ok(bytes) => {
                for chunk in bytes.chunks(DIAG_CHUNK_BYTES) {
                    if poster.post(&stream_id, "data", chunk.to_vec()).await.is_err() {
                        break;
                    }
                }
                let _ = poster
                    .post_json(
                        &stream_id,
                        "close",
                        &RelayControlMsg {
                            op: "close".into(),
                            stream_id: stream_id.clone(),
                            ..Default::default()
                        },
                    )
                    .await;
            }
            Err(e) => {
                let _ = poster
                    .post_json(
                        &stream_id,
                        "close",
                        &RelayControlMsg {
                            op: "close".into(),
                            stream_id: stream_id.clone(),
                            error: format!("failed to serialize worker diagnostics: {e}"),
                            ..Default::default()
                        },
                    )
                    .await;
            }
        },
        Err(e) => {
            let _ = poster
                .post_json(
                    &stream_id,
                    "close",
                    &RelayControlMsg {
                        op: "close".into(),
                        stream_id: stream_id.clone(),
                        error: format!("failed to collect worker diagnostics: {e}"),
                        ..Default::default()
                    },
                )
                .await;
        }
    }
}

fn collect_worker_diagnostics(
    worker_id: &str,
    session_id: &str,
    run_ids: &[String],
    since_ms: i64,
    until_ms: i64,
    max_bytes: usize,
) -> WorkerDiagnosticsPayload {
    let mut out = WorkerDiagnosticsPayload {
        worker_id: worker_id.to_string(),
        ..Default::default()
    };

    if let Some(path) = harness_llm::diagnostics::current_log_path() {
        out.diagnostics_log_path = path.display().to_string();
        let (jsonl, count, truncated) =
            read_filtered_jsonl(&path, session_id, run_ids, since_ms, until_ms, max_bytes);
        out.diagnostics_jsonl = jsonl;
        out.diagnostics_line_count = count;
        out.diagnostics_truncated = truncated;
    }

    let (runtime_log, runtime_count, runtime_truncated) =
        crate::runtime_log::snapshot(since_ms, until_ms, max_bytes);
    out.runtime_log = runtime_log;
    out.runtime_log_line_count = runtime_count;
    out.runtime_log_truncated = runtime_truncated;

    out
}

fn read_filtered_jsonl(
    path: &std::path::Path,
    session_id: &str,
    run_ids: &[String],
    since_ms: i64,
    until_ms: i64,
    max_bytes: usize,
) -> (String, usize, bool) {
    use std::io::{BufRead, BufReader, Seek, SeekFrom};

    let Ok(mut file) = std::fs::File::open(path) else {
        return (String::new(), 0, false);
    };
    let mut tail_truncated = false;
    if let Ok(meta) = file.metadata() {
        if meta.len() > MAX_DIAG_TAIL_READ_BYTES {
            if file
                .seek(SeekFrom::Start(meta.len() - MAX_DIAG_TAIL_READ_BYTES))
                .is_ok()
            {
                tail_truncated = true;
            }
        }
    }

    let mut reader = BufReader::with_capacity(64 * 1024, file);
    if tail_truncated {
        let mut discard = String::new();
        let _ = reader.read_line(&mut discard);
    }

    let run_set: std::collections::HashSet<&str> = run_ids.iter().map(String::as_str).collect();
    let mut matched: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut total_bytes = 0usize;
    let mut truncated = tail_truncated;
    let mut line_buf = String::new();

    loop {
        line_buf.clear();
        match reader.read_line(&mut line_buf) {
            Ok(0) => break,
            Ok(_) => {
                let line = line_buf.trim_end_matches(|c| c == '\n' || c == '\r');
                if line.is_empty() {
                    continue;
                }
                if matches_diag_jsonl_line(line, session_id, &run_set, since_ms, until_ms) {
                    let len = line.len() + 1;
                    matched.push_back(line.to_string());
                    total_bytes += len;
                    while total_bytes > max_bytes && matched.len() > 1 {
                        if let Some(old) = matched.pop_front() {
                            total_bytes = total_bytes.saturating_sub(old.len() + 1);
                            truncated = true;
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }

    let count = matched.len();
    if count == 0 {
        return (String::new(), 0, truncated);
    }
    let mut joined = matched.into_iter().collect::<Vec<_>>().join("\n");
    joined.push('\n');
    (joined, count, truncated)
}

#[derive(Deserialize)]
struct DiagJsonlProbe {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    run_id: String,
    #[serde(default)]
    ts_unix_ms: i64,
}

fn matches_diag_jsonl_line(
    line: &str,
    session_id: &str,
    run_set: &std::collections::HashSet<&str>,
    since_ms: i64,
    until_ms: i64,
) -> bool {
    let Ok(probe) = serde_json::from_str::<DiagJsonlProbe>(line) else {
        return false;
    };
    if !session_id.is_empty() && probe.session_id == session_id {
        return true;
    }
    if !probe.run_id.is_empty() && run_set.contains(probe.run_id.as_str()) {
        return true;
    }
    if probe.session_id.is_empty() && probe.run_id.is_empty() && probe.ts_unix_ms > 0 {
        if (since_ms <= 0 || probe.ts_unix_ms >= since_ms)
            && (until_ms <= 0 || probe.ts_unix_ms <= until_ms)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diag_jsonl_filter_matches_session_run_and_window() {
        let mut run_set = std::collections::HashSet::new();
        run_set.insert("run-1");
        assert!(matches_diag_jsonl_line(
            r#"{"session_id":"sess-1","ts_unix_ms":100}"#, 
            "sess-1",
            &run_set,
            500,
            900
        ));
        assert!(matches_diag_jsonl_line(
            r#"{"run_id":"run-1","ts_unix_ms":100}"#, 
            "sess-1",
            &run_set,
            500,
            900
        ));
        assert!(matches_diag_jsonl_line(
            r#"{"event":"tunnel_closed","ts_unix_ms":700}"#, 
            "sess-1",
            &run_set,
            500,
            900
        ));
        assert!(!matches_diag_jsonl_line(
            r#"{"session_id":"sess-other","ts_unix_ms":700}"#, 
            "sess-1",
            &run_set,
            500,
            900
        ));
    }

    #[test]
    fn relay_frame_decoder_handles_split_and_multiple_frames() -> Result<()> {
        let mut dec = RelayFrameDecoder::default();
        let mut raw = Vec::new();
        raw.push(RELAY_WIRE_KEEPALIVE);
        raw.extend_from_slice(&0u32.to_be_bytes());
        raw.push(RELAY_WIRE_DATA);
        raw.extend_from_slice(&5u32.to_be_bytes());
        raw.extend_from_slice(b"hello");

        dec.push(&raw[..3]);
        assert!(dec.next_frame()?.is_none());
        dec.push(&raw[3..8]);
        assert_eq!(dec.next_frame()?, Some((RELAY_WIRE_KEEPALIVE, vec![])));
        assert!(dec.next_frame()?.is_none());
        dec.push(&raw[8..]);
        assert_eq!(dec.next_frame()?, Some((RELAY_WIRE_DATA, b"hello".to_vec())));
        assert!(dec.next_frame()?.is_none());
        Ok(())
    }
}
