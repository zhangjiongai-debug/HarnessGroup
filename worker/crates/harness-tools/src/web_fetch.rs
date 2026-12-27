use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION, USER_AGENT};
use reqwest::{redirect, Client, Url};
use tokio_util::sync::CancellationToken;

use crate::ToolExecutionOutput;

pub const DEFAULT_MAX_CHARS: usize = 25_000;
pub const MIN_MAX_CHARS: usize = 500;
pub const MAX_MAX_CHARS: usize = 100_000;
pub const DEFAULT_MAX_DOWNLOAD_BYTES: usize = 2_000_000;
pub const DEFAULT_MAX_REDIRECTS: usize = 5;
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
pub const DEFAULT_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

const BLOCKED_METADATA_HOSTS: &[&str] = &[
    "169.254.169.254",
    "169.254.170.2",
    "metadata.google.internal",
    "metadata.goog",
    "metadata.azure.internal",
    "100.100.100.200",
    "fd00:ec2::254",
];

const BINARY_CONTENT_TYPES: &[&str] = &[
    "image/",
    "audio/",
    "video/",
    "application/pdf",
    "application/zip",
    "application/octet-stream",
    "application/gzip",
];

#[derive(Debug, Clone)]
pub struct WebFetchConfig {
    pub allow_network: bool,
    pub allow_loopback: bool,
    pub request_timeout: Duration,
    pub total_timeout: Duration,
    pub max_download_bytes: usize,
    pub max_redirects: usize,
}

impl WebFetchConfig {
    pub fn from_sandbox(enabled: bool, allow_network: bool) -> Self {
        let allow_loopback = std::env::var("HARNESS_WEB_FETCH_ALLOW_LOOPBACK")
            .ok()
            .is_some_and(|v| {
                let t = v.trim();
                t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("yes")
            });
        Self {
            allow_network: !enabled || allow_network,
            allow_loopback,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            total_timeout: DEFAULT_TOTAL_TIMEOUT,
            max_download_bytes: DEFAULT_MAX_DOWNLOAD_BYTES,
            max_redirects: DEFAULT_MAX_REDIRECTS,
        }
    }
}

pub async fn fetch(
    url_string: &str,
    max_chars: usize,
    raw: bool,
    cfg: &WebFetchConfig,
    cancel: &CancellationToken,
) -> ToolExecutionOutput {
    if !cfg.allow_network {
        return ToolExecutionOutput::err(
            "network access is disabled by sandbox policy (enable allow_network in sandbox settings to use web_fetch)",
        );
    }

    let trimmed = url_string.trim();
    if trimmed.is_empty() {
        return ToolExecutionOutput::err("url is required");
    }
    let mut current_url = match Url::parse(trimmed) {
        Ok(u) => u,
        Err(_) => {
            return ToolExecutionOutput::err(format!(
                "invalid URL '{url_string}' (only http:// and https:// URLs are supported)"
            ));
        }
    };

    let cap = max_chars.clamp(MIN_MAX_CHARS, MAX_MAX_CHARS);
    let started = Instant::now();
    let mut redirects = 0usize;

    let (mut resp, final_url) = loop {
        if cancel.is_cancelled() {
            return ToolExecutionOutput::err("cancelled");
        }
        let Some(remaining) = cfg.total_timeout.checked_sub(started.elapsed()) else {
            return ToolExecutionOutput::err(format!(
                "timed out after {}s fetching '{}'",
                cfg.total_timeout.as_secs(),
                current_url
            ));
        };
        if remaining.is_zero() {
            return ToolExecutionOutput::err(format!(
                "timed out after {}s fetching '{}'",
                cfg.total_timeout.as_secs(),
                current_url
            ));
        }

        let (host_for_pin, pinned_addr, is_loopback) =
            match validate_and_resolve(&current_url, cfg.allow_loopback, remaining, cancel).await {
                Ok(resolved) => resolved,
                Err(msg) => return ToolExecutionOutput::err(msg),
            };
        let normalized_url_host = if host_for_pin.contains(':') {
            format!("[{host_for_pin}]")
        } else {
            host_for_pin.clone()
        };
        if let Err(e) = current_url.set_host(Some(&normalized_url_host)) {
            return ToolExecutionOutput::err(format!("failed to normalize request host: {e}"));
        }

        let step_timeout = remaining.min(cfg.request_timeout);
        let mut builder = Client::builder()
            .redirect(redirect::Policy::none())
            .connect_timeout(step_timeout)
            .timeout(step_timeout)
            .resolve(&host_for_pin, pinned_addr);
        if is_loopback {
            builder = builder.no_proxy();
        }
        let client = match builder.build() {
            Ok(c) => c,
            Err(e) => return ToolExecutionOutput::err(format!("failed to initialize HTTP client: {e}")),
        };

        let req = client
            .get(current_url.clone())
            .header(
                USER_AGENT,
                "HarnessGroup/1.0 (+https://github.com/zhangjiongai-debug/HarnessGroup)",
            )
            .header(
                ACCEPT,
                "text/markdown, text/html, application/json, text/plain;q=0.9, */*;q=0.5",
            );

        let send_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => return ToolExecutionOutput::err("cancelled"),
            r = tokio::time::timeout(step_timeout, req.send()) => r,
        };
        let resp = match send_res {
            Ok(Ok(r)) => r,
            Ok(Err(e)) if e.is_timeout() => {
                return ToolExecutionOutput::err(format!(
                    "timed out fetching '{current_url}': {e}"
                ));
            }
            Ok(Err(e)) => {
                return ToolExecutionOutput::err(format!(
                    "failed to fetch '{current_url}': {e}"
                ));
            }
            Err(_) => {
                return ToolExecutionOutput::err(format!(
                    "timed out fetching '{current_url}'"
                ));
            }
        };

        let status = resp.status();
        if status.is_redirection() {
            let Some(loc_val) = resp.headers().get(LOCATION) else {
                break (resp, current_url);
            };
            let Ok(loc_str) = loc_val.to_str() else {
                return ToolExecutionOutput::err(format!(
                    "invalid redirect Location header from '{current_url}'"
                ));
            };
            if redirects >= cfg.max_redirects {
                return ToolExecutionOutput::err(format!(
                    "too many redirects (max {}) while fetching '{trimmed}'",
                    cfg.max_redirects
                ));
            }
            let next_url = match current_url.join(loc_str.trim()) {
                Ok(u) => u,
                Err(e) => {
                    return ToolExecutionOutput::err(format!(
                        "invalid redirect target '{loc_str}' from '{current_url}': {e}"
                    ));
                }
            };
            redirects += 1;
            current_url = next_url;
            continue;
        }

        break (resp, current_url);
    };

    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    let mut data: Vec<u8> = Vec::new();
    let mut download_capped = false;
    loop {
        if cancel.is_cancelled() {
            return ToolExecutionOutput::err("cancelled");
        }
        let Some(remaining) = cfg.total_timeout.checked_sub(started.elapsed()) else {
            return ToolExecutionOutput::err(format!(
                "timed out while reading response body from '{final_url}'"
            ));
        };
        if remaining.is_zero() {
            return ToolExecutionOutput::err(format!(
                "timed out while reading response body from '{final_url}'"
            ));
        }

        let chunk_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => return ToolExecutionOutput::err("cancelled"),
            c = tokio::time::timeout(remaining, resp.chunk()) => c,
        };
        match chunk_res {
            Ok(Ok(Some(chunk))) => {
                if data.len() + chunk.len() > cfg.max_download_bytes {
                    let take = cfg.max_download_bytes.saturating_sub(data.len());
                    data.extend_from_slice(&chunk[..take]);
                    download_capped = true;
                    break;
                }
                data.extend_from_slice(&chunk);
            }
            Ok(Ok(None)) => break,
            Ok(Err(e)) if e.is_timeout() => {
                return ToolExecutionOutput::err(format!(
                    "timed out reading body from '{final_url}': {e}"
                ));
            }
            Ok(Err(e)) => {
                return ToolExecutionOutput::err(format!(
                    "failed reading body from '{final_url}': {e}"
                ));
            }
            Err(_) => {
                return ToolExecutionOutput::err(format!(
                    "timed out reading body from '{final_url}'"
                ));
            }
        }
    }

    if status >= 400 {
        let preview_bytes = &data[..data.len().min(600)];
        let preview = collapse_whitespace(&String::from_utf8_lossy(preview_bytes));
        let msg = if preview.is_empty() {
            format!("HTTP {status} fetching {final_url}")
        } else {
            format!("HTTP {status} fetching {final_url}: {preview}")
        };
        return ToolExecutionOutput::err(msg);
    }

    let probe_len = data.len().min(4096);
    if BINARY_CONTENT_TYPES.iter().any(|t| content_type.contains(t))
        || data[..probe_len].contains(&0)
    {
        let label = if content_type.is_empty() {
            "binary"
        } else {
            content_type.as_str()
        };
        return ToolExecutionOutput::err(format!(
            "'{final_url}' returned binary content ({label}, {} bytes)",
            data.len()
        ));
    }

    let text = String::from_utf8(data).unwrap_or_else(|e| {
        let raw_bytes = e.into_bytes();
        String::from_utf8_lossy(&raw_bytes).into_owned()
    });
    let looks_like_html = content_type.contains("html") || html_prefix_regex().is_match(&text);
    let rendered = if !raw && looks_like_html {
        html_to_text(&text)
    } else {
        text.trim().to_string()
    };

    let total_chars = rendered.chars().count();
    let mut body = if total_chars > cap {
        let prefix: String = rendered.chars().take(cap).collect();
        format!("{prefix}\n…(truncated, total {total_chars} chars)")
    } else {
        rendered
    };
    if download_capped {
        body.push_str(&format!(
            "\n…(download capped at {} bytes)",
            cfg.max_download_bytes
        ));
    }

    ToolExecutionOutput::ok(format!("URL: {final_url}\nStatus: {status}\n\n{body}"))
}

async fn validate_and_resolve(
    url: &Url,
    allow_loopback: bool,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<(String, SocketAddr, bool), String> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(format!(
            "unsupported URL scheme '{scheme}' (only http:// and https:// URLs are supported)"
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URLs with embedded user credentials are not allowed".to_string());
    }
    let Some(host_raw) = url.host_str() else {
        return Err(format!("invalid URL '{url}': missing host"));
    };
    let host_clean = host_raw
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_lowercase();
    if host_clean.is_empty() {
        return Err(format!("invalid URL '{url}': empty host"));
    }

    if BLOCKED_METADATA_HOSTS.contains(&host_clean.as_str()) {
        return Err(format!("access to metadata host '{host_clean}' is blocked"));
    }
    if !allow_loopback && (host_clean == "localhost" || host_clean.ends_with(".localhost")) {
        return Err(format!(
            "access to loopback host '{host_clean}' is blocked by SSRF policy"
        ));
    }

    let Some(port) = url.port_or_known_default() else {
        return Err(format!("invalid URL '{url}': unknown port"));
    };

    if let Ok(ip) = host_clean.parse::<IpAddr>() {
        check_ip_allowed(ip, &host_clean, allow_loopback)?;
        let is_lb = canonical_ip(ip).is_loopback();
        return Ok((host_clean, SocketAddr::new(ip, port), is_lb));
    }

    let addrs: Vec<SocketAddr> = {
        let lookup_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("cancelled".to_string()),
            res = tokio::time::timeout(timeout, tokio::net::lookup_host((host_clean.as_str(), port))) => res,
        };
        match lookup_res {
            Ok(Ok(iter)) => iter.collect(),
            Ok(Err(e)) => return Err(format!("DNS resolution failed for '{host_clean}': {e}")),
            Err(_) => return Err(format!("DNS resolution timed out for '{host_clean}'")),
        }
    };
    if addrs.is_empty() {
        return Err(format!("DNS resolution returned no addresses for '{host_clean}'"));
    }
    for addr in &addrs {
        check_ip_allowed(addr.ip(), &host_clean, allow_loopback)?;
    }
    let first = addrs[0];
    let is_lb = canonical_ip(first.ip()).is_loopback();
    Ok((host_clean, first, is_lb))
}

fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

pub fn check_ip_allowed(ip: IpAddr, host: &str, allow_loopback: bool) -> Result<(), String> {
    match canonical_ip(ip) {
        IpAddr::V4(v4) => check_ipv4_allowed(v4, host, allow_loopback),
        IpAddr::V6(v6) => check_ipv6_allowed(v6, host, allow_loopback),
    }
}

fn check_ipv4_allowed(v4: Ipv4Addr, host: &str, allow_loopback: bool) -> Result<(), String> {
    let [a, b, c, _d] = v4.octets();
    if a == 169 && b == 254 {
        return Err(format!(
            "access to link-local/metadata address '{v4}' (host '{host}') is blocked"
        ));
    }
    if a == 100 && (64..=127).contains(&b) {
        return Err(format!(
            "access to shared/metadata address '{v4}' (host '{host}') is blocked"
        ));
    }
    if v4.is_loopback() {
        if allow_loopback {
            return Ok(());
        }
        return Err(format!(
            "access to loopback address '{v4}' (host '{host}') is blocked by SSRF policy"
        ));
    }
    if a == 0 {
        return Err(format!(
            "access to unspecified address '{v4}' (host '{host}') is blocked"
        ));
    }
    if v4.is_private() {
        return Err(format!(
            "access to private network address '{v4}' (host '{host}') is blocked"
        ));
    }
    if a >= 224
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
    {
        return Err(format!(
            "access to non-public address '{v4}' (host '{host}') is blocked"
        ));
    }
    Ok(())
}

fn check_ipv6_allowed(v6: Ipv6Addr, host: &str, allow_loopback: bool) -> Result<(), String> {
    if v6.is_loopback() {
        if allow_loopback {
            return Ok(());
        }
        return Err(format!(
            "access to loopback address '{v6}' (host '{host}') is blocked by SSRF policy"
        ));
    }
    let seg0 = v6.segments()[0];
    if v6.is_unspecified()
        || v6.is_multicast()
        || (seg0 & 0xffc0) == 0xfe80 // link-local
        || (seg0 & 0xfe00) == 0xfc00 // unique local (ULA, incl. fd00:ec2::254)
        || (seg0 & 0xffc0) == 0xfec0 // deprecated site-local
        || (seg0 == 0x2001 && v6.segments()[1] == 0x0db8) // documentation
    {
        return Err(format!(
            "access to non-public IPv6 address '{v6}' (host '{host}') is blocked"
        ));
    }
    Ok(())
}

fn compile_static_regex(pat: &str, case_insensitive: bool, dot_matches_nl: bool) -> Regex {
    let mut b = RegexBuilder::new(pat);
    b.case_insensitive(case_insensitive)
        .dot_matches_new_line(dot_matches_nl);
    match b.build() {
        Ok(r) => r,
        Err(_) => Regex::new("$^").unwrap_or_else(|_| unreachable!()),
    }
}

fn html_prefix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| compile_static_regex(r"^\s*<(?:!doctype\s+html|html\b)", true, false))
}

pub fn html_to_text(html: &str) -> String {
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();
    static STRIP_RES: OnceLock<Vec<Regex>> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    static LI_RE: OnceLock<Regex> = OnceLock::new();
    static H_RE: OnceLock<Regex> = OnceLock::new();
    static PRE_OPEN_RE: OnceLock<Regex> = OnceLock::new();
    static PRE_CLOSE_RE: OnceLock<Regex> = OnceLock::new();
    static BLOCK_CLOSE_RE: OnceLock<Regex> = OnceLock::new();
    static CELL_CLOSE_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    static HSPACE_RE: OnceLock<Regex> = OnceLock::new();
    static MULTI_NL_RE: OnceLock<Regex> = OnceLock::new();

    let title_re =
        TITLE_RE.get_or_init(|| compile_static_regex(r"<title[^>]*>(.*?)</title>", true, true));
    let mut title_line = String::new();
    if let Some(cap) = title_re.captures(html) {
        if let Some(m) = cap.get(1) {
            let clean = collapse_whitespace(&decode_html_entities(m.as_str()));
            if !clean.is_empty() {
                title_line = format!("# {clean}\n\n");
            }
        }
    }

    let strip_res = STRIP_RES.get_or_init(|| {
        [
            r"<!--.*?-->",
            r"<script\b[^>]*>.*?</script>",
            r"<style\b[^>]*>.*?</style>",
            r"<noscript\b[^>]*>.*?</noscript>",
            r"<svg\b[^>]*>.*?</svg>",
            r"<template\b[^>]*>.*?</template>",
        ]
        .iter()
        .map(|p| compile_static_regex(p, true, true))
        .collect()
    });

    let mut s = html.to_string();
    for re in strip_res {
        s = re.replace_all(&s, " ").into_owned();
    }

    let br_re = BR_RE.get_or_init(|| compile_static_regex(r"<br\s*/?>", true, false));
    let li_re = LI_RE.get_or_init(|| compile_static_regex(r"<li\b[^>]*>", true, false));
    let h_re = H_RE.get_or_init(|| compile_static_regex(r"<h[1-6]\b[^>]*>", true, false));
    let pre_open = PRE_OPEN_RE.get_or_init(|| compile_static_regex(r"<pre\b[^>]*>", true, false));
    let pre_close = PRE_CLOSE_RE.get_or_init(|| compile_static_regex(r"</pre>", true, false));
    let block_close = BLOCK_CLOSE_RE.get_or_init(|| {
        compile_static_regex(
            r"</(?:p|div|section|article|header|footer|main|aside|tr|blockquote|h[1-6]|ul|ol|table)>",
            true,
            false,
        )
    });
    let cell_close = CELL_CLOSE_RE.get_or_init(|| compile_static_regex(r"</(?:td|th)>", true, false));
    let tag_re = TAG_RE.get_or_init(|| compile_static_regex(r"<[^>]+>", false, true));
    let hspace_re = HSPACE_RE.get_or_init(|| compile_static_regex(r"[ \t]+", false, false));
    let multi_nl_re = MULTI_NL_RE.get_or_init(|| compile_static_regex(r"\n{3,}", false, false));

    s = br_re.replace_all(&s, "\n").into_owned();
    s = li_re.replace_all(&s, "\n- ").into_owned();
    s = h_re.replace_all(&s, "\n\n## ").into_owned();
    s = pre_open.replace_all(&s, "\n```\n").into_owned();
    s = pre_close.replace_all(&s, "\n```\n").into_owned();
    s = block_close.replace_all(&s, "\n\n").into_owned();
    s = cell_close.replace_all(&s, "\t").into_owned();
    s = tag_re.replace_all(&s, "").into_owned();
    s = decode_html_entities(&s);
    s = s.replace("\r\n", "\n").replace('\r', "\n");

    let cleaned_lines: Vec<String> = s
        .split('\n')
        .map(|line| hspace_re.replace_all(line, " ").trim().to_string())
        .collect();

    let combined = format!("{title_line}{}", cleaned_lines.join("\n"));
    multi_nl_re
        .replace_all(&combined, "\n\n")
        .trim()
        .to_string()
}

pub fn decode_html_entities(input: &str) -> String {
    static NUM_ENTITY_RE: OnceLock<Regex> = OnceLock::new();
    let mut s = input
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&hellip;", "…")
        .replace("&copy;", "©");

    if s.contains("&#") {
        let re = NUM_ENTITY_RE
            .get_or_init(|| compile_static_regex(r"&#(x?[0-9a-fA-F]+);", true, false));
        s = re
            .replace_all(&s, |caps: &regex::Captures| {
                let code = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let parsed = if let Some(hex) = code.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    code.parse::<u32>().ok()
                };
                parsed
                    .and_then(char::from_u32)
                    .map(|ch| ch.to_string())
                    .unwrap_or_else(|| caps[0].to_string())
            })
            .into_owned();
    }
    // Decode &amp; last so &amp;lt; becomes &lt;, not <.
    s.replace("&amp;", "&")
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http<F>(handler: F) -> String
    where
        F: Fn(String) -> (u16, String, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("bind failed: {e}"));
        let addr = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("local_addr failed: {e}"));
        let handler = std::sync::Arc::new(handler);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let h = std::sync::Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let (status, reason, headers, body) = h(path);
                    let mut resp = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in headers {
                        resp.push_str(&format!("{k}: {v}\r\n"));
                    }
                    resp.push_str("\r\n");
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    fn loopback_cfg() -> WebFetchConfig {
        WebFetchConfig {
            allow_network: true,
            allow_loopback: true,
            request_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(5),
            max_download_bytes: DEFAULT_MAX_DOWNLOAD_BYTES,
            max_redirects: DEFAULT_MAX_REDIRECTS,
        }
    }

    #[tokio::test]
    async fn web_fetch_html_raw_and_max_chars() {
        let base = spawn_mock_http(|path| match path.as_str() {
            "/page" => (
                200,
                "OK".into(),
                vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
                b"<!DOCTYPE html><html><head><title>Demo &amp; Guide</title><style>body{color:red}</style></head><body><h1>Intro</h1><script>alert(1)</script><p>Hello &mdash; world&#33;</p><ul><li>Item One</li></ul></body></html>".to_vec(),
            ),
            "/long" => (
                200,
                "OK".into(),
                vec![("Content-Type".into(), "text/plain".into())],
                "A".repeat(1200).into_bytes(),
            ),
            "/missing" => (
                404,
                "Not Found".into(),
                vec![("Content-Type".into(), "text/plain".into())],
                b"resource not found".to_vec(),
            ),
            _ => (200, "OK".into(), vec![], b"ok".to_vec()),
        })
        .await;

        let cancel = CancellationToken::new();
        let cfg = loopback_cfg();

        // Rendered HTML
        let out = fetch(&format!("{base}/page"), 25_000, false, &cfg, &cancel).await;
        assert!(!out.is_error, "unexpected err: {}", out.content);
        assert!(out.content.contains("# Demo & Guide"));
        assert!(out.content.contains("## Intro"));
        assert!(out.content.contains("Hello — world!"));
        assert!(out.content.contains("- Item One"));
        assert!(!out.content.contains("alert(1)"));
        assert!(!out.content.contains("color:red"));

        // Raw HTML
        let raw_out = fetch(&format!("{base}/page"), 25_000, true, &cfg, &cancel).await;
        assert!(!raw_out.is_error);
        assert!(raw_out.content.contains("<!DOCTYPE html>"));
        assert!(raw_out.content.contains("<script>alert(1)</script>"));

        // max_chars truncation (clamped to min 500)
        let capped = fetch(&format!("{base}/long"), 600, false, &cfg, &cancel).await;
        assert!(!capped.is_error);
        assert!(capped.content.contains("…(truncated, total 1200 chars)"));

        // Non-success HTTP status
        let err404 = fetch(&format!("{base}/missing"), 25_000, false, &cfg, &cancel).await;
        assert!(err404.is_error);
        assert!(err404.content.contains("HTTP 404"));
        assert!(err404.content.contains("resource not found"));
    }

    #[tokio::test]
    async fn web_fetch_enforces_network_policy_ssrf_redirects_and_download_limit() {
        let base = spawn_mock_http(|path| match path.as_str() {
            "/redir-meta" => (
                302,
                "Found".into(),
                vec![("Location".into(), "http://169.254.169.254/latest/meta-data/".into())],
                vec![],
            ),
            "/redir-file" => (
                302,
                "Found".into(),
                vec![("Location".into(), "file:///etc/passwd".into())],
                vec![],
            ),
            "/redir-ok" => (
                302,
                "Found".into(),
                vec![("Location".into(), "/final".into())],
                vec![],
            ),
            "/final" => (
                200,
                "OK".into(),
                vec![("Content-Type".into(), "text/plain".into())],
                b"reached final destination".to_vec(),
            ),
            "/huge" => (
                200,
                "OK".into(),
                vec![("Content-Type".into(), "text/plain".into())],
                "X".repeat(20_000).into_bytes(),
            ),
            _ => (200, "OK".into(), vec![], b"ok".to_vec()),
        })
        .await;

        let cancel = CancellationToken::new();

        // 1. Network disabled by sandbox policy
        let mut denied_net = loopback_cfg();
        denied_net.allow_network = false;
        let res = fetch(&format!("{base}/final"), 25_000, false, &denied_net, &cancel).await;
        assert!(res.is_error);
        assert!(res.content.contains("network access is disabled"));

        // 2. Loopback blocked by default SSRF policy
        let mut strict = loopback_cfg();
        strict.allow_loopback = false;
        let lb_blocked = fetch(&format!("{base}/final"), 25_000, false, &strict, &cancel).await;
        assert!(lb_blocked.is_error);
        assert!(lb_blocked.content.contains("loopback"));

        // 3. Direct metadata and private IPs blocked even when loopback allowed
        let cfg = loopback_cfg();
        for blocked in [
            "http://169.254.169.254/latest/meta-data/",
            "http://metadata.google.internal/",
            "http://100.100.100.200/latest/",
            "http://10.0.0.1/secret",
            "http://192.168.1.1/admin",
            "file:///etc/passwd",
        ] {
            let r = fetch(blocked, 25_000, false, &cfg, &cancel).await;
            assert!(r.is_error, "expected {blocked} to be blocked");
        }

        // 4. Redirect to metadata or non-http scheme blocked
        let redir_meta = fetch(&format!("{base}/redir-meta"), 25_000, false, &cfg, &cancel).await;
        assert!(redir_meta.is_error);
        assert!(redir_meta.content.contains("blocked"));

        let redir_file = fetch(&format!("{base}/redir-file"), 25_000, false, &cfg, &cancel).await;
        assert!(redir_file.is_error);
        assert!(redir_file.content.contains("unsupported URL scheme"));

        // 5. Valid redirect followed and final URL reported
        let redir_ok = fetch(&format!("{base}/redir-ok"), 25_000, false, &cfg, &cancel).await;
        assert!(!redir_ok.is_error, "unexpected err: {}", redir_ok.content);
        assert!(redir_ok.content.contains("/final"));
        assert!(redir_ok.content.contains("reached final destination"));

        // 6. Download size limit enforced
        let mut small_cap = loopback_cfg();
        small_cap.max_download_bytes = 1024;
        let capped = fetch(&format!("{base}/huge"), 25_000, false, &small_cap, &cancel).await;
        assert!(!capped.is_error);
        assert!(capped.content.contains("download capped at 1024 bytes"));
    }

    #[tokio::test]
    async fn web_fetch_timeout_returns_error() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("bind failed: {e}"));
        let addr = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("local_addr failed: {e}"));
        tokio::spawn(async move {
            if let Ok((_stream, _)) = listener.accept().await {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });

        let mut cfg = loopback_cfg();
        cfg.request_timeout = Duration::from_millis(150);
        cfg.total_timeout = Duration::from_millis(200);
        let cancel = CancellationToken::new();
        let res = fetch(
            &format!("http://127.0.0.1:{}/slow", addr.port()),
            25_000,
            false,
            &cfg,
            &cancel,
        )
        .await;
        assert!(res.is_error);
        assert!(res.content.contains("timed out"));
    }
}
