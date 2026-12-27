//! Persistent WebSocket transport for OpenAI / Sign in with ChatGPT Responses API.
//!
//! Uses `wss://api.openai.com/v1/responses` with `session-id`, `thread-id`, and
//! `x-codex-turn-state` affinity headers, reusing one connection per
//! `(ws_url, profile_id, cache_key)` across turns and continuing incrementally via
//! `previous_response_id` whenever the input prefix matches.

use super::*;
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{
        self,
        client::IntoClientRequest,
        http::header::{HeaderName, HeaderValue},
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

/// Proactively reconnect before OpenAI's 60-minute WebSocket connection lifetime limit.
const WS_MAX_CONNECTION_AGE: Duration = Duration::from_secs(55 * 60);
const WS_POOL_MAX_SLOTS: usize = 64;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct WsPoolKey {
    ws_url: String,
    profile_id: String,
    cache_key: String,
}

struct WsSession {
    stream: WsStream,
    connected_at: Instant,
    last_response_id: Option<String>,
    last_full_input: Vec<Value>,
    last_tools_hash: String,
    last_model: String,
    expected_output: Vec<Value>,
}

impl WsSession {
    fn is_expired(&self) -> bool {
        self.connected_at.elapsed() >= WS_MAX_CONNECTION_AGE
    }
}

#[derive(Default)]
pub(super) struct ResponsesWsPool {
    slots: std::sync::Mutex<HashMap<WsPoolKey, Arc<tokio::sync::Mutex<Option<WsSession>>>>>,
}

impl ResponsesWsPool {
    fn slot(&self, key: WsPoolKey) -> Arc<tokio::sync::Mutex<Option<WsSession>>> {
        let mut map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= WS_POOL_MAX_SLOTS && !map.contains_key(&key) {
            map.retain(|_, slot| {
                if let Ok(guard) = slot.try_lock() {
                    guard.as_ref().is_some_and(|s| !s.is_expired())
                } else {
                    true
                }
            });
        }
        map.entry(key)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(None)))
            .clone()
    }
}

pub(super) enum WsCallOutcome {
    Done(Result<LlmResponse, LlmError>),
    FallbackHttp(String),
}

/// Returns true when the Responses call should use persistent WebSocket transport.
///
/// Production ChatGPT endpoints (`https://api.openai.com/v1/responses`) and explicit
/// `ws://` / `wss://` endpoints use WebSocket. Plain `http://` endpoints stay on HTTP SSE
/// so local HTTP proxies and HTTP mock servers continue working without upgrade probes.
pub(super) fn should_use_responses_websocket(endpoint: &ModelEndpoint, resolved_url: &str) -> bool {
    ProviderKind::try_from(endpoint.kind) == Ok(ProviderKind::Chatgpt)
        && (resolved_url.starts_with("https://")
            || resolved_url.starts_with("wss://")
            || resolved_url.starts_with("ws://"))
}

pub(super) fn to_ws_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_string()
    }
}

pub(super) fn to_http_fallback_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = url.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        url.to_string()
    }
}

fn is_assistant_input_item(item: &Value) -> bool {
    match item.get("type").and_then(Value::as_str) {
        Some("reasoning" | "function_call") => true,
        Some("message") => item.get("role").and_then(Value::as_str) == Some("assistant"),
        _ => false,
    }
}

/// Computes the incremental `input` tail to send alongside `previous_response_id`.
///
/// The server's `previous_response_id` state already includes `prev_input` plus the
/// assistant output items produced by that response. When `current_input` starts with
/// `prev_input`, followed by the replayed assistant output items and then one or more
/// new user / `function_call_output` items, only the new trailing items need to be sent.
fn compute_incremental_input(prev_input: &[Value], current_input: &[Value]) -> Option<Vec<Value>> {
    if prev_input.is_empty() || current_input.len() <= prev_input.len() {
        return None;
    }
    if current_input[..prev_input.len()] != *prev_input {
        return None;
    }
    let tail = &current_input[prev_input.len()..];
    let skip_assistant = tail
        .iter()
        .take_while(|item| is_assistant_input_item(item))
        .count();
    let delta = &tail[skip_assistant..];
    if delta.is_empty() || delta.iter().any(is_assistant_input_item) {
        return None;
    }
    Some(delta.to_vec())
}

fn build_ws_create_payload(
    full_body: &Value,
    prev_id: Option<&str>,
    delta_input: Option<&[Value]>,
) -> Value {
    let mut obj = full_body.as_object().cloned().unwrap_or_default();
    obj.insert("type".to_string(), json!("response.create"));
    // OpenAI Responses WebSocket `response.create` does not accept `stream` or `background`.
    obj.remove("stream");
    obj.remove("background");
    if let (Some(pid), Some(delta)) = (prev_id, delta_input) {
        obj.insert("previous_response_id".to_string(), json!(pid));
        obj.insert("input".to_string(), Value::Array(delta.to_vec()));
    } else {
        obj.remove("previous_response_id");
    }
    Value::Object(obj)
}

fn build_ws_upgrade_request(
    ws_url: &str,
    token: &SecretApiKey,
    cache_key: Option<&str>,
    turn_state: Option<&str>,
    extra_headers: &HashMap<String, String>,
) -> Result<tungstenite::handshake::client::Request, LlmError> {
    let mut req = ws_url
        .into_client_request()
        .map_err(|e| LlmError::Config(format!("invalid WebSocket URL: {e}")))?;
    let headers = req.headers_mut();
    if !token.is_empty() {
        let mut auth = HeaderValue::from_str(&format!("Bearer {}", token.expose()))
            .map_err(|_| LlmError::Config("invalid OAuth token".into()))?;
        auth.set_sensitive(true);
        headers.insert(HeaderName::from_static("authorization"), auth);
    }
    let mut has_session_id = false;
    let mut has_thread_id = false;
    let mut has_turn_state = false;
    for (k, v) in extra_headers {
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("x-harness-")
            || lower == "authorization"
            || lower == "host"
            || lower == "upgrade"
            || lower == "connection"
            || lower.starts_with("sec-websocket-")
        {
            continue;
        }
        if lower == "session-id" {
            has_session_id = true;
        } else if lower == "thread-id" {
            has_thread_id = true;
        } else if lower == "x-codex-turn-state" {
            has_turn_state = true;
        }
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            headers.insert(name, val);
        }
    }
    if let Some(ck) = cache_key.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(val) = HeaderValue::from_str(ck) {
            if !has_session_id {
                headers.insert(HeaderName::from_static("session-id"), val.clone());
            }
            if !has_thread_id {
                headers.insert(HeaderName::from_static("thread-id"), val);
            }
        }
    }
    if !has_turn_state {
        if let Some(ts) = turn_state.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(val) = HeaderValue::from_str(ts) {
                headers.insert(HeaderName::from_static("x-codex-turn-state"), val);
            }
        }
    }
    Ok(req)
}

fn ws_handshake_auth_status(err: &tungstenite::Error) -> Option<u16> {
    if let tungstenite::Error::Http(resp) = err {
        let status = resp.status().as_u16();
        if status == 401
            || (status == 400
                && resp
                    .headers()
                    .contains_key("x-openai-authorization-error"))
        {
            return Some(status);
        }
    }
    None
}

impl LlmClient {
    async fn connect_responses_ws(
        &self,
        ws_url: &str,
        endpoint: &ModelEndpoint,
        dispatched_secret: &SecretApiKey,
        cache_key: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Result<WsSession, String>, LlmError> {
        let mut token = self
            .resolve_chatgpt_bearer_token(endpoint, dispatched_secret, cancel)
            .await?;
        let mut auth_retried = false;
        loop {
            let turn_state = cache_key.and_then(|ck| {
                self.responses_meta
                    .lock()
                    .ok()
                    .and_then(|m| m.turn_state(ck))
            });
            let request = build_ws_upgrade_request(
                ws_url,
                &token,
                cache_key,
                turn_state.as_deref(),
                &endpoint.extra_headers,
            )?;
            let connected = tokio::select! {
                _ = cancel.cancelled() => return Err(LlmError::Cancelled),
                res = connect_async(request) => res,
            };
            match connected {
                Ok((stream, resp)) => {
                    if let Some(ck) = cache_key.map(str::trim).filter(|s| !s.is_empty()) {
                        if let Some(ts) = resp
                            .headers()
                            .get("x-codex-turn-state")
                            .and_then(|v| v.to_str().ok())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            if let Ok(mut rm) = self.responses_meta.lock() {
                                rm.record_turn_state(ck, ts);
                            }
                        }
                    }
                    return Ok(Ok(WsSession {
                        stream,
                        connected_at: Instant::now(),
                        last_response_id: None,
                        last_full_input: Vec::new(),
                        last_tools_hash: String::new(),
                        last_model: String::new(),
                        expected_output: Vec::new(),
                    }));
                }
                Err(e) => {
                    if let Some(status) = ws_handshake_auth_status(&e) {
                        if !auth_retried && self.has_chatgpt_refresh() {
                            auth_retried = true;
                            let trigger = if status == 401 {
                                "ws_reactive_401"
                            } else {
                                "ws_reactive_400"
                            };
                            if let Ok(fresh) = self
                                .refresh_chatgpt_token_for_ws(&endpoint.profile_id, trigger, cancel)
                                .await?
                            {
                                token = fresh;
                                continue;
                            }
                        }
                    }
                    return Ok(Err(redact_secrets(&e.to_string())));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn call_openai_responses_ws<F>(
        &self,
        resolved_url: &str,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        full_body: &Value,
        fp: &ResponsesPrefixFingerprint,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> WsCallOutcome
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let ws_url = to_ws_url(resolved_url);
        let cache_key = req
            .prompt_cache_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty());
        let pool_key = WsPoolKey {
            ws_url: ws_url.clone(),
            profile_id: endpoint.profile_id.clone(),
            cache_key: cache_key.unwrap_or("__default__").to_string(),
        };
        let slot = self.ws_pool.slot(pool_key);
        let mut guard = tokio::select! {
            _ = cancel.cancelled() => return WsCallOutcome::Done(Err(LlmError::Cancelled)),
            g = slot.lock() => g,
        };

        let full_input: Vec<Value> = full_body
            .get("input")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let meta = ResponseMeta {
            status: 101,
            content_type: "application/websocket+json".to_string(),
        };

        let mut force_full_input = false;
        let mut emitted_any_delta = false;

        for attempt in 0..2 {
            // The pool remains empty across every await. Dropping this future (including
            // an outer timeout) must also drop any socket with an outstanding request.
            let existing = guard.take().filter(|s| !s.is_expired());
            let reused_connection = existing.is_some();
            let mut session = if let Some(existing) = existing {
                existing
            } else {
                match self
                    .connect_responses_ws(&ws_url, endpoint, secret, cache_key, cancel)
                    .await
                {
                    Ok(Ok(session)) => session,
                    Ok(Err(reason)) => {
                        if attempt == 0 && !emitted_any_delta {
                            diagnostics::note_decision(
                                "ws_handshake_fallback_http",
                                json!({ "reason": reason }),
                            );
                            tracing::warn!(
                                ws_url = %ws_url,
                                reason = %reason,
                                "ChatGPT WebSocket handshake failed; falling back to HTTP SSE"
                            );
                            return WsCallOutcome::FallbackHttp(reason);
                        }
                        return WsCallOutcome::Done(Err(meta.stream_failure(
                            format!("WebSocket reconnect failed: {reason}"),
                            true,
                            &StreamDiag::default(),
                            "",
                        )));
                    }
                    Err(e) => return WsCallOutcome::Done(Err(e)),
                }
            };

            let can_continue = !force_full_input
                && reused_connection
                && session.last_model == endpoint.model.trim()
                && session.last_tools_hash == fp.tools_hash;
            let (prev_id, delta_input) = if can_continue {
                match (
                    session.last_response_id.as_deref(),
                    compute_incremental_input(&session.last_full_input, &full_input),
                ) {
                    (Some(pid), Some(delta))
                        if !experiments::enabled("32")
                            || (!session.expected_output.is_empty()
                                && full_input[session.last_full_input.len()
                                    ..full_input.len() - delta.len()]
                                    == session.expected_output) =>
                    {
                        (Some(pid.to_string()), Some(delta))
                    }
                    _ => (None, None),
                }
            } else {
                (None, None)
            };

            let payload =
                build_ws_create_payload(full_body, prev_id.as_deref(), delta_input.as_deref());
            let payload_text = match serde_json::to_string(&payload) {
                Ok(s) => s,
                Err(e) => return WsCallOutcome::Done(Err(LlmError::Json(e))),
            };

            diagnostics::note_decision(
                "ws_response_create",
                json!({
                    "reused_connection": reused_connection,
                    "incremental": prev_id.is_some(),
                    "previous_response_id": prev_id,
                    "sent_input_items": payload.get("input").and_then(Value::as_array).map_or(0, Vec::len),
                    "full_input_items": full_input.len(),
                }),
            );

            let send_res = tokio::select! {
                _ = cancel.cancelled() => {
                    return WsCallOutcome::Done(Err(LlmError::Cancelled));
                }
                r = session.stream.send(Message::Text(payload_text.into())) => r,
            };
            if let Err(e) = send_res {
                if attempt == 0 && !emitted_any_delta {
                    force_full_input = true;
                    tracing::info!("stale ChatGPT WebSocket connection ({e}); reconnecting");
                    continue;
                }
                return WsCallOutcome::Done(Err(meta.stream_failure(
                    format!("WebSocket send error: {e}"),
                    true,
                    &StreamDiag::default(),
                    "",
                )));
            }

            let mut acc = ResponsesStreamAccumulator::new();
            let mut socket_closed_or_errored: Option<String> = None;

            loop {
                let next_msg = tokio::select! {
                    _ = cancel.cancelled() => {
                        return WsCallOutcome::Done(Err(LlmError::Cancelled));
                    }
                    m = session.stream.next() => m,
                };
                match next_msg {
                    Some(Ok(Message::Text(text))) => {
                        acc.feed_raw("", &text, self, &mut |d| {
                            emitted_any_delta = true;
                            on_delta(d);
                        });
                        if acc.is_terminal() {
                            break;
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        let _ = session.stream.send(Message::Pong(data)).await;
                    }
                    Some(Ok(Message::Pong(_))) | Some(Ok(Message::Frame(_))) => {}
                    Some(Ok(Message::Binary(_))) => {}
                    Some(Ok(Message::Close(_))) => {
                        socket_closed_or_errored = Some("WebSocket closed by server".to_string());
                        break;
                    }
                    Some(Err(e)) => {
                        socket_closed_or_errored = Some(format!("WebSocket read error: {e}"));
                        break;
                    }
                    None => {
                        socket_closed_or_errored =
                            Some("WebSocket stream ended unexpectedly".to_string());
                        break;
                    }
                }
            }

            // Handle recoverable WS-specific error codes before emitting any deltas.
            if attempt == 0 && !emitted_any_delta {
                let err_code = acc.error_code().unwrap_or("");
                if err_code == "previous_response_not_found" && prev_id.is_some() {
                    force_full_input = true;
                    diagnostics::note_decision(
                        "ws_previous_response_not_found_retry",
                        json!({ "previous_response_id": prev_id }),
                    );
                    continue;
                }
                if err_code == "websocket_connection_limit_reached"
                    || (socket_closed_or_errored.is_some() && !acc.is_terminal())
                {
                    force_full_input = true;
                    diagnostics::note_decision(
                        "ws_reconnect_retry",
                        json!({
                            "reason": socket_closed_or_errored.as_deref().unwrap_or(err_code)
                        }),
                    );
                    continue;
                }
            }

            match acc.finish(&meta, &endpoint.model, fp) {
                Ok(resp) => {
                    if experiments::enabled("32") {
                        // Use the same serializer as the next full request, including
                        // normalized tool JSON, reasoning and message metadata.
                        let replay = self.responses_meta.lock().ok();
                        session.expected_output = encode_responses_input_with_meta(
                            &[ChatMessage {
                                id: self.message_id.clone(),
                                role: "assistant".into(),
                                blocks: resp.blocks.clone(),
                                ..Default::default()
                            }],
                            Some(CHATGPT_TOOL_NAMESPACE),
                            true,
                            is_gpt6_2_or_later(&endpoint.model),
                            replay.as_deref(),
                        );
                    }
                    session.last_response_id = resp.response_id.clone();
                    session.last_full_input = full_input;
                    session.last_tools_hash = fp.tools_hash.clone();
                    session.last_model = endpoint.model.trim().to_string();
                    *guard = Some(session);
                    return WsCallOutcome::Done(Ok(resp));
                }
                Err(e) => return WsCallOutcome::Done(Err(e)),
            }
        }

        WsCallOutcome::Done(Err(meta.stream_failure(
            "WebSocket request failed after reconnect".to_string(),
            true,
            &StreamDiag::default(),
            "",
        )))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    include!("ws_batch5_tests.rs");
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request as ServerRequest, Response as ServerResponse};

    #[test]
    fn incremental_input_skips_replayed_assistant_output_and_keeps_new_items() {
        let dev = json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "sys"}]});
        let user1 = json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]});
        let reasoning1 = json!({"type": "reasoning", "summary": [], "encrypted_content": "enc1"});
        let fc1 = json!({"type": "function_call", "call_id": "c1", "name": "read_file", "arguments": "{}"});
        let fco1 = json!({"type": "function_call_output", "call_id": "c1", "output": "ok"});

        let turn1 = vec![dev.clone(), user1.clone()];
        let turn2 = vec![
            dev.clone(),
            user1.clone(),
            reasoning1.clone(),
            fc1.clone(),
            fco1.clone(),
        ];
        let delta = compute_incremental_input(&turn1, &turn2).expect("incremental delta");
        assert_eq!(delta, vec![fco1.clone()]);

        // Prefix mutation (compaction) must disable incremental continuation.
        let mut compacted = turn2.clone();
        compacted[1] = json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "summary"}]});
        assert!(compute_incremental_input(&turn1, &compacted).is_none());
    }

    #[test]
    fn ws_create_payload_omits_stream_and_sets_previous_response_id() {
        let full = json!({
            "model": "gpt-6.3-astra",
            "input": [{"type": "message", "role": "user", "content": []}],
            "store": false,
            "stream": true,
            "service_tier": "priority",
            "background": false
        });
        let delta = vec![json!({"type": "function_call_output", "call_id": "c1", "output": "hi"})];
        let p = build_ws_create_payload(&full, Some("resp_1"), Some(&delta));
        assert_eq!(p["type"], "response.create");
        assert!(p.get("stream").is_none());
        assert!(p.get("background").is_none());
        assert_eq!(p["service_tier"], "priority");
        assert_eq!(p["previous_response_id"], "resp_1");
        assert_eq!(p["input"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn persistent_ws_reuses_socket_sends_affinity_headers_and_continues_incrementally() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured_headers = Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let captured_payloads = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let conn_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));

        let hdrs_clone = captured_headers.clone();
        let payloads_clone = captured_payloads.clone();
        let conns_clone = conn_count.clone();

        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            conns_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut ws = accept_hdr_async(tcp, |req: &ServerRequest, mut resp: ServerResponse| {
                for (k, v) in req.headers() {
                    hdrs_clone.lock().unwrap().push((
                        k.as_str().to_ascii_lowercase(),
                        v.to_str().unwrap_or("").to_string(),
                    ));
                }
                resp.headers_mut().insert(
                    HeaderName::from_static("x-codex-turn-state"),
                    HeaderValue::from_static("ws-sticky-1"),
                );
                Ok(resp)
            })
            .await
            .unwrap();

            // Turn 1
            let msg1 = ws.next().await.unwrap().unwrap();
            let v1: Value = serde_json::from_str(msg1.to_text().unwrap()).unwrap();
            payloads_clone.lock().unwrap().push(v1);
            let ev1 = json!({
                "type": "response.completed",
                "response": {
                    "id": "resp_ws_1",
                    "status": "completed",
                    "output": [
                        {
                            "type": "function_call",
                            "id": "fc_1",
                            "call_id": "call_1",
                            "name": "read_file",
                            "arguments": "{\"path\":\"a.rs\"}",
                            "status": "completed"
                        }
                    ],
                    "usage": {
                        "input_tokens": 1000,
                        "output_tokens": 20,
                        "input_tokens_details": { "cached_tokens": 0 }
                    }
                }
            });
            ws.send(Message::Text(ev1.to_string().into())).await.unwrap();

            // Turn 2 on the SAME WebSocket connection
            let msg2 = ws.next().await.unwrap().unwrap();
            let v2: Value = serde_json::from_str(msg2.to_text().unwrap()).unwrap();
            payloads_clone.lock().unwrap().push(v2);
            let ev2 = json!({
                "type": "response.completed",
                "response": {
                    "id": "resp_ws_2",
                    "status": "completed",
                    "output": [
                        {
                            "type": "message",
                            "content": [{ "type": "output_text", "text": "done" }]
                        }
                    ],
                    "usage": {
                        "input_tokens": 1200,
                        "output_tokens": 15,
                        "input_tokens_details": { "cached_tokens": 960 }
                    }
                }
            });
            ws.send(Message::Text(ev2.to_string().into())).await.unwrap();
        });

        let client = LlmClient::new();
        let ep = ModelEndpoint {
            profile_id: "chatgpt-p1".into(),
            kind: ProviderKind::Chatgpt as i32,
            base_url: format!("ws://{addr}/v1"),
            api_key: "oauth-token-123".into(),
            model: "gpt-6.3-astra".into(),
            stream: true,
            ..Default::default()
        };
        let req1 = LlmRequest {
            system: "Static prompt".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("Check a.rs".into())),
                }],
                ..Default::default()
            }],
            tools: vec![],
            prompt_cache_key: Some("sess-ws-42".into()),
            runtime_context: Some("round 1".into()),
            is_main_turn: true,
            comparison_response_id: None,
        };
        let r1 = client
            .complete_streaming(&ep, &req1, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(r1.response_id.as_deref(), Some("resp_ws_1"));

        let mut req2 = req1.clone();
        req2.runtime_context = Some("round 2".into());
        req2.messages.push(ChatMessage {
            role: "assistant".into(),
            blocks: r1.blocks.clone(),
            ..Default::default()
        });
        req2.messages.push(ChatMessage {
            role: "user".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::ToolResult(
                    harness_proto::harness::v1::ToolResult {
                        tool_use_id: "call_1".into(),
                        content: "fn main() {}".into(),
                        is_error: false,
                        images: vec![],
                    },
                )),
            }],
            ..Default::default()
        });
        let r2 = client
            .complete_streaming(&ep, &req2, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(r2.response_id.as_deref(), Some("resp_ws_2"));
        assert_eq!(r2.usage.cache_read_tokens, 960);

        assert_eq!(conn_count.load(std::sync::atomic::Ordering::SeqCst), 1);
        let hdrs = captured_headers.lock().unwrap();
        assert!(hdrs
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer oauth-token-123"));
        assert!(hdrs
            .iter()
            .any(|(k, v)| k == "session-id" && v == "sess-ws-42"));
        assert!(hdrs
            .iter()
            .any(|(k, v)| k == "thread-id" && v == "sess-ws-42"));

        let payloads = captured_payloads.lock().unwrap();
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["type"], "response.create");
        assert!(payloads[0].get("stream").is_none());
        assert!(payloads[0].get("previous_response_id").is_none());
        assert_eq!(payloads[0]["input"].as_array().unwrap().len(), 2);

        assert_eq!(payloads[1]["type"], "response.create");
        assert_eq!(payloads[1]["previous_response_id"], "resp_ws_1");
        assert_eq!(payloads[1]["input"].as_array().unwrap().len(), 1);
        assert_eq!(payloads[1]["input"][0]["type"], "function_call_output");
        assert_eq!(payloads[1]["input"][0]["call_id"], "call_1");
    }

    #[tokio::test]
    async fn ws_handshake_failure_gracefully_falls_back_to_http_sse() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            // Connection 1: reject WebSocket upgrade with HTTP 426 Upgrade Required.
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s1.read(&mut buf).await;
            let _ = s1
                .write_all(b"HTTP/1.1 426 Upgrade Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = s1.shutdown().await;

            // Connection 2: accept HTTP POST fallback and return SSE.
            let (mut s2, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let n = s2.read(&mut tmp).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(pos) = text.find("\r\n\r\n") {
                    let len = text[..pos]
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            let sse = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"fallback-ok\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = s2.write_all(resp.as_bytes()).await;
            let _ = s2.shutdown().await;
        });

        let client = LlmClient::new();
        let ep = ModelEndpoint {
            profile_id: "chatgpt-fb".into(),
            kind: ProviderKind::Chatgpt as i32,
            base_url: format!("ws://{addr}/v1"),
            api_key: "oauth-token-fb".into(),
            model: "gpt-6.3-astra".into(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: String::new(),
            messages: vec![ChatMessage {
                role: "user".into(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("hi".into())),
                }],
                ..Default::default()
            }],
            tools: vec![],
            prompt_cache_key: Some("sess-fb".into()),
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: None,
        };
        let resp = client
            .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        let text: String = resp
            .blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Some(content_block::Kind::Text(t)) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "fallback-ok");
    }
    #[tokio::test]
    async fn disconnect_after_valid_tool_json_is_not_success() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await.unwrap().unwrap();
            for event in [
                json!({"type":"response.output_item.added","item":{"id":"i","call_id":"c","type":"function_call","name":"write_file"}}),
                json!({"type":"response.function_call_arguments.delta","item_id":"i","delta":"{}","usage":{"input_tokens":8}}),
            ] {
                ws.send(Message::Text(event.to_string().into()))
                    .await
                    .unwrap();
            }
            ws.close(None).await.unwrap();
        });
        let ep = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            base_url: format!("ws://{addr}/v1"),
            api_key: "test".into(),
            model: "gpt-6.3-astra".into(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "static".into(),
            messages: vec![],
            tools: vec![],
            prompt_cache_key: Some("test-ws".into()),
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: None,
        };
        let err = LlmClient::new()
            .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
            .await
            .unwrap_err();
        assert!(err.is_retryable());
        assert!(
            matches!(err, crate::LlmError::StreamFailure { usage, .. } if usage.input_tokens == 8)
        );
    }
}
