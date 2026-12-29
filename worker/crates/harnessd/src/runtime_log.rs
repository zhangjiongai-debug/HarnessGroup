//! In-memory bounded ring buffer for `tracing` runtime logs in `harnessd`.
//!
//! Captures all `tracing::info!/warn!/error!` lines (including Chromium/CDP launch logs,
//! `chrome_stderr`, MCP warnings, and tunnel reconnect events) while teeing output to
//! `stderr` unchanged. Secrets are redacted via `harness_llm::redact_secrets` before
//! buffering so exported diagnostics never leak tokens or credentials.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BUFFER_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
const MAX_BUFFER_LINES: usize = 8_000;

struct LogEntry {
    ts_unix_ms: i64,
    line: String,
}

#[derive(Default)]
struct RuntimeLogBuffer {
    entries: VecDeque<LogEntry>,
    total_bytes: usize,
}

impl RuntimeLogBuffer {
    fn push(&mut self, ts_unix_ms: i64, line: String) {
        if line.is_empty() {
            return;
        }
        let len = line.len() + 1;
        self.total_bytes += len;
        self.entries.push_back(LogEntry { ts_unix_ms, line });
        while (self.total_bytes > MAX_BUFFER_BYTES || self.entries.len() > MAX_BUFFER_LINES)
            && self.entries.len() > 1
        {
            if let Some(old) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.line.len() + 1);
            }
        }
    }

    fn snapshot(&self, since_ms: i64, until_ms: i64, max_bytes: usize) -> (String, usize, bool) {
        let mut matched: Vec<&str> = Vec::new();
        for entry in &self.entries {
            if since_ms > 0 && entry.ts_unix_ms < since_ms {
                continue;
            }
            if until_ms > 0 && entry.ts_unix_ms > until_ms {
                continue;
            }
            matched.push(entry.line.as_str());
        }

        let mut truncated = false;
        if max_bytes > 0 {
            let mut kept_bytes = 0usize;
            let mut start_idx = matched.len();
            while start_idx > 0 {
                let next_len = matched[start_idx - 1].len() + 1;
                if kept_bytes + next_len > max_bytes && start_idx < matched.len() {
                    truncated = true;
                    break;
                }
                kept_bytes += next_len;
                start_idx -= 1;
            }
            if start_idx > 0 {
                matched.drain(..start_idx);
            }
        }

        let count = matched.len();
        if count == 0 {
            return (String::new(), 0, false);
        }
        let mut out = matched.join("\n");
        out.push('\n');
        (out, count, truncated)
    }
}

fn global_buffer() -> &'static Mutex<RuntimeLogBuffer> {
    static BUF: OnceLock<Mutex<RuntimeLogBuffer>> = OnceLock::new();
    BUF.get_or_init(|| Mutex::new(RuntimeLogBuffer::default()))
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Strips ANSI CSI escape sequences (`\x1b[...m`) so exported plain-text logs stay readable.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for nc in chars.by_ref() {
                if ('@'..='~').contains(&nc) {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn record_chunk(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let ts = now_unix_ms();
    let mut guard = global_buffer()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    for raw_line in text.lines() {
        let trimmed = raw_line.trim_end_matches('\r');
        if trimmed.is_empty() {
            continue;
        }
        let clean = strip_ansi(trimmed);
        let redacted = harness_llm::redact_secrets(&clean);
        guard.push(ts, redacted);
    }
}

/// Returns a `MakeWriter` that tees `tracing` output to `stderr` and the in-memory ring buffer.
pub fn make_writer() -> RuntimeLogMakeWriter {
    RuntimeLogMakeWriter
}

/// Snapshots buffered runtime log lines within `[since_ms, until_ms]`, bounded by `max_bytes`.
pub fn snapshot(since_ms: i64, until_ms: i64, max_bytes: usize) -> (String, usize, bool) {
    let guard = global_buffer()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.snapshot(since_ms, until_ms, max_bytes)
}

#[derive(Clone, Copy)]
pub struct RuntimeLogMakeWriter;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for RuntimeLogMakeWriter {
    type Writer = RuntimeLogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RuntimeLogWriter { buf: Vec::new() }
    }
}

pub struct RuntimeLogWriter {
    buf: Vec<u8>,
}

impl Write for RuntimeLogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        self.buf.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let _ = io::stderr().flush();
        Ok(())
    }
}

impl Drop for RuntimeLogWriter {
    fn drop(&mut self) {
        if !self.buf.is_empty() {
            record_chunk(&self.buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_escape_codes() {
        let raw = "\x1b[32mINFO\x1b[0m chrome_stderr: failed to open display";
        assert_eq!(strip_ansi(raw), "INFO chrome_stderr: failed to open display");
    }

    #[test]
    fn buffer_filters_by_time_and_truncates() {
        let mut buf = RuntimeLogBuffer::default();
        buf.push(1_000, "line-1".into());
        buf.push(2_000, "line-2".into());
        buf.push(3_000, "line-3".into());
        buf.push(4_000, "line-4".into());

        let (text, count, trunc) = buf.snapshot(1_500, 3_500, 1024);
        assert_eq!(count, 2);
        assert!(!trunc);
        assert_eq!(text, "line-2\nline-3\n");

        let (text2, count2, trunc2) = buf.snapshot(0, 0, 14);
        assert_eq!(count2, 2);
        assert!(trunc2);
        assert_eq!(text2, "line-3\nline-4\n");
    }
}
