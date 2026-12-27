use super::*;
use base64::Engine;
use reqwest::header::{HeaderValue, AUTHORIZATION, RETRY_AFTER};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// A ChatGPT access token refreshed through the Control Plane, with its optional expiry
/// (Unix milliseconds). Kept strictly in memory.
#[derive(Clone)]
pub struct RefreshedToken {
    pub access_token: String,
    pub expires_at_unix_ms: Option<i64>,
}

impl RefreshedToken {
    pub fn new(access_token: impl Into<String>) -> Self {
        Self {
            access_token: access_token.into(),
            expires_at_unix_ms: None,
        }
    }
}

impl std::fmt::Debug for RefreshedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshedToken")
            .field("access_token", &"***")
            .field("expires_at_unix_ms", &self.expires_at_unix_ms)
            .finish()
    }
}

type Refresh = Arc<
    dyn Fn(String) -> futures_util::future::BoxFuture<'static, Result<RefreshedToken, String>>
        + Send
        + Sync,
>;

/// Internal transport key set by the Control Plane in `ModelEndpoint.extra_headers` carrying the
/// dispatched ChatGPT access token expiry (Unix ms). Never forwarded to a provider.
pub const CHATGPT_TOKEN_EXPIRES_AT_HEADER: &str = "x-harness-chatgpt-token-expires-at-unix-ms";
/// Prefix of the expiry carried by the Control Plane in `TokenRefreshResponse.error` on success.
pub const CHATGPT_REFRESH_EXPIRY_PREFIX: &str = "expires_at_unix_ms=";
/// Refresh proactively when the ChatGPT token has at most this long left.
const PROACTIVE_REFRESH_WINDOW_MS: i64 = 5 * 60 * 1000;

#[derive(Clone)]
struct CachedToken {
    key: SecretApiKey,
    expires_at_unix_ms: Option<i64>,
}

#[derive(Default)]
pub(super) struct Credentials {
    refresh: Option<Refresh>,
    tokens: tokio::sync::Mutex<HashMap<String, Result<CachedToken, String>>>,
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Parses the expiry the Control Plane puts in a successful refresh response's `error` field.
pub fn parse_refresh_expiry(error_field: &str) -> Option<i64> {
    error_field
        .trim()
        .strip_prefix(CHATGPT_REFRESH_EXPIRY_PREFIX)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|v| *v > 0)
}

/// Reads the `exp` claim (seconds) from a JWT access token without verifying it.
fn jwt_expiry_unix_ms(token: &str) -> Option<i64> {
    let mut parts = token.split('.');
    let (_h, payload, _s) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    let exp = claims.get("exp")?.as_f64()?;
    (exp > 0.0).then_some((exp * 1000.0) as i64)
}

fn parse_expiry_header(value: &str) -> Option<i64> {
    value.trim().parse::<i64>().ok().filter(|v| *v > 0)
}

/// Safe diagnostic response headers for provider errors. Never includes auth/cookie headers.
fn diagnostic_suffix(headers: &reqwest::header::HeaderMap) -> String {
    let mut parts = Vec::new();
    for name in ["x-openai-authorization-error", "x-request-id"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            let v: String = v.chars().filter(|c| !c.is_control()).take(128).collect();
            parts.push(format!("{name}: {v}"));
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", parts.join(", "))
    }
}

fn is_null_or_absent(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

/// The ChatGPT backend answers an expired/invalid OAuth token with a generic
/// `{"error":{"message":"Bad Request","type":null,"code":null,"param":null},"status":400}`
/// (often with `x-openai-authorization-error`) instead of 401.
fn is_chatgpt_auth_400(headers: &reqwest::header::HeaderMap, body: &str) -> bool {
    if headers.contains_key("x-openai-authorization-error") {
        return true;
    }
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Some(err) = v.get("error").filter(|e| e.is_object()) else {
        return false;
    };
    err.get("message").and_then(Value::as_str) == Some("Bad Request")
        && is_null_or_absent(err.get("type"))
        && is_null_or_absent(err.get("code"))
        && is_null_or_absent(err.get("param"))
}

/// Removes `prompt_cache_options.comparison_response_id`; drops `prompt_cache_options` if empty.
fn strip_comparison_response_id(body: &mut Value) -> bool {
    let Some(opts) = body
        .get_mut("prompt_cache_options")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    if opts.remove("comparison_response_id").is_none() {
        return false;
    }
    if opts.is_empty() {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("prompt_cache_options");
        }
    }
    true
}

fn retry_after(value: &str) -> Option<Duration> {
    value
        .parse::<u32>()
        .ok()
        .map(|s| Duration::from_secs(s.into()))
        .or_else(|| {
            httpdate::parse_http_date(value)
                .ok()
                .map(|at| at.duration_since(SystemTime::now()).unwrap_or_default())
        })
}

// Only touch provider metadata, never a same-named property in a tool schema.
fn downgrade(body: &mut Value, error: &str, implicit_limit: bool) -> bool {
    let parsed = serde_json::from_str::<Value>(error).ok();
    let detail = parsed.as_ref().and_then(|v| v.get("error"));
    let parameter = detail
        .and_then(|v| v.get("param"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let message = detail
        .and_then(|v| v.get("message"))
        .and_then(Value::as_str)
        .unwrap_or(error)
        .to_ascii_lowercase();
    let field = parameter.unwrap_or(&message);
    let mentions = |key: &str| {
        field
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|s| s == key)
    };
    let code = detail
        .and_then(|v| v.get("code"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let e = format!("{message} {code}");
    if ![
        "unsupported",
        "not supported",
        "does not support",
        "unknown",
        "unrecognized",
        "not allowed",
        "not permitted",
        "unexpected",
        "invalid",
        "extra inputs",
        "exceed",
        "maximum",
        "less than",
        "at most",
        "too large",
        "too high",
        "不支持",
    ]
    .iter()
    .any(|s| e.contains(s))
    {
        return false;
    }
    for key in ["stream_options", "include"] {
        if mentions(key) && body.as_object_mut().and_then(|o| o.remove(key)).is_some() {
            return true;
        }
    }
    if mentions("prompt_cache_breakpoint") {
        // Safety net for any backend/model that rejects explicit cache breakpoints: drop the
        // marker from `input` content blocks and retry once without it.
        fn strip(v: &mut Value) -> bool {
            match v {
                Value::Object(map) => {
                    let mut changed = map.remove("prompt_cache_breakpoint").is_some();
                    for child in map.values_mut() {
                        changed |= strip(child);
                    }
                    changed
                }
                Value::Array(items) => items.iter_mut().fold(false, |acc, item| strip(item) | acc),
                _ => false,
            }
        }
        return body.get_mut("input").map(strip).unwrap_or(false);
    }
    if mentions("cache_control") {
        let mut changed = false;
        let mut strip = |items: &mut Value| {
            for item in items.as_array_mut().into_iter().flatten() {
                changed |= item
                    .as_object_mut()
                    .and_then(|o| o.remove("cache_control"))
                    .is_some();
            }
        };
        for key in ["system", "tools"] {
            if let Some(items) = body.get_mut(key) {
                strip(items)
            }
        }
        for msg in body["messages"].as_array_mut().into_iter().flatten() {
            strip(&mut msg["content"])
        }
        return changed;
    }
    if implicit_limit && mentions("max_tokens") && !is_prompt_too_long_text(&e) {
        if let Some(n) = body["max_tokens"].as_i64() {
            if n > 1024 {
                body["max_tokens"] = json!(if n > 4096 { 4096 } else { 1024 });
                return true;
            }
        }
    }
    false
}

fn set_bearer(request: &mut reqwest::Request, key: &SecretApiKey) -> Result<(), LlmError> {
    let mut value = HeaderValue::from_str(&format!("Bearer {}", key.expose()))
        .map_err(|_| LlmError::Config("invalid OAuth token".into()))?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(())
}

impl LlmClient {
    pub fn with_refresh(mut self, refresh: Refresh) -> Self {
        self.credentials = Arc::new(Credentials {
            refresh: Some(refresh),
            ..Default::default()
        });
        self
    }

    /// Forces a ChatGPT token refresh through the Control Plane and caches the result in memory.
    /// Returns the provider status text used in error messages on failure.
    async fn force_refresh_chatgpt(
        &self,
        profile_id: &str,
        cancel: &CancellationToken,
        cache_failure: bool,
    ) -> Result<Result<(), String>, LlmError> {
        let Some(refresh) = &self.credentials.refresh else {
            return Ok(Err("刷新不可用".into()));
        };
        let mut tokens = self.credentials.tokens.lock().await;
        let result = tokio::select! {
            _=cancel.cancelled()=>return Err(LlmError::Cancelled),
            result=refresh(profile_id.to_string())=>result,
        };
        match result {
            Ok(t) if !t.access_token.trim().is_empty() => {
                let expires_at_unix_ms = t
                    .expires_at_unix_ms
                    .filter(|v| *v > 0)
                    .or_else(|| jwt_expiry_unix_ms(&t.access_token));
                tokens.insert(
                    profile_id.to_string(),
                    Ok(CachedToken {
                        key: SecretApiKey::new(t.access_token),
                        expires_at_unix_ms,
                    }),
                );
                Ok(Ok(()))
            }
            Ok(_) => Ok(Err("控制端返回了空令牌".into())),
            Err(e) => {
                if cache_failure {
                    tokens.insert(profile_id.to_string(), Err(e.clone()));
                }
                Ok(Err(e))
            }
        }
    }

    /// Diagnostics only: expiry of the cached refreshed token for a profile, if any.
    pub(super) async fn cached_expiry_for_diag(&self, profile_id: &str) -> Option<i64> {
        self.credentials
            .tokens
            .lock()
            .await
            .get(profile_id)
            .and_then(|c| c.as_ref().ok())
            .and_then(|c| c.expires_at_unix_ms)
    }

    /// Resolves the active ChatGPT bearer token for a WebSocket handshake, performing
    /// proactive refresh within `PROACTIVE_REFRESH_WINDOW_MS` just like `send_json`.
    pub(super) async fn resolve_chatgpt_bearer_token(
        &self,
        ep: &ModelEndpoint,
        dispatched: &SecretApiKey,
        cancel: &CancellationToken,
    ) -> Result<SecretApiKey, LlmError> {
        let dispatched_expiry = ep
            .extra_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(CHATGPT_TOKEN_EXPIRES_AT_HEADER))
            .and_then(|(_, v)| parse_expiry_header(v));
        let cached = self
            .credentials
            .tokens
            .lock()
            .await
            .get(&ep.profile_id)
            .cloned();
        let (mut token, expiry) = match cached {
            Some(Ok(c)) => (c.key, c.expires_at_unix_ms),
            Some(Err(e)) => return Err(LlmError::Config(e)),
            None => (
                dispatched.clone(),
                dispatched_expiry.or_else(|| jwt_expiry_unix_ms(dispatched.expose())),
            ),
        };
        if self.credentials.refresh.is_some() {
            if let Some(exp) = expiry {
                if exp - now_unix_ms() <= PROACTIVE_REFRESH_WINDOW_MS {
                    let refresh_res = self
                        .force_refresh_chatgpt(&ep.profile_id, cancel, false)
                        .await?;
                    let new_exp = if refresh_res.is_ok() {
                        self.cached_expiry_for_diag(&ep.profile_id).await
                    } else {
                        None
                    };
                    crate::diagnostics::note_token_refresh(
                        &ep.profile_id,
                        "proactive_ws",
                        Some(exp),
                        &refresh_res.as_ref().map(|_| new_exp).map_err(|e| e.clone()),
                    );
                    if refresh_res.is_ok() {
                        if let Some(Ok(c)) = self
                            .credentials
                            .tokens
                            .lock()
                            .await
                            .get(&ep.profile_id)
                        {
                            token = c.key.clone();
                        }
                    } else if let Err(e) = refresh_res {
                        tracing::warn!(
                            "ChatGPT WS token for profile {} is near expiry; proactive refresh failed: {e}",
                            ep.profile_id
                        );
                    }
                }
            }
        }
        Ok(token)
    }

    /// Forces a reactive token refresh for WebSocket auth failures (HTTP 401/400 on upgrade).
    pub(super) async fn refresh_chatgpt_token_for_ws(
        &self,
        profile_id: &str,
        trigger: &str,
        cancel: &CancellationToken,
    ) -> Result<Result<SecretApiKey, String>, LlmError> {
        let refresh_res = self
            .force_refresh_chatgpt(profile_id, cancel, false)
            .await?;
        let new_exp = if refresh_res.is_ok() {
            self.cached_expiry_for_diag(profile_id).await
        } else {
            None
        };
        crate::diagnostics::note_token_refresh(
            profile_id,
            trigger,
            None,
            &refresh_res.as_ref().map(|_| new_exp).map_err(|e| e.clone()),
        );
        match refresh_res {
            Ok(()) => {
                if let Some(Ok(c)) = self.credentials.tokens.lock().await.get(profile_id) {
                    Ok(Ok(c.key.clone()))
                } else {
                    Ok(Err("刷新后未缓存有效令牌".into()))
                }
            }
            Err(e) => Ok(Err(e)),
        }
    }

    pub(super) fn has_chatgpt_refresh(&self) -> bool {
        self.credentials.refresh.is_some()
    }

    pub(super) async fn send_json(
        &self,
        builder: reqwest::RequestBuilder,
        mut body: Value,
        ep: &ModelEndpoint,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response, LlmError> {
        let chatgpt = ep.kind == ProviderKind::Chatgpt as i32;
        // At most one forced auth refresh-retry and one comparison_response_id strip-retry.
        let mut auth_retried = false;
        let mut comparison_stripped = false;
        let mut proactive_checked = false;
        // Expiry supplied by the Control Plane for the dispatched token (internal header).
        let dispatched_expiry = ep
            .extra_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(CHATGPT_TOKEN_EXPIRES_AT_HEADER))
            .and_then(|(_, v)| parse_expiry_header(v));
        loop {
            let mut request = builder
                .try_clone()
                .ok_or_else(|| LlmError::Config("request cannot be retried".into()))?
                .json(&body)
                .build()?;
            // Internal HarnessGroup metadata headers must never reach a provider.
            let internal: Vec<_> = request
                .headers()
                .keys()
                .filter(|k| k.as_str().starts_with("x-harness-"))
                .cloned()
                .collect();
            for k in internal {
                request.headers_mut().remove(k);
            }
            if chatgpt {
                // Resolve the token currently in use: a refreshed in-memory token, otherwise the
                // dispatched endpoint token (already set as the request's bearer header).
                let cached = self
                    .credentials
                    .tokens
                    .lock()
                    .await
                    .get(&ep.profile_id)
                    .cloned();
                let expiry = match cached {
                    Some(Ok(c)) => {
                        set_bearer(&mut request, &c.key)?;
                        c.expires_at_unix_ms
                    }
                    Some(Err(e)) => return Err(LlmError::Config(e)),
                    None => {
                        let jwt_exp = request
                            .headers()
                            .get(AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("Bearer "))
                            .and_then(jwt_expiry_unix_ms);
                        dispatched_expiry.or(jwt_exp)
                    }
                };
                if !proactive_checked && self.credentials.refresh.is_some() {
                    proactive_checked = true;
                    if let Some(exp) = expiry {
                        if exp - now_unix_ms() <= PROACTIVE_REFRESH_WINDOW_MS {
                            let refresh_res = self
                                .force_refresh_chatgpt(&ep.profile_id, cancel, false)
                                .await?;
                            let new_exp = if refresh_res.is_ok() {
                                self.credentials
                                    .tokens
                                    .lock()
                                    .await
                                    .get(&ep.profile_id)
                                    .and_then(|c| c.as_ref().ok())
                                    .and_then(|c| c.expires_at_unix_ms)
                            } else {
                                None
                            };
                            crate::diagnostics::note_token_refresh(
                                &ep.profile_id,
                                "proactive",
                                Some(exp),
                                &refresh_res.as_ref().map(|_| new_exp).map_err(|e| e.clone()),
                            );
                            crate::diagnostics::note_decision(
                                "proactive_refresh",
                                serde_json::json!({"success": refresh_res.is_ok(), "expiry_remaining_ms": exp - now_unix_ms()}),
                            );
                            match refresh_res
                            {
                                Ok(()) => {
                                    if let Some(Ok(c)) = self
                                        .credentials
                                        .tokens
                                        .lock()
                                        .await
                                        .get(&ep.profile_id)
                                    {
                                        set_bearer(&mut request, &c.key)?;
                                    }
                                }
                                Err(e) => tracing::warn!(
                                    "ChatGPT token for profile {} is near expiry; proactive refresh failed: {e}",
                                    ep.profile_id
                                ),
                            }
                        }
                    }
                }
            }
            // Diagnostics only: hash the exact serialized body that is about to be sent.
            crate::diagnostics::note_attempt_request(
                request.body().and_then(|b| b.as_bytes()).unwrap_or(&[]),
                ep,
                request.method().as_str(),
                request.url(),
                request.headers(),
            );
            let resp = tokio::select! {
                _=cancel.cancelled()=>return Err(LlmError::Cancelled),
                r=self.http.execute(request)=>match r {
                    Ok(resp)=>resp,
                    Err(e)=>{
                        crate::diagnostics::note_transport_error(&e.to_string());
                        return Err(e.into());
                    }
                },
            };
            let status = resp.status().as_u16();
            if resp.status().is_success() {
                crate::diagnostics::note_attempt_response(status, resp.headers());
                crate::diagnostics::note_attempt_response_meta(&resp);
                return Ok(resp);
            }
            let diag = diagnostic_suffix(resp.headers());
            if chatgpt
                && status == 401
                && !auth_retried
                && self.credentials.refresh.is_some()
                && !self
                    .credentials
                    .tokens
                    .lock()
                    .await
                    .contains_key(&ep.profile_id)
            {
                auth_retried = true;
                crate::diagnostics::note_decision(
                    "http_401_refresh_retry",
                    serde_json::json!({"status": status}),
                );
                let refresh_res = self
                    .force_refresh_chatgpt(&ep.profile_id, cancel, true)
                    .await?;
                let new_exp = self.cached_expiry_for_diag(&ep.profile_id).await;
                crate::diagnostics::note_token_refresh(
                    &ep.profile_id,
                    "reactive_401",
                    None,
                    &refresh_res.as_ref().map(|_| new_exp).map_err(|e| e.clone()),
                );
                refresh_res.map_err(|e| {
                    LlmError::Config(format!("ChatGPT HTTP 401，刷新失败：{e}{diag}"))
                })?;
                continue;
            }
            crate::diagnostics::note_attempt_response_meta(&resp);
            let resp_headers = resp.headers().clone();
            let wait = resp_headers
                .get(RETRY_AFTER)
                .and_then(|v| retry_after(v.to_str().ok()?));
            let text = tokio::select! {_=cancel.cancelled()=>return Err(LlmError::Cancelled),t=resp.text()=>t.unwrap_or_default()};
            crate::diagnostics::note_attempt_error(status, &resp_headers, &text);
            if chatgpt
                && status == 400
                && !auth_retried
                && self.credentials.refresh.is_some()
                && is_chatgpt_auth_400(&resp_headers, &text)
            {
                auth_retried = true;
                let refresh_res = self
                    .force_refresh_chatgpt(&ep.profile_id, cancel, false)
                    .await?;
                let new_exp = self.cached_expiry_for_diag(&ep.profile_id).await;
                crate::diagnostics::note_token_refresh(
                    &ep.profile_id,
                    "reactive_400",
                    None,
                    &refresh_res.as_ref().map(|_| new_exp).map_err(|e| e.clone()),
                );
                match refresh_res {
                    Ok(()) => {
                        crate::diagnostics::note_decision(
                            "http_400_auth_refresh_retry",
                            serde_json::json!({"status": status}),
                        );
                        tracing::warn!(
                            "ChatGPT HTTP 400 looks like an authorization failure{diag}; refreshed token and retrying"
                        );
                        continue;
                    }
                    Err(e) => tracing::warn!(
                        "ChatGPT HTTP 400 looks like an authorization failure{diag}; token refresh failed: {e}"
                    ),
                }
            }
            if matches!(status, 400 | 422) && downgrade(&mut body, &text, ep.max_tokens <= 0) {
                crate::diagnostics::note_decision(
                    "request_downgrade_retry",
                    serde_json::json!({"status": status}),
                );
                continue;
            }
            if chatgpt
                && status == 400
                && !(crate::experiments::enabled("37")
                    && text.contains("invalid_encrypted_content"))
                && !comparison_stripped
                && strip_comparison_response_id(&mut body)
            {
                comparison_stripped = true;
                crate::diagnostics::note_decision(
                    "strip_comparison_response_id_retry",
                    serde_json::json!({"status": status}),
                );
                tracing::warn!(
                    "ChatGPT HTTP 400{diag}; retrying once without prompt_cache_options.comparison_response_id"
                );
                continue;
            }
            let mut text = if chatgpt {
                chatgpt_plan_error_hint(&text).unwrap_or(text)
            } else {
                text
            };
            text.push_str(&diag);
            let mut err = make_status_err(status, text);
            if let LlmError::ApiStatus { retry_after, .. } = &mut err {
                *retry_after = wait
            }
            return Err(err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_limits_unrelated_errors_and_tool_schemas_remain_intact() {
        let mut body = json!({"tools":[{"input_schema":{"properties":{"cache_control":{}}},"cache_control":{}}],"max_tokens":8192});
        assert!(!downgrade(&mut body, "unsupported max_tokens", false));
        assert!(!downgrade(&mut body, "invalid temperature", true));
        assert!(downgrade(&mut body, "unsupported cache_control", true));
        assert!(body["tools"][0]["input_schema"]["properties"]["cache_control"].is_object());
        assert_eq!(body["max_tokens"], 8192);
        assert!(!downgrade(&mut body, "unsupported cache_control", true));
        let mut response = json!({"include":["reasoning.encrypted_content"],"temperature":0.5});
        assert!(!downgrade(
            &mut response,
            r#"{"error":{"message":"invalid value, include a number","param":"temperature"}}"#,
            true
        ));
        let rejected = r#"{"error":{"code":"invalid_parameter","message":"prompt_cache_breakpoint is not supported on this model","param":"prompt_cache_breakpoint","type":"invalid_request_error"}}"#;
        let mut responses = json!({"input":[{"type":"message","role":"developer","content":[{"type":"input_text","text":"sys","prompt_cache_breakpoint":{"mode":"explicit"}}]}],"tools":[{"parameters":{"properties":{"prompt_cache_breakpoint":{}}}}]});
        assert!(downgrade(&mut responses, rejected, true));
        assert!(responses["input"][0]["content"][0]
            .get("prompt_cache_breakpoint")
            .is_none());
        assert_eq!(responses["input"][0]["content"][0]["text"], "sys");
        assert!(
            responses["tools"][0]["parameters"]["properties"]["prompt_cache_breakpoint"]
                .is_object()
        );
        assert!(!downgrade(&mut responses, rejected, true));
        assert_eq!(retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(
            retry_after("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn chatgpt_auth_400_detection_and_comparison_strip() {
        let h = reqwest::header::HeaderMap::new();
        let generic = r#"{"error":{"message":"Bad Request","type":null,"code":null,"param":null},"status":400}"#;
        assert!(is_chatgpt_auth_400(&h, generic));
        assert!(is_chatgpt_auth_400(
            &h,
            r#"{"error":{"message":"Bad Request"}}"#
        ));
        assert!(!is_chatgpt_auth_400(
            &h,
            r#"{"error":{"message":"Bad Request","type":"invalid_request_error"}}"#
        ));
        assert!(!is_chatgpt_auth_400(
            &h,
            r#"{"error":{"message":"unsupported parameter","param":"x"}}"#
        ));
        let mut with_hdr = reqwest::header::HeaderMap::new();
        with_hdr.insert(
            "x-openai-authorization-error",
            HeaderValue::from_static("400"),
        );
        assert!(is_chatgpt_auth_400(&with_hdr, "whatever"));
        assert_eq!(
            diagnostic_suffix(&with_hdr),
            " [x-openai-authorization-error: 400]"
        );

        let mut body = json!({"prompt_cache_options":{"comparison_response_id":"resp_1"}});
        assert!(strip_comparison_response_id(&mut body));
        assert!(body.get("prompt_cache_options").is_none());
        assert!(!strip_comparison_response_id(&mut body));
        let mut body = json!({"prompt_cache_options":{"comparison_response_id":"r","mode":"x"}});
        assert!(strip_comparison_response_id(&mut body));
        assert_eq!(body["prompt_cache_options"], json!({"mode":"x"}));

        assert_eq!(
            parse_refresh_expiry("expires_at_unix_ms=1700000000000"),
            Some(1700000000000)
        );
        assert_eq!(parse_refresh_expiry("请重新登录 ChatGPT"), None);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod chatgpt_token_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Reply {
        status: &'static str,
        headers: Vec<(&'static str, &'static str)>,
        body: String,
    }

    const GENERIC_400: &str =
        r#"{"error":{"message":"Bad Request","type":null,"code":null,"param":null},"status":400}"#;
    const OK_SSE: &str = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\ndata: [DONE]\n\n";

    fn ok() -> Reply {
        Reply {
            status: "200 OK",
            headers: vec![("Content-Type", "text/event-stream")],
            body: OK_SSE.into(),
        }
    }
    fn bad(headers: Vec<(&'static str, &'static str)>, body: &str) -> Reply {
        Reply {
            status: "400 Bad Request",
            headers,
            body: body.into(),
        }
    }

    /// Serves replies in order (last reply repeats) and records raw requests.
    async fn serve(replies: Vec<Reply>) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            let mut i = 0usize;
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = socket.read(&mut tmp).await.unwrap_or(0);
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
                seen2
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                let r = &replies[i.min(replies.len() - 1)];
                i += 1;
                let mut resp = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    r.status,
                    r.body.len()
                );
                for (k, v) in &r.headers {
                    resp.push_str(&format!("{k}: {v}\r\n"));
                }
                resp.push_str("\r\n");
                resp.push_str(&r.body);
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        (format!("http://{addr}/v1"), seen)
    }

    fn ep(url: String, expires_at_ms: Option<i64>) -> ModelEndpoint {
        let mut extra_headers = HashMap::new();
        if let Some(e) = expires_at_ms {
            extra_headers.insert(CHATGPT_TOKEN_EXPIRES_AT_HEADER.to_string(), e.to_string());
        }
        ModelEndpoint {
            profile_id: "p1".into(),
            kind: ProviderKind::Chatgpt as i32,
            base_url: url,
            api_key: "dispatched-token".into(),
            model: "gpt-5".into(),
            stream: true,
            extra_headers,
            ..Default::default()
        }
    }

    fn req(comparison: Option<&str>) -> LlmRequest {
        LlmRequest {
            system: String::new(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("hi".to_string())),
                }],
                ..Default::default()
            }],
            tools: vec![],
            prompt_cache_key: None,
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: comparison.map(str::to_string),
        }
    }

    fn client(counter: Arc<AtomicUsize>, result: Result<RefreshedToken, String>) -> LlmClient {
        LlmClient::new().with_refresh(Arc::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            let result = result.clone();
            Box::pin(async move { result })
        }))
    }

    async fn run(
        c: &LlmClient,
        ep: &ModelEndpoint,
        r: &LlmRequest,
    ) -> Result<LlmResponse, LlmError> {
        c.complete_streaming(ep, r, &CancellationToken::new(), |_| {})
            .await
    }

    fn lower(s: &str) -> String {
        s.to_ascii_lowercase()
    }

    #[tokio::test]
    async fn proactive_refresh_when_dispatched_token_near_expiry() {
        let (url, seen) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        let e = ep(url, Some(now_unix_ms() + 2 * 60 * 1000));
        run(&c, &e, &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        let reqs = seen.lock().unwrap();
        assert!(lower(&reqs[0]).contains("authorization: bearer fresh-token"));
        assert!(
            !lower(&reqs[0]).contains("x-harness-"),
            "internal header leaked: {}",
            reqs[0]
        );
    }

    #[tokio::test]
    async fn proactive_refresh_when_dispatched_token_already_expired() {
        let (url, seen) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        run(&c, &ep(url, Some(now_unix_ms() - 1000)), &req(None))
            .await
            .unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(lower(&seen.lock().unwrap()[0]).contains("bearer fresh-token"));
    }

    #[tokio::test]
    async fn no_proactive_refresh_when_plenty_of_time_remains() {
        let (url, seen) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        let e = ep(url, Some(now_unix_ms() + 40 * 60 * 1000));
        run(&c, &e, &req(None)).await.unwrap();
        run(&c, &e, &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 0);
        let reqs = seen.lock().unwrap();
        assert!(lower(&reqs[0]).contains("bearer dispatched-token"));
        assert!(!lower(&reqs[0]).contains("x-harness-"));
    }

    #[tokio::test]
    async fn proactive_refresh_failure_falls_back_to_current_token() {
        let (url, seen) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Err("control offline".into()));
        run(&c, &ep(url, Some(now_unix_ms() + 1000)), &req(None))
            .await
            .unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(lower(&seen.lock().unwrap()[0]).contains("bearer dispatched-token"));
    }

    #[tokio::test]
    async fn refreshed_token_expiry_from_control_plane_drives_later_proactive_refresh() {
        let (url, _) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(
            n.clone(),
            Ok(RefreshedToken {
                access_token: "short-lived".into(),
                expires_at_unix_ms: Some(now_unix_ms() + 60 * 1000),
            }),
        );
        let e = ep(url, Some(now_unix_ms() + 60 * 1000));
        run(&c, &e, &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        run(&c, &e, &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn jwt_exp_claim_used_when_control_plane_sends_no_expiry() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(format!("{{\"exp\":{}}}", now_unix_ms() / 1000 + 60));
        let (url, _) = serve(vec![ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        let mut e = ep(url, None);
        e.api_key = format!("eyJhbGciOiJIUzI1NiJ9.{payload}.sig");
        run(&c, &e, &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn chatgpt_400_with_authorization_error_header_force_refreshes_once() {
        let (url, seen) = serve(vec![
            bad(
                vec![("x-openai-authorization-error", "400")],
                r#"{"detail":"nope"}"#,
            ),
            ok(),
        ])
        .await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        run(&c, &ep(url, None), &req(None)).await.unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(lower(&reqs[1]).contains("bearer fresh-token"));
    }

    #[tokio::test]
    async fn chatgpt_generic_400_bad_request_force_refreshes_at_most_once() {
        let (url, seen) = serve(vec![bad(vec![], GENERIC_400)]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        let err = run(&c, &ep(url, None), &req(None)).await.unwrap_err();
        assert!(err.to_string().contains("400"), "{err}");
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn chatgpt_400_strips_comparison_response_id_and_retries_once() {
        let param_400 = r#"{"error":{"message":"Invalid prompt_cache_options","type":"invalid_request_error","code":"invalid_parameter","param":"prompt_cache_options"}}"#;
        let (url, seen) = serve(vec![bad(vec![], param_400), ok()]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        run(&c, &ep(url, None), &req(Some("resp_prev")))
            .await
            .unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 0, "non-auth 400 must not refresh");
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[0].contains("comparison_response_id"));
        assert!(!reqs[1].contains("comparison_response_id"));
        assert!(!reqs[1].contains("prompt_cache_options"));
    }

    #[tokio::test]
    async fn chatgpt_generic_400_after_refresh_retry_then_strips_comparison_id_once() {
        let (url, seen) = serve(vec![bad(vec![], GENERIC_400)]).await;
        let n = Arc::new(AtomicUsize::new(0));
        let c = client(n.clone(), Ok(RefreshedToken::new("fresh-token")));
        let err = run(&c, &ep(url, None), &req(Some("resp_prev")))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("400"));
        assert_eq!(n.load(Ordering::SeqCst), 1);
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 3, "original + auth retry + strip retry");
        assert!(reqs[1].contains("comparison_response_id"));
        assert!(!reqs[2].contains("comparison_response_id"));
    }

    #[tokio::test]
    async fn provider_errors_surface_diagnostic_headers() {
        let (url, _) = serve(vec![bad(
            vec![
                ("x-openai-authorization-error", "400"),
                ("x-request-id", "req_abc123"),
            ],
            GENERIC_400,
        )])
        .await;
        // No refresh callback: error returned directly with diagnostics.
        let err = run(&LlmClient::new(), &ep(url, None), &req(None))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("x-openai-authorization-error: 400"), "{err}");
        assert!(err.contains("x-request-id: req_abc123"), "{err}");
        assert!(!err.contains("dispatched-token"), "{err}");
    }
}
