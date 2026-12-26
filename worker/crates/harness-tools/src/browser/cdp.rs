use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot, Mutex};
use uuid::Uuid;

use harness_proto::harness::v1::BrowserCapabilities;

/// Appends a timestamped diagnostic line to `~/.harness/logs/browser-debug.log`.
pub fn append_browser_debug_log(msg: &str) {
    use std::io::Write as _;
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let dir = PathBuf::from(home).join(".harness").join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("browser-debug.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ms}] {msg}");
    }
}

#[derive(Debug, Clone)]
pub struct CdpError(pub String);

impl std::fmt::Display for CdpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CdpError {}

#[derive(Debug, Clone)]
pub enum CdpIncoming {
    Response {
        id: u64,
        result: Value,
        error: Option<String>,
    },
    Event {
        method: String,
        params: Value,
        session_id: Option<String>,
    },
}

pub fn decode_cdp(data: &[u8]) -> Option<CdpIncoming> {
    let val: Value = serde_json::from_slice(data).ok()?;
    let obj = val.as_object()?;
    if let Some(id) = obj.get("id").and_then(Value::as_u64) {
        let error = obj.get("error").and_then(Value::as_object).map(|err| {
            let mut msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("CDP error")
                .to_string();
            if let Some(detail) = err.get("data").and_then(Value::as_str) {
                if !detail.is_empty() {
                    msg.push_str(": ");
                    msg.push_str(detail);
                }
            }
            msg
        });
        let result = obj.get("result").cloned().unwrap_or_else(|| json!({}));
        return Some(CdpIncoming::Response { id, result, error });
    }
    let method = obj.get("method").and_then(Value::as_str)?.to_string();
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));
    let session_id = obj
        .get("sessionId")
        .and_then(Value::as_str)
        .map(String::from);
    Some(CdpIncoming::Event {
        method,
        params,
        session_id,
    })
}

/// Chrome writes "<port>\n/devtools/browser/<id>" to `<user-data-dir>/DevToolsActivePort`.
pub fn parse_devtools_active_port(text: &str) -> Option<(u16, String)> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let port: u16 = lines.next()?.parse().ok()?;
    if port == 0 {
        return None;
    }
    let path = lines.next()?;
    if !path.starts_with("/devtools/browser/") {
        return None;
    }
    Some((port, path.to_string()))
}

// MARK: - Minimal RFC 3174 SHA-1 for WebSocket Sec-WebSocket-Accept handshake

fn sha1_digest(data: &[u8]) -> [u8; 20] {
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
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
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
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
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

// MARK: - RFC 6455 WebSocket Framing (localhost CDP)

const MAX_WS_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

async fn write_ws_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0F)); // FIN=1
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8));
    } else if len <= 0xFFFF {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask_bytes = Uuid::new_v4();
    let mask = &mask_bytes.as_bytes()[..4];
    header.extend_from_slice(mask);

    let mut masked = Vec::with_capacity(len);
    for (i, &b) in payload.iter().enumerate() {
        masked.push(b ^ mask[i & 3]);
    }
    writer.write_all(&header).await?;
    writer.write_all(&masked).await?;
    writer.flush().await
}

enum WsMessage {
    Text(Vec<u8>),
    Ping(Vec<u8>),
    Close,
}

async fn read_ws_message<R: AsyncReadExt + Unpin>(reader: &mut R) -> std::io::Result<WsMessage> {
    let mut assembled: Vec<u8> = Vec::new();
    let mut in_continuation = false;
    loop {
        let mut h = [0u8; 2];
        reader.read_exact(&mut h).await?;
        let fin = (h[0] & 0x80) != 0;
        let opcode = h[0] & 0x0F;
        let masked = (h[1] & 0x80) != 0;
        let len_code = h[1] & 0x7F;
        let payload_len: usize = match len_code {
            0..=125 => usize::from(len_code),
            126 => {
                let mut b = [0u8; 2];
                reader.read_exact(&mut b).await?;
                usize::from(u16::from_be_bytes(b))
            }
            _ => {
                let mut b = [0u8; 8];
                reader.read_exact(&mut b).await?;
                usize::try_from(u64::from_be_bytes(b)).map_err(|_| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too large")
                })?
            }
        };
        if assembled.len().saturating_add(payload_len) > MAX_WS_MESSAGE_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "WebSocket message exceeds 64 MiB limit",
            ));
        }
        let mask = if masked {
            let mut m = [0u8; 4];
            reader.read_exact(&mut m).await?;
            Some(m)
        } else {
            None
        };
        let mut payload = vec![0u8; payload_len];
        reader.read_exact(&mut payload).await?;
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i & 3];
            }
        }

        match opcode {
            0x8 => return Ok(WsMessage::Close),
            0x9 => return Ok(WsMessage::Ping(payload)),
            0xA => continue, // Pong
            0x1 | 0x2 => {
                if fin && !in_continuation {
                    return Ok(WsMessage::Text(payload));
                }
                in_continuation = true;
                assembled.extend_from_slice(&payload);
                if fin {
                    return Ok(WsMessage::Text(assembled));
                }
            }
            0x0 => {
                assembled.extend_from_slice(&payload);
                if fin {
                    return Ok(WsMessage::Text(assembled));
                }
            }
            _ => continue,
        }
    }
}

// MARK: - CDP Connection

enum OutboundWs {
    Text(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>>>;

pub struct CdpConnection {
    next_id: AtomicU64,
    closed: Arc<AtomicBool>,
    pending: PendingMap,
    out_tx: mpsc::Sender<OutboundWs>,
}

impl CdpConnection {
    pub async fn connect<F, G>(
        ws_url: &str,
        on_event: F,
        on_close: G,
    ) -> Result<Arc<Self>, CdpError>
    where
        F: Fn(String, Value, Option<String>) + Send + Sync + 'static,
        G: Fn() + Send + Sync + 'static,
    {
        let parsed = reqwest::Url::parse(ws_url)
            .map_err(|e| CdpError(format!("无效的 CDP 地址 {ws_url}: {e}")))?;
        let host = parsed.host_str().unwrap_or("127.0.0.1");
        let port = parsed
            .port()
            .ok_or_else(|| CdpError("CDP 地址缺少端口".to_string()))?;
        let path_and_query = match parsed.query() {
            Some(q) => format!("{}?{q}", parsed.path()),
            None => parsed.path().to_string(),
        };

        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|e| CdpError(format!("无法连接浏览器调试端口 {host}:{port}: {e}")))?;
        let _ = stream.set_nodelay(true);

        let nonce = Uuid::new_v4();
        let ws_key = base64::engine::general_purpose::STANDARD.encode(nonce.as_bytes());
        let expected_accept = base64::engine::general_purpose::STANDARD.encode(sha1_digest(
            format!("{ws_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        ));

        let handshake = format!(
            "GET {path_and_query} HTTP/1.1\r\n\
             Host: {host}:{port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .await
            .map_err(|e| CdpError(format!("CDP WebSocket 握手发送失败: {e}")))?;

        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .await
            .map_err(|e| CdpError(format!("CDP WebSocket 握手响应读取失败: {e}")))?;
        if !status_line.contains(" 101 ") {
            return Err(CdpError(format!(
                "CDP WebSocket 握手被拒绝: {}",
                status_line.trim()
            )));
        }
        let mut accept_ok = false;
        loop {
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .await
                .map_err(|e| CdpError(format!("CDP 握手头读取失败: {e}")))?;
            if line == "\r\n" || line == "\n" || line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                    && v.trim() == expected_accept
                {
                    accept_ok = true;
                }
            }
        }
        if !accept_ok {
            return Err(CdpError("CDP WebSocket Sec-WebSocket-Accept 校验失败".to_string()));
        }

        let (out_tx, mut out_rx) = mpsc::channel::<OutboundWs>(256);
        let closed = Arc::new(AtomicBool::new(false));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));

        let conn = Arc::new(Self {
            next_id: AtomicU64::new(1),
            closed: Arc::clone(&closed),
            pending: Arc::clone(&pending),
            out_tx: out_tx.clone(),
        });

        // Writer task
        tokio::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                let res = match msg {
                    OutboundWs::Text(bytes) => write_ws_frame(&mut write_half, 0x1, &bytes).await,
                    OutboundWs::Pong(bytes) => write_ws_frame(&mut write_half, 0xA, &bytes).await,
                    OutboundWs::Close => {
                        let _ = write_ws_frame(&mut write_half, 0x8, &[]).await;
                        break;
                    }
                };
                if let Err(e) = res {
                    tracing::warn!(error = %e, kind = ?e.kind(), "CDP WebSocket writer error");
                    break;
                }
            }
        });

        // Reader task
        let pending_reader = Arc::clone(&pending);
        let closed_reader = Arc::clone(&closed);
        let out_tx_reader = out_tx.clone();
        tokio::spawn(async move {
            loop {
                match read_ws_message(&mut reader).await {
                    Ok(WsMessage::Text(bytes)) => {
                        if let Some(incoming) = decode_cdp(&bytes) {
                            match incoming {
                                CdpIncoming::Response { id, result, error } => {
                                    let waiter = pending_reader.lock().await.remove(&id);
                                    if let Some(tx) = waiter {
                                        let _ = match error {
                                            Some(err) => tx.send(Err(CdpError(err))),
                                            None => tx.send(Ok(result)),
                                        };
                                    }
                                }
                                CdpIncoming::Event {
                                    method,
                                    params,
                                    session_id,
                                } => {
                                    on_event(method, params, session_id);
                                }
                            }
                        }
                    }
                    Ok(WsMessage::Ping(payload)) => {
                        let _ = out_tx_reader.try_send(OutboundWs::Pong(payload));
                    }
                    Ok(WsMessage::Close) => {
                        tracing::warn!("CDP WebSocket received Close frame from Chromium");
                        append_browser_debug_log("CDP WebSocket received Close frame from Chromium");
                        break;
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, kind = ?e.kind(), "CDP WebSocket reader exited with error");
                        append_browser_debug_log(&format!("CDP WebSocket reader exited with error: {e} (kind={:?})", e.kind()));
                        break;
                    }
                }
            }
            let was_closed = closed_reader.swap(true, Ordering::SeqCst);
            let drained: Vec<_> = pending_reader.lock().await.drain().collect();
            for (_, tx) in drained {
                let _ = tx.send(Err(CdpError("浏览器连接已断开".to_string())));
            }
            if !was_closed {
                on_close();
            }
        });

        Ok(conn)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub async fn send(
        &self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        if self.is_closed() {
            return Err(CdpError("浏览器连接已断开".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mut payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let (Some(sid), Some(obj)) = (session_id, payload.as_object_mut()) {
            obj.insert("sessionId".to_string(), json!(sid));
        }
        let bytes = serde_json::to_vec(&payload)
            .map_err(|e| CdpError(format!("序列化 CDP 请求失败: {e}")))?;

        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if self.out_tx.send(OutboundWs::Text(bytes)).await.is_err() {
            self.pending.lock().await.remove(&id);
            return Err(CdpError("浏览器连接已断开".to_string()));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(CdpError("浏览器连接已断开".to_string())),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(CdpError(format!("浏览器响应超时：{method}")))
            }
        }
    }

    /// Enqueues a CDP command onto the WebSocket writer in strict FIFO order without waiting
    /// for Chrome's response round-trip (used for low-latency interactive mouse/keyboard input).
    pub async fn send_nowait(
        &self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
    ) -> Result<(), CdpError> {
        if self.is_closed() {
            return Err(CdpError("浏览器连接已断开".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mut payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let (Some(sid), Some(obj)) = (session_id, payload.as_object_mut()) {
            obj.insert("sessionId".to_string(), json!(sid));
        }
        let bytes = serde_json::to_vec(&payload)
            .map_err(|e| CdpError(format!("序列化 CDP 请求失败: {e}")))?;
        self.out_tx
            .send(OutboundWs::Text(bytes))
            .await
            .map_err(|_| CdpError("浏览器连接已断开".to_string()))
    }

    pub async fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.out_tx.send(OutboundWs::Close).await;
        let drained: Vec<_> = self.pending.lock().await.drain().collect();
        for (_, tx) in drained {
            let _ = tx.send(Err(CdpError("浏览器连接已关闭".to_string())));
        }
    }
}

// MARK: - Launching & Probing Chromium

pub struct BrowserLauncher;

impl BrowserLauncher {
    pub fn default_profile_dir() -> PathBuf {
        if let Ok(explicit) = std::env::var("HARNESS_BROWSER_PROFILE_DIR") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home)
            .join(".harness")
            .join("browser")
            .join("profile-default")
    }

    pub fn chrome_for_testing_dir() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home)
            .join(".harness")
            .join("browser")
            .join("chrome-for-testing")
    }

    pub fn candidates() -> Vec<PathBuf> {
        let mut list = Vec::new();
        if let Ok(explicit) = std::env::var("HARNESS_BROWSER_EXECUTABLE") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                list.push(PathBuf::from(trimmed));
            }
        }
        if cfg!(target_os = "macos") {
            let home = std::env::var("HOME").unwrap_or_default();
            for base in ["/Applications".to_string(), format!("{home}/Applications")] {
                list.push(PathBuf::from(format!(
                    "{base}/Google Chrome.app/Contents/MacOS/Google Chrome"
                )));
                list.push(PathBuf::from(format!(
                    "{base}/Chromium.app/Contents/MacOS/Chromium"
                )));
                list.push(PathBuf::from(format!(
                    "{base}/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"
                )));
                list.push(PathBuf::from(format!(
                    "{base}/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary"
                )));
                list.push(PathBuf::from(format!(
                    "{base}/Brave Browser.app/Contents/MacOS/Brave Browser"
                )));
            }
            let cft = Self::chrome_for_testing_dir();
            for arch in ["mac-arm64", "mac-x64"] {
                list.push(cft.join(format!(
                    "chrome-{arch}/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
                )));
            }
        } else {
            for bin in [
                "/usr/bin/google-chrome",
                "/usr/bin/google-chrome-stable",
                "/usr/bin/chromium",
                "/usr/bin/chromium-browser",
                "/usr/bin/microsoft-edge",
                "/usr/bin/brave-browser",
                "/snap/bin/chromium",
            ] {
                list.push(PathBuf::from(bin));
            }
            let cft = Self::chrome_for_testing_dir();
            list.push(cft.join("chrome-linux64/chrome"));
        }
        list
    }

    pub fn find_executable() -> Option<PathBuf> {
        for cand in Self::candidates() {
            if is_executable(&cand) {
                return Some(cand);
            }
        }
        // Fallback: PATH lookup for Linux / custom installs.
        if let Ok(path_var) = std::env::var("PATH") {
            for name in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
            ] {
                for dir in std::env::split_paths(&path_var) {
                    let cand = dir.join(name);
                    if is_executable(&cand) {
                        return Some(cand);
                    }
                }
            }
        }
        None
    }

    pub fn probe_capabilities() -> BrowserCapabilities {
        if let Ok(cdp_url) = std::env::var("HARNESS_BROWSER_CDP_URL") {
            if !cdp_url.trim().is_empty() {
                return BrowserCapabilities {
                    available: true,
                    executable_name: "External CDP".to_string(),
                    detail: "通过 HARNESS_BROWSER_CDP_URL 配置了外部 CDP 端点".to_string(),
                };
            }
        }
        match Self::find_executable() {
            Some(path) => {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Chromium")
                    .to_string();
                BrowserCapabilities {
                    available: true,
                    executable_name: name,
                    detail: path.display().to_string(),
                }
            }
            None => BrowserCapabilities {
                available: false,
                executable_name: String::new(),
                detail: "未在工作节点检测到 Chrome / Chromium / Edge，可安装 Chromium 或设置 HARNESS_BROWSER_EXECUTABLE".to_string(),
            },
        }
    }

    pub fn launch_arguments(user_data_dir: &Path, headless: bool) -> Vec<String> {
        let mut args = vec![
            "--remote-debugging-port=0".to_string(),
            "--remote-allow-origins=*".to_string(),
            format!("--user-data-dir={}", user_data_dir.display()),
            "--no-first-run".to_string(),
            "--no-default-browser-check".to_string(),
            "--disable-blink-features=AutomationControlled".to_string(),
            "--disable-background-timer-throttling".to_string(),
            "--disable-backgrounding-occluded-windows".to_string(),
            "--disable-renderer-backgrounding".to_string(),
            "--window-size=1280,860".to_string(),
            "--lang=zh-CN".to_string(),
            "--restore-last-session".to_string(),
            "--enable-logging=stderr".to_string(),
            "--vmodule=*lifetime*=2,*shutdown*=2,*app_controller*=2,keep_alive_registry=1,profile_manager=1".to_string(),
        ];
        if headless {
            args.push("--headless=new".to_string());
        }
        if cfg!(target_os = "linux") && std::env::var("HARNESS_BROWSER_NO_SANDBOX").ok().as_deref() == Some("1")
        {
            args.push("--no-sandbox".to_string());
        }
        args.push("about:blank".to_string());
        args
    }

    pub fn browser_endpoint(user_data_dir: &Path) -> Option<String> {
        let text = std::fs::read_to_string(user_data_dir.join("DevToolsActivePort")).ok()?;
        let (port, path) = parse_devtools_active_port(&text)?;
        Some(format!("ws://127.0.0.1:{port}{path}"))
    }

    pub async fn is_alive(endpoint: &str) -> bool {
        let Ok(parsed) = reqwest::Url::parse(endpoint) else {
            return false;
        };
        let Some(port) = parsed.port() else {
            return false;
        };
        let url = format!("http://127.0.0.1:{port}/json/version");
        let Ok(client) = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(1500))
            .build()
        else {
            return false;
        };
        let Ok(resp) = client.get(&url).send().await else {
            return false;
        };
        if !resp.status().is_success() {
            return false;
        }
        let Ok(val) = resp.json::<Value>().await else {
            return false;
        };
        val.get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .is_some_and(|ws| ws.ends_with(parsed.path()))
    }

    /// Reuses a live Chrome on this profile, else launches one and waits for `DevToolsActivePort`.
    pub async fn launch(
        executable: &Path,
        user_data_dir: &Path,
        headless: bool,
    ) -> Result<(Option<Child>, String), CdpError> {
        std::fs::create_dir_all(user_data_dir)
            .map_err(|e| CdpError(format!("无法创建浏览器配置目录: {e}")))?;

        if let Some(endpoint) = Self::browser_endpoint(user_data_dir) {
            if Self::is_alive(&endpoint).await {
                tracing::info!(endpoint = %endpoint, "Reusing live Chromium instance");
                append_browser_debug_log(&format!("Reusing live Chromium instance endpoint={endpoint}"));
                return Ok((None, endpoint));
            }
        }
        let _ = std::fs::remove_file(user_data_dir.join("DevToolsActivePort"));

        let mut cmd = tokio::process::Command::new(executable);
        cmd.args(Self::launch_arguments(user_data_dir, headless))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| CdpError(format!("启动浏览器失败（{}）：{e}", executable.display())))?;
        let child_pid = child.id();
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.contains("chrome/updater/") {
                        continue;
                    }
                    append_browser_debug_log(&format!("[chrome_stderr pid={child_pid:?}] {trimmed}"));
                    if !trimmed.contains("cv_display_link_mac.mm") {
                        tracing::warn!(target: "chrome_stderr", pid = ?child_pid, "{trimmed}");
                    }
                }
            });
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while tokio::time::Instant::now() < deadline {
            if let Some(endpoint) = Self::browser_endpoint(user_data_dir) {
                tracing::info!(pid = ?child_pid, executable = %executable.display(), endpoint = %endpoint, "Launched Chromium instance");
                append_browser_debug_log(&format!("Launched Chromium pid={child_pid:?} exe={} endpoint={endpoint}", executable.display()));
                return Ok((Some(child), endpoint));
            }
            if let Ok(Some(status)) = child.try_wait() {
                tracing::warn!(pid = ?child_pid, status = ?status, "Chromium exited before writing DevToolsActivePort");
                append_browser_debug_log(&format!("Chromium exited before DevToolsActivePort pid={child_pid:?} status={status:?}"));
                break;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let _ = child.kill().await;
        Err(CdpError(format!(
            "浏览器启动失败（未拿到调试端口）：{}",
            executable.display()
        )))
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
