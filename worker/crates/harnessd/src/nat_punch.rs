use std::collections::{HashMap, HashSet};
use std::io::IoSliceMut;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket as StdUdpSocket};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use anyhow::{Context as AnyhowContext, Result};
use futures_util::future::join_all;
use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, Runtime, TokioRuntime, UdpPoller};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Magic cookie defined by RFC 5389 (STUN).
pub const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const STUN_ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// 8-byte prefix for lightweight UDP NAT hole-punching packets.
/// Byte 0 ('H' = 0x48) has bit 7 = 0 (not QUIC long header) and differs from STUN (0x00/0x01),
/// and is stripped before packets ever reach `quinn`.
pub const PUNCH_MAGIC: &[u8; 8] = b"HGPUNCH1";

const DEFAULT_STUN_SERVERS: &[&str] = &[
    "stun.miwifi.com:3478",
    "stun.qq.com:3478",
    "stun.chat.bilibili.com:3478",
    "stun.cloudflare.com:3478",
    "stun.l.google.com:19302",
];

type StunWaiters = Arc<Mutex<HashMap<[u8; 12], oneshot::Sender<SocketAddr>>>>;

/// Wraps `quinn`'s native `AsyncUdpSocket` so RFC 5389 STUN discovery and `HGPUNCH1`
/// NAT hole-punching share the exact same OS UDP socket (and therefore the exact same
/// NAT port mapping) as the QUIC server endpoint.
#[derive(Debug)]
pub struct NatPunchSocket {
    inner: Arc<dyn AsyncUdpSocket>,
    raw_tx: Arc<tokio::net::UdpSocket>,
    stun_waiters: StunWaiters,
    reflexive_addr: Arc<RwLock<Option<(SocketAddr, Instant)>>>,
    active_punches: Arc<Mutex<HashSet<SocketAddr>>>,
    warned_stun_failure: AtomicBool,
}

impl NatPunchSocket {
    pub fn bind(bind_addr: SocketAddr) -> Result<Arc<Self>> {
        let std_sock = StdUdpSocket::bind(bind_addr)
            .with_context(|| format!("bind UDP socket on {bind_addr}"))?;
        let raw_clone = std_sock
            .try_clone()
            .context("clone UDP socket for STUN/NAT punch")?;
        raw_clone
            .set_nonblocking(true)
            .context("set cloned UDP socket nonblocking")?;
        let raw_tx = Arc::new(
            tokio::net::UdpSocket::from_std(raw_clone)
                .context("wrap cloned UDP socket in tokio")?,
        );
        let runtime = TokioRuntime;
        let inner = runtime
            .wrap_udp_socket(std_sock)
            .context("wrap UDP socket for quinn")?;
        Ok(Arc::new(Self {
            inner,
            raw_tx,
            stun_waiters: Arc::new(Mutex::new(HashMap::new())),
            reflexive_addr: Arc::new(RwLock::new(None)),
            active_punches: Arc::new(Mutex::new(HashSet::new())),
            warned_stun_failure: AtomicBool::new(false),
        }))
    }

    pub fn cached_reflexive_addr(&self) -> Option<SocketAddr> {
        self.reflexive_addr
            .read()
            .ok()
            .and_then(|g| g.map(|(addr, _)| addr))
    }

    pub fn reflexive_addr_age(&self) -> Option<Duration> {
        self.reflexive_addr
            .read()
            .ok()
            .and_then(|g| g.map(|(_, at)| at.elapsed()))
    }

    /// Queries configured public STUN servers concurrently on this exact UDP socket and
    /// updates the cached external reflexive `ip:port` mapping.
    pub async fn refresh_stun(self: &Arc<Self>, timeout: Duration) -> Option<SocketAddr> {
        let servers = configured_stun_servers();
        let lookups = servers.into_iter().map(|host| async move {
            tokio::time::timeout(Duration::from_millis(500), tokio::net::lookup_host(&host))
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|mut addrs| addrs.find(SocketAddr::is_ipv4))
        });
        let mut resolved: Vec<SocketAddr> = Vec::new();
        for addr in join_all(lookups).await.into_iter().flatten() {
            if !resolved.contains(&addr) {
                resolved.push(addr);
            }
        }
        if resolved.is_empty() {
            return self.cached_reflexive_addr();
        }

        let mut requests: Vec<(SocketAddr, [u8; 12], [u8; 20])> = Vec::with_capacity(resolved.len());
        let (done_tx, mut done_rx) = tokio::sync::mpsc::channel::<SocketAddr>(resolved.len());
        for server_addr in resolved {
            let tx_id = random_tx_id();
            let req = build_stun_binding_request(tx_id);
            let (otx, orx) = oneshot::channel::<SocketAddr>();
            if let Ok(mut waiters) = self.stun_waiters.lock() {
                waiters.insert(tx_id, otx);
            }
            let _ = self.raw_tx.send_to(&req, server_addr).await;
            requests.push((server_addr, tx_id, req));
            let done_cl = done_tx.clone();
            tokio::spawn(async move {
                if let Ok(mapped) = orx.await {
                    let _ = done_cl.send(mapped).await;
                }
            });
        }
        drop(done_tx);

        let first_wait = timeout.min(Duration::from_millis(280));
        let mut discovered = tokio::time::timeout(first_wait, done_rx.recv())
            .await
            .ok()
            .flatten();

        if discovered.is_none() && timeout > first_wait {
            for (server_addr, _, req) in &requests {
                let _ = self.raw_tx.send_to(req, *server_addr).await;
            }
            let remaining = timeout.saturating_sub(first_wait);
            discovered = tokio::time::timeout(remaining, done_rx.recv())
                .await
                .ok()
                .flatten();
        }

        if let Ok(mut waiters) = self.stun_waiters.lock() {
            for (_, id, _) in &requests {
                waiters.remove(id);
            }
        }

        if let Some(mapped) = discovered {
            let prev = self.cached_reflexive_addr();
            if let Ok(mut guard) = self.reflexive_addr.write() {
                *guard = Some((mapped, Instant::now()));
            }
            self.warned_stun_failure.store(false, Ordering::Relaxed);
            if prev != Some(mapped) {
                tracing::info!("STUN discovered worker public UDP endpoint: {mapped}");
            } else {
                tracing::debug!("STUN refreshed worker public UDP endpoint: {mapped}");
            }
            return Some(mapped);
        }
        let cached = self.cached_reflexive_addr();
        if cached.is_none() && !self.warned_stun_failure.swap(true, Ordering::Relaxed) {
            tracing::warn!("STUN discovery timed out on all configured STUN servers; relying on advertised addresses");
        }
        cached
    }

    /// Sends `HGPUNCH1` UDP datagrams from the shared QUIC socket toward candidate client
    /// addresses to open and hold outbound NAT pinholes across high-RTT control planes,
    /// stopping per target immediately once any inbound packet arrives from that client.
    pub async fn punch_targets(self: &Arc<Self>, client_addrs: &[String]) {
        let parsed: Vec<SocketAddr> = client_addrs
            .iter()
            .filter_map(|raw| raw.trim().parse::<SocketAddr>().ok())
            .filter(|addr| addr.port() > 0 && !addr.ip().is_loopback() && !addr.ip().is_unspecified())
            .take(8)
            .collect();
        let has_public = parsed.iter().any(|a| !is_private_ip(a.ip()));
        let targets: Vec<SocketAddr> = parsed
            .into_iter()
            .filter(|a| !has_public || !is_private_ip(a.ip()))
            .collect();
        if targets.is_empty() {
            return;
        }
        if let Ok(mut active) = self.active_punches.lock() {
            for addr in &targets {
                active.insert(*addr);
            }
        }
        let pkt = build_punch_packet();
        // Send first volley immediately before replying nat_punch_ack so the NAT mapping is open.
        for addr in &targets {
            let _ = self.raw_tx.send_to(&pkt, addr).await;
        }
        let raw_tx = Arc::clone(&self.raw_tx);
        let active_punches = Arc::clone(&self.active_punches);
        tokio::spawn(async move {
            for _ in 0..24 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let remaining: Vec<SocketAddr> = match active_punches.lock() {
                    Ok(guard) => targets
                        .iter()
                        .copied()
                        .filter(|a| guard.contains(a))
                        .collect(),
                    Err(_) => break,
                };
                if remaining.is_empty() {
                    break;
                }
                for addr in &remaining {
                    let _ = raw_tx.send_to(&pkt, addr).await;
                }
            }
            if let Ok(mut guard) = active_punches.lock() {
                for addr in &targets {
                    guard.remove(addr);
                }
            }
        });
    }

    /// Periodically refreshes STUN every 25s to keep the NAT UDP mapping alive.
    pub fn spawn_keepalive(self: &Arc<Self>, shutdown: CancellationToken) {
        let sock = Arc::clone(self);
        tokio::spawn(async move {
            let _ = sock.refresh_stun(Duration::from_millis(1200)).await;
            let mut ticker = tokio::time::interval(Duration::from_secs(25));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await; // consume immediate first tick
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = ticker.tick() => {
                        let _ = sock.refresh_stun(Duration::from_millis(1200)).await;
                    }
                }
            }
        });
    }
}

impl AsyncUdpSocket for NatPunchSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.inner.clone().create_io_poller()
    }

    fn try_send(&self, transmit: &Transmit) -> std::io::Result<()> {
        self.inner.try_send(transmit)
    }

    fn poll_recv(
        &self,
        cx: &mut Context,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<std::io::Result<usize>> {
        loop {
            match self.inner.poll_recv(cx, bufs, meta) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => return Poll::Ready(Ok(0)),
                Poll::Ready(Ok(n)) => {
                    let mut out = 0usize;
                    for i in 0..n {
                        let len = meta[i].len.min(bufs[i].len());
                        let data = &bufs[i][..len];
                        if is_stun_packet(data) {
                            if let Some((tx_id, mapped)) = parse_stun_binding_response(data) {
                                if let Ok(mut waiters) = self.stun_waiters.lock() {
                                    if let Some(tx) = waiters.remove(&tx_id) {
                                        let _ = tx.send(mapped);
                                    }
                                }
                            }
                            continue;
                        }
                        if is_punch_packet(data) {
                            if let Ok(mut active) = self.active_punches.lock() {
                                active.remove(&meta[i].addr);
                            }
                            tracing::debug!(
                                "Intercepted NAT hole-punch packet from {}",
                                meta[i].addr
                            );
                            continue;
                        }
                        if let Ok(mut active) = self.active_punches.lock() {
                            active.remove(&meta[i].addr);
                        }
                        if out != i {
                            let (left, right) = bufs.split_at_mut(i);
                            if len <= left[out].len() {
                                left[out][..len].copy_from_slice(&right[0][..len]);
                                meta[out] = meta[i];
                                out += 1;
                            }
                        } else {
                            out += 1;
                        }
                    }
                    if out > 0 {
                        return Poll::Ready(Ok(out));
                    }
                    // All datagrams in this batch were STUN/punch packets; poll again for QUIC traffic.
                }
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.inner.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn configured_stun_servers() -> Vec<String> {
    if let Ok(raw) = std::env::var("HARNESS_STUN_SERVERS") {
        let custom: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if !custom.is_empty() {
            return custom;
        }
    }
    DEFAULT_STUN_SERVERS.iter().map(|s| (*s).to_string()).collect()
}

fn random_tx_id() -> [u8; 12] {
    let bytes = uuid::Uuid::new_v4();
    let mut tx_id = [0u8; 12];
    tx_id.copy_from_slice(&bytes.as_bytes()[..12]);
    tx_id
}

pub fn build_punch_packet() -> [u8; 16] {
    let mut pkt = [0u8; 16];
    pkt[..8].copy_from_slice(PUNCH_MAGIC);
    let nonce = uuid::Uuid::new_v4();
    pkt[8..16].copy_from_slice(&nonce.as_bytes()[..8]);
    pkt
}

pub fn is_punch_packet(buf: &[u8]) -> bool {
    buf.len() >= PUNCH_MAGIC.len() && &buf[..PUNCH_MAGIC.len()] == PUNCH_MAGIC
}

pub fn is_stun_packet(buf: &[u8]) -> bool {
    buf.len() >= 20
        && (buf[0] & 0xC0) == 0
        && u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) == STUN_MAGIC_COOKIE
}

pub fn build_stun_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut buf = [0u8; 20];
    buf[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    buf[2..4].copy_from_slice(&0u16.to_be_bytes());
    buf[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    buf[8..20].copy_from_slice(&tx_id);
    buf
}

pub fn parse_stun_binding_response(buf: &[u8]) -> Option<([u8; 12], SocketAddr)> {
    if !is_stun_packet(buf) {
        return None;
    }
    let msg_type = u16::from_be_bytes([buf[0], buf[1]]);
    if msg_type != STUN_BINDING_SUCCESS {
        return None;
    }
    let msg_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    if 20 + msg_len > buf.len() {
        return None;
    }
    let mut tx_id = [0u8; 12];
    tx_id.copy_from_slice(&buf[8..20]);

    let mut mapped_fallback: Option<SocketAddr> = None;
    let mut pos = 20usize;
    let end = 20 + msg_len;
    while pos + 4 <= end {
        let attr_type = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
        let attr_len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
        pos += 4;
        if pos + attr_len > end {
            break;
        }
        let val = &buf[pos..pos + attr_len];
        if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS {
            if let Some(addr) = parse_xor_mapped_addr(val, &tx_id) {
                return Some((tx_id, addr));
            }
        } else if attr_type == STUN_ATTR_MAPPED_ADDRESS && mapped_fallback.is_none() {
            mapped_fallback = parse_mapped_addr(val);
        }
        let padded = (attr_len + 3) & !3;
        pos = pos.saturating_add(padded);
    }
    mapped_fallback.map(|addr| (tx_id, addr))
}

fn parse_xor_mapped_addr(val: &[u8], tx_id: &[u8; 12]) -> Option<SocketAddr> {
    if val.len() < 4 {
        return None;
    }
    let family = val[1];
    let xport = u16::from_be_bytes([val[2], val[3]]) ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
    match family {
        0x01 if val.len() >= 8 => {
            let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
            let ip = Ipv4Addr::new(
                val[4] ^ cookie[0],
                val[5] ^ cookie[1],
                val[6] ^ cookie[2],
                val[7] ^ cookie[3],
            );
            Some(SocketAddr::new(IpAddr::V4(ip), xport))
        }
        0x02 if val.len() >= 20 => {
            let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
            let mut octets = [0u8; 16];
            for i in 0..4 {
                octets[i] = val[4 + i] ^ cookie[i];
            }
            for i in 0..12 {
                octets[4 + i] = val[8 + i] ^ tx_id[i];
            }
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), xport))
        }
        _ => None,
    }
}

fn parse_mapped_addr(val: &[u8]) -> Option<SocketAddr> {
    if val.len() < 4 {
        return None;
    }
    let family = val[1];
    let port = u16::from_be_bytes([val[2], val[3]]);
    match family {
        0x01 if val.len() >= 8 => {
            let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
            Some(SocketAddr::new(IpAddr::V4(ip), port))
        }
        0x02 if val.len() >= 20 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&val[4..20]);
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stun_binding_request_and_xor_mapped_ipv4_roundtrip() {
        let tx_id = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let req = build_stun_binding_request(tx_id);
        assert!(is_stun_packet(&req));
        assert!(!is_punch_packet(&req));

        // Build a synthetic RFC 5389 Binding Success response with XOR-MAPPED-ADDRESS 203.0.113.42:54321.
        let port: u16 = 54321;
        let xport = port ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
        let cookie = STUN_MAGIC_COOKIE.to_be_bytes();
        let ip = [203u8, 0, 113, 42];
        let mut resp = Vec::new();
        resp.extend_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
        resp.extend_from_slice(&12u16.to_be_bytes());
        resp.extend_from_slice(&cookie);
        resp.extend_from_slice(&tx_id);
        resp.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
        resp.extend_from_slice(&8u16.to_be_bytes());
        resp.push(0);
        resp.push(0x01); // IPv4
        resp.extend_from_slice(&xport.to_be_bytes());
        for i in 0..4 {
            resp.push(ip[i] ^ cookie[i]);
        }

        let parsed = parse_stun_binding_response(&resp);
        assert_eq!(
            parsed,
            Some((
                tx_id,
                SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42)), 54321)
            ))
        );
    }

    #[test]
    fn punch_packet_is_recognized_and_distinct_from_stun() {
        let pkt = build_punch_packet();
        assert!(is_punch_packet(&pkt));
        assert!(!is_stun_packet(&pkt));
    }
}
