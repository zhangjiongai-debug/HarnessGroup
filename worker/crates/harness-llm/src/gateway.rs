use super::*;
use reqwest::header::{HeaderValue, AUTHORIZATION, RETRY_AFTER};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

type Refresh = Arc<
    dyn Fn(String) -> futures_util::future::BoxFuture<'static, Result<String, String>>
        + Send
        + Sync,
>;

#[derive(Default)]
pub(super) struct Credentials {
    refresh: Option<Refresh>,
    tokens: tokio::sync::Mutex<HashMap<String, Result<SecretApiKey, String>>>,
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

impl LlmClient {
    pub fn with_refresh(mut self, refresh: Refresh) -> Self {
        self.credentials = Arc::new(Credentials {
            refresh: Some(refresh),
            ..Default::default()
        });
        self
    }

    pub(super) async fn send_json(
        &self,
        builder: reqwest::RequestBuilder,
        mut body: Value,
        ep: &ModelEndpoint,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response, LlmError> {
        let chatgpt = ep.kind == ProviderKind::Chatgpt as i32;
        loop {
            let mut request = builder
                .try_clone()
                .ok_or_else(|| LlmError::Config("request cannot be retried".into()))?
                .json(&body)
                .build()?;
            let mut refreshed = false;
            if chatgpt {
                if let Some(result) = self.credentials.tokens.lock().await.get(&ep.profile_id) {
                    let key = result.as_ref().map_err(|e| LlmError::Config(e.clone()))?;
                    let mut value = HeaderValue::from_str(&format!("Bearer {}", key.expose()))
                        .map_err(|_| LlmError::Config("invalid OAuth token".into()))?;
                    value.set_sensitive(true);
                    request.headers_mut().insert(AUTHORIZATION, value);
                    refreshed = true;
                }
            }
            let resp = tokio::select! {
                _=cancel.cancelled()=>return Err(LlmError::Cancelled),
                r=self.http.execute(request)=>r?,
            };
            let status = resp.status().as_u16();
            if resp.status().is_success() {
                return Ok(resp);
            }
            if chatgpt && status == 401 && !refreshed {
                if let Some(refresh) = &self.credentials.refresh {
                    let mut tokens = self.credentials.tokens.lock().await;
                    if !tokens.contains_key(&ep.profile_id) {
                        let token = tokio::select! {
                            _=cancel.cancelled()=>return Err(LlmError::Cancelled),
                            result=refresh(ep.profile_id.clone())=>result.map_err(|e|format!("ChatGPT HTTP 401，刷新失败：{e}")),
                        };
                        tokens.insert(ep.profile_id.clone(), token.map(SecretApiKey::new));
                    }
                    continue;
                }
            }
            let wait = resp
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| retry_after(v.to_str().ok()?));
            let text = tokio::select! {_=cancel.cancelled()=>return Err(LlmError::Cancelled),t=resp.text()=>t.unwrap_or_default()};
            if matches!(status, 400 | 422) && downgrade(&mut body, &text, ep.max_tokens <= 0) {
                continue;
            }
            let mut err = make_status_err(
                status,
                if chatgpt {
                    chatgpt_plan_error_hint(&text).unwrap_or(text)
                } else {
                    text
                },
            );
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
        assert!(responses["tools"][0]["parameters"]["properties"]["prompt_cache_breakpoint"].is_object());
        assert!(!downgrade(&mut responses, rejected, true));
        assert_eq!(retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(
            retry_after("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(Duration::ZERO)
        );
    }
}
