//! Behavior-neutral diagnostic logging for post-run problem analysis.
//!
//! Writes JSON lines to ~/Library/Logs/HarnessGroup/token-diagnostics.jsonl (override with
//! HARNESS_DIAGNOSTICS_PATH, disable with HARNESS_DIAGNOSTICS=0). Every write failure is
//! ignored, so logging can never change request behavior. Secrets (API keys, OAuth tokens,
//! Authorization/cookie headers) are never written; encrypted reasoning is only hashed as
//! part of its serialized input item.

use harness_proto::harness::v1::ModelEndpoint;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Correlation for the model calls made by the current task.
#[derive(Clone, Debug, Default)]
pub struct DiagCtx {
    pub session_id: String,
    pub run_id: String,
    pub round: i64,
    pub call_kind: String,
}

impl DiagCtx {
    pub fn new(session_id: &str, run_id: &str, round: i64, call_kind: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            run_id: run_id.to_string(),
            round,
            call_kind: call_kind.to_string(),
        }
    }
}

tokio::task_local! {
    static CTX: RefCell<DiagCtx>;
}

/// Runs a future with diagnostic correlation attached to the current task.
pub async fn scope<F: std::future::Future>(ctx: DiagCtx, fut: F) -> F::Output {
    CTX.scope(RefCell::new(ctx), fut).await
}

/// Updates the round / call kind of the current task's correlation, if a scope is active.
pub fn set_round(round: i64, call_kind: &str) {
    let _ = CTX.try_with(|c| {
        let mut c = c.borrow_mut();
        c.round = round;
        c.call_kind = call_kind.to_string();
    });
}

/// Current correlation (empty when no scope is active, e.g. background jobs).
pub fn current() -> DiagCtx {
    CTX.try_with(|c| c.borrow().clone()).unwrap_or_default()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Timestamp formatted in Asia/Shanghai (UTC+8).
fn ts_shanghai(ms: i64) -> String {
    let local = ms + 8 * 3_600_000;
    let days = local.div_euclid(86_400_000);
    let rem = local.rem_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}+08:00",
        rem / 3_600_000,
        (rem / 60_000) % 60,
        (rem / 1000) % 60,
        rem % 1000
    )
}

fn log_path() -> Option<PathBuf> {
    if std::env::var("HARNESS_DIAGNOSTICS").ok().as_deref() == Some("0") {
        return None;
    }
    if let Some(p) = std::env::var_os("HARNESS_DIAGNOSTICS_PATH") {
        return Some(PathBuf::from(p));
    }
    // Don't pollute the real log with cargo test binaries (target/*/deps/<test>-<hash>).
    if let Ok(exe) = std::env::current_exe() {
        if exe.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some("deps") {
            return None;
        }
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Logs/HarnessGroup")
            .join("token-diagnostics.jsonl"),
    )
}

/// Returns the active diagnostic JSONL log file path, if diagnostic logging is enabled.
pub fn current_log_path() -> Option<PathBuf> {
    log_path()
}

static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Appends one JSON line. Never panics and never returns an error to callers.
pub fn log(event: &str, ctx: &DiagCtx, fields: Value) {
    let Some(path) = log_path() else { return };
    let ms = now_ms();
    let mut obj = Map::new();
    obj.insert("ts".into(), json!(ts_shanghai(ms)));
    obj.insert("ts_unix_ms".into(), json!(ms));
    obj.insert("component".into(), json!("worker"));
    obj.insert("pid".into(), json!(std::process::id()));
    obj.insert("event".into(), json!(event));
    obj.insert("session_id".into(), json!(ctx.session_id));
    obj.insert("run_id".into(), json!(ctx.run_id));
    obj.insert("round".into(), json!(ctx.round));
    obj.insert("call_kind".into(), json!(ctx.call_kind));
    if let Value::Object(m) = fields {
        for (k, v) in m {
            obj.insert(k, v);
        }
    }
    let Ok(mut line) = serde_json::to_string(&Value::Object(obj)) else {
        return;
    };
    line.push('\n');
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Logs an event correlated with the current task's scope.
pub fn log_here(event: &str, fields: Value) {
    log(event, &current(), fields);
}

/// Logs an event for a known session/run (used where no scope exists, e.g. run events).
pub fn log_run(event: &str, session_id: &str, run_id: &str, fields: Value) {
    let mut ctx = current();
    ctx.session_id = session_id.to_string();
    ctx.run_id = run_id.to_string();
    log(event, &ctx, fields);
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn ser(v: Option<&Value>) -> Vec<u8> {
    v.and_then(|v| serde_json::to_vec(v).ok()).unwrap_or_default()
}

fn is_secret_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    [
        "access_token",
        "refresh_token",
        "id_token",
        "secret",
        "password",
        "authorization",
        "cookie",
        "api_key",
        "apikey",
        "encrypted_content",
    ]
    .iter()
    .any(|s| k.contains(s))
}

/// Deep-copies a diagnostic JSON value, replacing secret-looking fields.
pub fn redact_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| {
                    if is_secret_key(k) {
                        (k.clone(), json!("<redacted>"))
                    } else {
                        (k.clone(), redact_value(v))
                    }
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(redact_value).collect()),
        Value::String(s) => Value::String(crate::redact_secrets(s)),
        other => other.clone(),
    }
}

/// Header names whose values are never written (only presence + a short hash).
fn header_is_sensitive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n == "x-openai-authorization-error" {
        return false;
    }
    n == "authorization"
        || n == "proxy-authorization"
        || n.contains("cookie")
        || n.contains("token")
        || n.contains("api-key")
        || n.contains("apikey")
        || n.contains("auth")
        || n.contains("account")
        || n.contains("secret")
        || n.contains("password")
        || n.contains("credential")
        || n.contains("signature")
        || n.contains("session-id")
        || n.contains("session_id")
}

fn header_value_text(v: &reqwest::header::HeaderValue) -> String {
    v.to_str()
        .unwrap_or("<non-utf8>")
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}

fn short_hash(s: &str) -> String {
    sha256_hex(s.as_bytes())[..16].to_string()
}

/// All response headers except sensitive ones. Sensitive header names are listed under
/// the "_redacted" key (presence only), so their values never reach the log.
pub fn diag_headers(headers: &reqwest::header::HeaderMap) -> Value {
    let mut m = Map::new();
    let mut redacted: Vec<String> = Vec::new();
    for (k, v) in headers {
        let name = k.as_str().to_ascii_lowercase();
        if header_is_sensitive(&name) {
            if !redacted.contains(&name) {
                redacted.push(name);
            }
            continue;
        }
        let val = crate::redact_secrets(&header_value_text(v));
        match m.get_mut(&name) {
            Some(Value::String(prev)) => {
                prev.push_str(", ");
                prev.push_str(&val);
            }
            _ => {
                m.insert(name, json!(val));
            }
        }
    }
    if !redacted.is_empty() {
        m.insert("_redacted".into(), json!(redacted));
    }
    Value::Object(m)
}

/// Outbound request headers: every header name is listed; non-sensitive values are
/// recorded (secret-pattern scrubbed), sensitive values only as presence + short hash.
pub fn diag_request_headers(headers: &reqwest::header::HeaderMap) -> Value {
    let mut m = Map::new();
    for (k, v) in headers {
        let name = k.as_str().to_ascii_lowercase();
        let raw = v.to_str().unwrap_or("<non-utf8>");
        let entry = if header_is_sensitive(&name) {
            json!({"present": true, "sha256_16": short_hash(raw), "len": raw.len()})
        } else {
            json!(crate::redact_secrets(&header_value_text(v)))
        };
        m.entry(name).or_insert(entry);
    }
    Value::Object(m)
}

fn sensitive_query_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["key", "token", "sig", "secret", "password", "auth", "credential", "code"]
        .iter()
        .any(|s| k.contains(s))
}

/// Request URL without userinfo; sensitive query values replaced by "<redacted>".
pub fn sanitize_url(url: &reqwest::Url) -> String {
    let mut u = url.clone();
    let _ = u.set_username("");
    let _ = u.set_password(None);
    if u.query().is_some() {
        let pairs: Vec<(String, String)> = u
            .query_pairs()
            .map(|(k, v)| {
                let v = if sensitive_query_key(&k) {
                    "<redacted>".to_string()
                } else {
                    crate::redact_secrets(&v)
                };
                (k.into_owned(), v)
            })
            .collect();
        u.set_query(None);
        if !pairs.is_empty() {
            let mut q = u.query_pairs_mut();
            for (k, v) in &pairs {
                q.append_pair(k, v);
            }
        }
    }
    u.to_string()
}

fn instructions_text(body: &Value) -> Option<String> {
    match body.get("instructions") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => serde_json::to_string(other).ok(),
    }
}

/// Line diff (previous -> current) as "- "/" + " lines with unchanged-run markers.
fn line_diff(prev: &str, cur: &str) -> (String, bool) {
    let a: Vec<&str> = prev.split_inclusive('\n').collect();
    let b: Vec<&str> = cur.split_inclusive('\n').collect();
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        p += 1;
    }
    let mut sa = a.len();
    let mut sb = b.len();
    while sa > p && sb > p && a[sa - 1] == b[sb - 1] {
        sa -= 1;
        sb -= 1;
    }
    let mut out = String::new();
    if p > 0 {
        out.push_str(&format!("@@ {p} unchanged leading line(s)\n"));
    }
    for l in &a[p..sa] {
        out.push_str("- ");
        out.push_str(l);
        if !l.ends_with('\n') {
            out.push('\n');
        }
    }
    for l in &b[p..sb] {
        out.push_str("+ ");
        out.push_str(l);
        if !l.ends_with('\n') {
            out.push('\n');
        }
    }
    if !a[sa..].is_empty() {
        out.push_str(&format!("@@ {} unchanged trailing line(s)\n", a.len() - sa));
    }
    const MAX: usize = 20_000;
    if out.chars().count() > MAX {
        let t: String = out.chars().take(MAX).collect();
        return (t, true);
    }
    (out, false)
}

type TextMap = Mutex<HashMap<String, String>>;

/// Records the instructions text (full, when first seen or changed for this
/// session/run/call kind) and a line diff against the previous request of that kind.
fn describe_instructions(body: &Value, ctx: &DiagCtx, out: &mut Map<String, Value>) {
    let cur = instructions_text(body);
    let key = format!("{}|{}|{}", ctx.session_id, ctx.run_id, ctx.call_kind);
    static PREV_INSTR: OnceLock<TextMap> = OnceLock::new();
    let map = PREV_INSTR.get_or_init(Default::default);
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let prev = guard.get(&key).cloned();
    let redact = |s: &str| crate::redact_secrets(s);
    match (&prev, &cur) {
        (None, Some(c)) => {
            out.insert("instructions_change".into(), json!("first"));
            out.insert("instructions_text".into(), json!(redact(c)));
        }
        (Some(pv), Some(c)) if pv == c => {
            out.insert("instructions_change".into(), json!("unchanged"));
        }
        (Some(pv), Some(c)) => {
            out.insert("instructions_change".into(), json!("changed"));
            out.insert(
                "instructions_prev_sha256".into(),
                json!(sha256_hex(pv.as_bytes())),
            );
            let (d, trunc) = line_diff(pv, c);
            out.insert("instructions_diff".into(), json!(redact(&d)));
            if trunc {
                out.insert("instructions_diff_truncated".into(), json!(true));
            }
            out.insert("instructions_text".into(), json!(redact(c)));
        }
        (Some(pv), None) => {
            out.insert("instructions_change".into(), json!("removed"));
            out.insert(
                "instructions_prev_sha256".into(),
                json!(sha256_hex(pv.as_bytes())),
            );
        }
        (None, None) => {
            out.insert("instructions_change".into(), json!("absent"));
        }
    }
    match cur {
        Some(c) => {
            if !guard.contains_key(&key) && guard.len() >= 256 {
                // Item P3: bound process-global diagnostics cache across runs.
                let drop_keys: Vec<String> = guard.keys().take(64).cloned().collect();
                for k in drop_keys {
                    guard.remove(&k);
                }
            }
            guard.insert(key, c);
        }
        None => {
            guard.remove(&key);
        }
    }
}

fn provider_name(kind: i32) -> &'static str {
    use harness_proto::harness::v1::ProviderKind;
    match ProviderKind::try_from(kind) {
        Ok(ProviderKind::Chatgpt) => "chatgpt",
        Ok(ProviderKind::OpenaiResponses) => "openai_responses",
        Ok(ProviderKind::Anthropic) => "anthropic",
        Ok(ProviderKind::OpenaiCompatible) => "openai_compatible",
        Ok(ProviderKind::Gemini) => "gemini",
        _ => "unspecified",
    }
}

type PrevMap = Mutex<HashMap<String, Vec<String>>>;

/// Describes the exact request bytes handed to the HTTP client.
fn describe_request(bytes: &[u8]) -> Value {
    let mut out = Map::new();
    out.insert("request_body_bytes".into(), json!(bytes.len()));
    out.insert("request_body_sha256".into(), json!(sha256_hex(bytes)));
    let Ok(body) = serde_json::from_slice::<Value>(bytes) else {
        out.insert("request_body_parse_error".into(), json!(true));
        return Value::Object(out);
    };
    let instr = body.get("instructions");
    out.insert("instructions_present".into(), json!(instr.is_some()));
    out.insert(
        "instructions_len".into(),
        json!(instr.and_then(Value::as_str).map(|s| s.chars().count())),
    );
    out.insert(
        "instructions_sha256".into(),
        instr
            .map(|v| json!(sha256_hex(&ser(Some(v)))))
            .unwrap_or(Value::Null),
    );
    describe_instructions(&body, &current(), &mut out);
    if let Some(sys) = body.get("system") {
        out.insert("system_sha256".into(), json!(sha256_hex(&ser(Some(sys)))));
    }
    let tools = body.get("tools");
    let tools_bytes = ser(tools);
    out.insert("tools_present".into(), json!(tools.is_some()));
    out.insert("tools_sha256".into(), json!(sha256_hex(&tools_bytes)));
    for k in [
        "prompt_cache_key",
        "prompt_cache_options",
        "store",
        "stream",
        "reasoning",
        "include",
    ] {
        out.insert(k.into(), body.get(k).cloned().unwrap_or(Value::Null));
    }
    let items_key = if body.get("input").is_some() {
        "input"
    } else {
        "messages"
    };
    out.insert("items_field".into(), json!(items_key));
    let items = body
        .get(items_key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    out.insert("input_item_count".into(), json!(items.len()));
    let mut item_hashes = Vec::with_capacity(items.len());
    let mut item_desc = Vec::with_capacity(items.len());
    let mut cumulative = Vec::with_capacity(items.len() + 1);
    let mut h = Sha256::new();
    h.update(b"tools:");
    h.update((tools_bytes.len() as u64).to_le_bytes());
    h.update(&tools_bytes);
    cumulative.push(hex::encode(h.clone().finalize()));
    for (i, it) in items.iter().enumerate() {
        let b = ser(Some(it));
        let ih = sha256_hex(&b);
        h.update(b"item:");
        h.update((b.len() as u64).to_le_bytes());
        h.update(&b);
        cumulative.push(hex::encode(h.clone().finalize()));
        let mut d = Map::new();
        d.insert("i".into(), json!(i));
        d.insert("sha256".into(), json!(ih));
        d.insert("bytes".into(), json!(b.len()));
        for k in ["type", "role", "phase", "status"] {
            if let Some(v) = it.get(k) {
                d.insert(k.into(), v.clone());
            }
        }
        if let Some(enc) = it.get("encrypted_content").and_then(Value::as_str) {
            d.insert("encrypted_content_len".into(), json!(enc.len()));
            d.insert(
                "encrypted_content_sha256".into(),
                json!(sha256_hex(enc.as_bytes())),
            );
        }
        item_hashes.push(ih);
        item_desc.push(Value::Object(d));
    }
    out.insert("input_items".into(), Value::Array(item_desc));
    out.insert("cumulative_prefix_sha256".into(), json!(cumulative));
    out.insert(
        "full_prefix_sha256".into(),
        cumulative.last().map(|s| json!(s)).unwrap_or(Value::Null),
    );
    let ctx = current();
    let key = format!(
        "{}|{}|{}|{}|{}",
        ctx.session_id,
        ctx.run_id,
        ctx.call_kind,
        body.get("prompt_cache_key")
            .and_then(Value::as_str)
            .unwrap_or(""),
        items_key
    );
    static PREV: OnceLock<PrevMap> = OnceLock::new();
    let prev_map = PREV.get_or_init(Default::default);
    let mut guard = prev_map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prev) = guard.get(&key) {
        let n = prev.len();
        out.insert("prev_input_item_count".into(), json!(n));
        let common = prev
            .iter()
            .zip(item_hashes.iter())
            .take_while(|(a, b)| a == b)
            .count();
        out.insert("common_identical_prefix_items".into(), json!(common));
        out.insert(
            "prev_items_are_prefix_of_current".into(),
            json!(common == n && n <= item_hashes.len()),
        );
        out.insert(
            "first_diff_item_index".into(),
            if common < n.min(item_hashes.len()) || n > item_hashes.len() {
                json!(common)
            } else {
                Value::Null
            },
        );
        // tools + the first n current items == the previous request's full prefix, iff
        // the previous items are an identical prefix of the current items.
        out.insert(
            "prefix_sha256_at_prev_item_count".into(),
            cumulative.get(n).map(|s| json!(s)).unwrap_or(Value::Null),
        );
    }
    if !guard.contains_key(&key) && guard.len() >= 256 {
        // Item P3: bound process-global diagnostics cache across runs.
        let drop_keys: Vec<String> = guard.keys().take(64).cloned().collect();
        for k in drop_keys {
            guard.remove(&k);
        }
    }
    guard.insert(key, item_hashes);
    Value::Object(out)
}

/// Per-call state shared between send_json (HTTP attempts) and the response parsers.
#[derive(Default, Clone)]
struct CallState {
    call_id: String,
    attempts: Vec<Value>,
    last: Option<Value>,
    completed: Option<Value>,
    started_ms: i64,
}

tokio::task_local! {
    static CALL: RefCell<CallState>;
}

/// Runs one model call with a fresh diagnostic call state, then writes the
/// model_response / model_error record. The result is returned unchanged.
pub async fn track_call<F>(
    endpoint: &ModelEndpoint,
    fut: F,
) -> Result<crate::LlmResponse, crate::LlmError>
where
    F: std::future::Future<Output = Result<crate::LlmResponse, crate::LlmError>>,
{
    let state = RefCell::new(CallState {
        call_id: uuid::Uuid::new_v4().simple().to_string(),
        started_ms: now_ms(),
        ..Default::default()
    });
    // Read the call state inside the scope; it is not visible after the scope ends.
    let (res, st) = CALL
        .scope(state, async move {
            let res = fut.await;
            let st = CALL
                .try_with(|s| s.borrow().clone())
                .unwrap_or_default();
            (res, st)
        })
        .await;
    let ctx = current();
    let mut f = Map::new();
    f.insert("call_id".into(), json!(st.call_id));
    f.insert("model".into(), json!(endpoint.model));
    f.insert("provider".into(), json!(provider_name(endpoint.kind)));
    f.insert("profile_id".into(), json!(endpoint.profile_id));
    f.insert("duration_ms".into(), json!(now_ms() - st.started_ms));
    let mut attempts = st.attempts.clone();
    if let Some(last) = st.last.clone() {
        attempts.push(last);
    }
    f.insert("http_attempts".into(), json!(attempts.len()));
    if let Some((last, earlier)) = attempts.split_last() {
        f.insert("request".into(), last.clone());
        if !earlier.is_empty() {
            f.insert("earlier_attempts".into(), Value::Array(earlier.to_vec()));
        }
    }
    match &res {
        Ok(r) => {
            f.insert("response_id".into(), json!(r.response_id));
            f.insert("stop_reason".into(), json!(r.stop_reason));
            f.insert("input_tokens".into(), json!(r.usage.input_tokens));
            f.insert("cached_tokens".into(), json!(r.usage.cache_read_tokens));
            f.insert("cache_reported".into(), json!(r.cache_reported));
            f.insert(
                "cache_write_tokens".into(),
                json!(r.usage.cache_write_tokens),
            );
            f.insert("output_tokens".into(), json!(r.usage.output_tokens));
            f.insert("empty_response".into(), json!(crate::response_is_empty(r)));
            if let Some(c) = &st.completed {
                let u = c.get("usage").filter(|u| !u.is_null()).unwrap_or(&Value::Null);
                f.insert("usage_raw".into(), redact_value(u));
                f.insert(
                    "reasoning_tokens".into(),
                    u.get("output_tokens_details")
                        .and_then(|d| d.get("reasoning_tokens"))
                        .or_else(|| u.get("reasoning_tokens"))
                        .or_else(|| u.get("total_thought_tokens"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                if let Some(w) = u
                    .get("input_tokens_details")
                    .and_then(|d| d.get("cache_write_tokens"))
                {
                    f.insert("cache_write_tokens".into(), w.clone());
                }
                if c.get("usage").is_some() {
                    f.insert(
                        "prompt_cache_diagnostics".into(),
                        c.get("prompt_cache_diagnostics")
                            .map(redact_value)
                            .unwrap_or(Value::Null),
                    );
                    f.insert(
                        "input_transformations".into(),
                        c.get("input_transformations")
                            .map(redact_value)
                            .unwrap_or(Value::Null),
                    );
                    f.insert(
                        "response_status".into(),
                        c.get("status").cloned().unwrap_or(Value::Null),
                    );
                    if r.response_id.is_none() {
                        f.insert("response_id".into(), c.get("id").cloned().unwrap_or(Value::Null));
                    }
                }
            } else if let Some(d) = &r.cache_diagnostics {
                f.insert("cache_diagnostics_combined".into(), json!(d));
            }
            log("model_response", &ctx, Value::Object(f));
        }
        Err(e) => {
            f.insert(
                "error".into(),
                json!(crate::redact_secrets(&e.to_string())
                    .chars()
                    .take(4000)
                    .collect::<String>()),
            );
            if let crate::LlmError::StreamFailure { usage, .. } = e {
                f.insert("input_tokens".into(), json!(usage.input_tokens));
                f.insert("cached_tokens".into(), json!(usage.cache_read_tokens));
                f.insert("cache_write_tokens".into(), json!(usage.cache_write_tokens));
                f.insert("output_tokens".into(), json!(usage.output_tokens));
            }
            f.insert("retryable".into(), json!(e.is_retryable()));
            f.insert("context_exceeded".into(), json!(e.is_context_exceeded()));
            log("model_error", &ctx, Value::Object(f));
        }
    }
    res
}

fn call_ids() -> (String, usize) {
    CALL.try_with(|s| {
        let s = s.borrow();
        (s.call_id.clone(), s.attempts.len() + 1)
    })
    .unwrap_or_default()
}

/// Called with the exact request bytes of every HTTP attempt (including internal retries).
pub fn note_attempt_request(
    bytes: &[u8],
    endpoint: &ModelEndpoint,
    method: &str,
    url: &reqwest::Url,
    headers: &reqwest::header::HeaderMap,
) {
    let _ = CALL.try_with(|s| {
        let mut s = s.borrow_mut();
        if let Some(prev) = s.last.take() {
            s.attempts.push(prev);
        }
        let mut d = describe_request(bytes);
        if let Value::Object(m) = &mut d {
            m.insert("attempt".into(), json!(s.attempts.len() + 1));
        }
        if let Value::Object(m) = &mut d {
            m.insert("request_method".into(), json!(method));
            m.insert("request_url".into(), json!(sanitize_url(url)));
            m.insert("request_headers".into(), diag_request_headers(headers));
        }
        s.last = Some(d);
    });
    let _ = endpoint;
}

/// Response-side transport facts (final URL after redirects, HTTP version).
pub fn note_attempt_response_meta(resp: &reqwest::Response) {
    let _ = CALL.try_with(|s| {
        let mut s = s.borrow_mut();
        if let Some(Value::Object(m)) = s.last.as_mut() {
            m.insert("response_url".into(), json!(sanitize_url(resp.url())));
            m.insert("http_version".into(), json!(format!("{:?}", resp.version())));
        }
    });
}

/// Called when an HTTP attempt receives response headers.
pub fn note_attempt_response(status: u16, headers: &reqwest::header::HeaderMap) {
    let _ = CALL.try_with(|s| {
        let mut s = s.borrow_mut();
        if let Some(Value::Object(m)) = s.last.as_mut() {
            m.insert("http_status".into(), json!(status));
            m.insert("response_headers".into(), diag_headers(headers));
        }
    });
}

/// Called for a failed HTTP attempt with the provider error body.
pub fn note_attempt_error(status: u16, headers: &reqwest::header::HeaderMap, body: &str) {
    note_attempt_response(status, headers);
    let parsed = serde_json::from_str::<Value>(body).ok();
    let text: String = crate::redact_secrets(body).chars().take(4000).collect();
    let _ = CALL.try_with(|s| {
        let mut s = s.borrow_mut();
        if let Some(Value::Object(m)) = s.last.as_mut() {
            if let Some(p) = &parsed {
                m.insert("error_body_fields".into(), redact_value(p));
            }
            m.insert("error_body_text".into(), json!(text));
        }
    });
    let (call_id, attempt) = call_ids();
    log_here(
        "provider_http_error",
        json!({
            "call_id": call_id,
            "attempt": attempt,
            "http_status": status,
            "response_headers": diag_headers(headers),
            "error_body_fields": parsed.as_ref().map(redact_value),
            "error_body_text": text,
        }),
    );
}

/// Records a transport-level failure (no HTTP response).
pub fn note_transport_error(err: &str) {
    let (call_id, attempt) = call_ids();
    log_here(
        "provider_transport_error",
        json!({
            "call_id": call_id,
            "attempt": attempt,
            "error": crate::redact_secrets(err).chars().take(2000).collect::<String>(),
        }),
    );
}

/// Records an internal retry/refresh decision inside send_json or the engine retry loop.
pub fn note_decision(kind: &str, fields: Value) {
    let (call_id, attempt) = call_ids();
    let mut m = match fields {
        Value::Object(m) => m,
        other => {
            let mut m = Map::new();
            m.insert("detail".into(), other);
            m
        }
    };
    m.insert("call_id".into(), json!(call_id));
    m.insert("attempt".into(), json!(attempt));
    m.insert("decision".into(), json!(kind));
    log_here("retry_or_refresh_decision", Value::Object(m));
}

/// Records the terminal Responses object (usage details and cache diagnostics).
pub fn note_completed(v: &Value) {
    let _ = CALL.try_with(|s| {
        s.borrow_mut().completed = Some(v.clone());
    });
}

/// Records usage from a non-Responses provider.
pub fn note_usage_value(u: &Value) {
    let _ = CALL.try_with(|s| {
        let mut s = s.borrow_mut();
        if s.completed.is_none() {
            s.completed = Some(json!({ "usage": u }));
        }
    });
}

/// Records a ChatGPT token refresh on the worker. Never logs the token.
pub fn note_token_refresh(
    profile_id: &str,
    trigger: &str,
    expiry_before_ms: Option<i64>,
    result: &Result<Option<i64>, String>,
) {
    let now = now_ms();
    let (ok, err, after) = match result {
        Ok(exp) => (true, None, *exp),
        Err(e) => (false, Some(e.clone()), None),
    };
    log_here(
        "chatgpt_token_refresh",
        json!({
            "profile_id": profile_id,
            "trigger": trigger,
            "success": ok,
            "error": err.map(|e| crate::redact_secrets(&e)),
            "expiry_remaining_before_ms": expiry_before_ms.map(|e| e - now),
            "new_expiry_remaining_ms": after.filter(|e| *e > 0).map(|e| e - now),
        }),
    );
}

#[cfg(test)]
mod diag_redaction_tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue};

    #[test]
    fn request_headers_never_contain_secret_values() {
        let mut h = HeaderMap::new();
        h.insert("authorization", HeaderValue::from_static("Bearer SECRETVALUE"));
        h.insert("chatgpt-account-id", HeaderValue::from_static("acct-SECRET"));
        h.insert("cookie", HeaderValue::from_static("a=SECRET"));
        h.insert("session_id", HeaderValue::from_static("SESSIONSECRET"));
        h.insert("originator", HeaderValue::from_static("codex"));
        let v = diag_request_headers(&h).to_string();
        assert!(!v.contains("SECRET"), "{v}");
        assert!(v.contains("originator"));
        assert!(v.contains("authorization"));
    }

    #[test]
    fn response_headers_keep_routing_and_drop_secrets() {
        let mut h = HeaderMap::new();
        h.insert("set-cookie", HeaderValue::from_static("x=SECRET"));
        h.insert("x-request-id", HeaderValue::from_static("req_1"));
        h.insert("server", HeaderValue::from_static("cloudflare"));
        h.insert("cf-ray", HeaderValue::from_static("abc-SJC"));
        let v = diag_headers(&h);
        assert_eq!(v["x-request-id"], "req_1");
        assert_eq!(v["server"], "cloudflare");
        assert_eq!(v["cf-ray"], "abc-SJC");
        assert!(v.get("set-cookie").is_none());
        assert!(!v.to_string().contains("SECRET"));
    }

    #[test]
    fn url_is_sanitized() {
        let u = reqwest::Url::parse("https://user:pw@example.com/v1/responses?api_key=SECRET&x=1").unwrap();
        let s = sanitize_url(&u);
        assert!(!s.contains("SECRET") && !s.contains("pw"), "{s}");
        assert!(s.contains("x=1"));
    }

    #[test]
    fn diff_shows_changed_lines() {
        let (d, t) = line_diff("a\nb\nc\n", "a\nB\nc\n");
        assert!(!t);
        assert!(d.contains("- b\n") && d.contains("+ B\n"), "{d}");
    }
}
