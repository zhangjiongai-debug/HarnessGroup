pub mod diagnostics;
pub mod experiments;
mod gateway;
mod replay;
mod ws;
pub use gateway::{parse_refresh_expiry, RefreshedToken, CHATGPT_TOKEN_EXPIRES_AT_HEADER};
use std::collections::{HashMap, HashSet};
use std::fmt;

use base64::Engine;
use futures_util::StreamExt;
use harness_proto::harness::v1::{
    content_block, ChatMessage, ContentBlock, EncryptedReasoning, ImageRef, ModelEndpoint,
    ProviderKind, ReasoningEffort, TokenUsage, ToolUse,
};
use serde_json::{json, Value};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Function tools are grouped in one namespace (ChatGPT plan usage preview requirement).
pub const CHATGPT_TOOL_NAMESPACE: &str = "harness";

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretApiKey(String);

impl SecretApiKey {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for SecretApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretApiKey(***)")
    }
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider returned HTTP {status}: {body}")]
    ApiStatus {
        status: u16,
        body: String,
        retry_after: Option<std::time::Duration>,
        context_exceeded: bool,
    },
    #[error("invalid JSON response from provider: {0}")]
    Json(#[from] serde_json::Error),
    #[error(
        "invalid JSON response from provider: {source} (HTTP {status}, Content-Type: {content_type}, body preview: {preview})"
    )]
    InvalidResponse {
        status: u16,
        content_type: String,
        preview: String,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "{message} (HTTP {status}, Content-Type: {content_type}, events: {events}, body preview: {preview})"
    )]
    StreamFailure {
        message: String,
        status: u16,
        content_type: String,
        events: String,
        preview: String,
        retryable: bool,
        usage: Box<TokenUsage>,
    },
    #[error("model configuration error: {0}")]
    Config(String),
    #[error("LLM call cancelled")]
    Cancelled,
}

impl LlmError {
    // HTTP errors and Responses events (SSE or WS) can both reject a service tier.
    fn with_priority_hint(mut self) -> Self {
        let text = match &mut self {
            Self::ApiStatus { body, .. } => body,
            Self::StreamFailure { message, .. } => message,
            _ => return self,
        };
        let lower = text.to_ascii_lowercase();
        if (lower.contains("service_tier")
            || lower.contains("service tier")
            || lower.contains("priority"))
            && [
                "unsupported",
                "not supported",
                "not available",
                "not allowed",
                "not enabled",
                "invalid",
                "not eligible",
                "does not support",
                "unrecognized",
            ]
            .iter()
            .any(|marker| lower.contains(marker))
        {
            text.insert_str(
                0,
                "当前 ChatGPT 账号或模型未接受 Priority，请在模型菜单中关闭 Priority 后重试。 ",
            );
        }
        self
    }

    /// Whether retrying the same request may succeed (transient stream / provider failures).
    pub fn is_retryable(&self) -> bool {
        match self {
            LlmError::StreamFailure { retryable, .. } => *retryable && !self.is_context_exceeded(),
            LlmError::Http(e) => e.is_timeout() || e.is_connect() || e.is_body() || e.is_request(),
            LlmError::ApiStatus { status, .. } => {
                !self.is_context_exceeded()
                    && (*status == 408
                        || *status == 409
                        || *status == 425
                        || *status == 429
                        || (500..600).contains(status))
            }
            _ => false,
        }
    }

    /// True when the provider rejected the request because the prompt/input exceeded the context window.
    pub fn is_context_exceeded(&self) -> bool {
        match self {
            LlmError::ApiStatus {
                context_exceeded,
                body,
                ..
            } => *context_exceeded || is_prompt_too_long_text(body),
            LlmError::StreamFailure {
                message, preview, ..
            } => is_prompt_too_long_text(message) || is_prompt_too_long_text(preview),
            _ => false,
        }
    }
}

pub fn is_prompt_too_long_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "context_length_exceeded",
        "prompt is too long",
        "maximum context length",
        "context length exceeded",
        "exceeds the context length",
        "too many tokens",
        "input is too long",
        "exceeds context window",
        "context window exceeded",
        "超出上下文",
        "上下文过长",
        "输入过长",
        "prompt_too_long",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

/// True when a model response carries no text, thinking, reasoning or tool call at all.
pub fn response_is_empty(resp: &LlmResponse) -> bool {
    if !resp.limit_history.is_empty() { return false; }
    !resp.blocks.iter().any(|b| match &b.kind {
        Some(content_block::Kind::Text(t)) | Some(content_block::Kind::Thinking(t)) => {
            !t.trim().is_empty()
        }
        Some(content_block::Kind::ToolUse(_)) | Some(content_block::Kind::Reasoning(_)) => true,
        _ => false,
    })
}

/// True when the model produced only thinking / encrypted reasoning without any visible text or tool calls.
pub fn response_is_thinking_only(resp: &LlmResponse) -> bool {
    let mut has_visible_or_tool = false;
    let mut has_thinking = false;
    for b in &resp.blocks {
        match &b.kind {
            Some(content_block::Kind::Text(t)) if !t.trim().is_empty() => {
                has_visible_or_tool = true;
            }
            Some(content_block::Kind::ToolUse(_)) => {
                has_visible_or_tool = true;
            }
            Some(content_block::Kind::Thinking(t)) if !t.trim().is_empty() => {
                has_thinking = true;
            }
            Some(content_block::Kind::Reasoning(enc))
                if !enc.encrypted_content.is_empty() || !enc.summary.is_empty() =>
            {
                has_thinking = true;
            }
            _ => {}
        }
    }
    !has_visible_or_tool && has_thinking
}

#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub prompt_cache_key: Option<String>,
    /// Volatile per-round runtime state (todos, turn budget, stall warnings).
    /// On GPT-6.2+ Responses models this is placed in top-level `instructions`
    /// (appended after `input`, outside cache breakpoints per OpenAI Prompt Caching docs)
    /// so the `input` prefix remains 100% append-only and cacheable.
    pub runtime_context: Option<String>,
    /// Only the interactive agent and chat loops qualify for Priority. Background
    /// requests may borrow the same endpoint for compaction, evaluation, etc.
    pub is_main_turn: bool,
    /// Previous Responses API `response.id` from the same run, passed via
    /// `prompt_cache_options.comparison_response_id` (zero-cost, ZDR-compatible)
    /// so OpenAI reports server-side cache miss causes in `prompt_cache_diagnostics`.
    pub comparison_response_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum LlmStreamDelta {
    Text(String),
    Thinking(String),
    ToolStart { id: String, name: String },
    ToolInput { id: String, partial_json: String },
}

#[derive(Default, Debug, Clone)]
struct ToolAcc {
    id: String,
    name: String,
    args: String,
    started: bool,
}

#[derive(Debug, Clone)]
pub struct LlmResponse {
    // Explicit length stops support R06 continuation. These calls are never executable blocks.
    limit_history: Vec<ToolAcc>,
    pub blocks: Vec<ContentBlock>,
    pub stop_reason: String,
    pub usage: TokenUsage,
    pub cache_reported: bool,
    pub response_id: Option<String>,
    pub cache_diagnostics: Option<String>,
}

impl LlmResponse {
    /// Construct only the historical assistant items paired with R06 error results.
    pub fn into_output_limit_history(mut self, rejected: &mut Vec<ToolUse>) -> Vec<ContentBlock> {
        for call in self.limit_history {
            let tool = ToolUse {
                id: call.id,
                name: call.name,
                input_json: normalize_tool_json(&call.args),
            };
            rejected.push(tool.clone());
            self.blocks.push(ContentBlock {
                kind: Some(content_block::Kind::ToolUse(tool)),
            });
        }
        self.blocks
    }

    pub fn is_max_tokens_stop(&self) -> bool {
        matches!(
            self.stop_reason.as_str(),
            "max_tokens" | "length" | "max_output_tokens"
        )
    }
}

/// Strips fenced Markdown code blocks and inline backtick spans so explanations of tool syntax do not false-positive.
pub fn strip_markdown_code_regions(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;

    for line in text.split('\n') {
        let trimmed_left = line.trim_start_matches([' ', '\t']);
        if let Some(first) = trimmed_left.chars().next() {
            if first == '`' || first == '~' {
                let run = trimmed_left.chars().take_while(|&c| c == first).count();
                if run >= 3 {
                    if !in_fence {
                        in_fence = true;
                        fence_char = first;
                        fence_len = run;
                        continue;
                    } else if first == fence_char
                        && run >= fence_len
                        && trimmed_left[run * first.len_utf8()..].trim().is_empty()
                    {
                        in_fence = false;
                        continue;
                    }
                }
            }
        }
        if in_fence {
            continue;
        }
        // Strip inline `...` spans on a single line.
        let mut line_out = String::with_capacity(line.len());
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '`' {
                if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '`') {
                    i += rel_end + 2;
                    continue;
                }
            }
            line_out.push(chars[i]);
            i += 1;
        }
        out.push(line_out);
    }
    out.join("\n")
}

/// Detects tool call XML/DSML markup accidentally emitted as plain assistant text
/// (ignoring Markdown code blocks / inline backticks) aligned with HarnessStudio `ToolCallMarkupDetector`.
pub fn detect_leaked_tool_markup(text: &str) -> bool {
    detect_leaked_tool_markup_with_tools(text, &[])
}

pub fn detect_leaked_tool_markup_with_tools(text: &str, tool_names: &[String]) -> bool {
    let outside = strip_markdown_code_regions(text);
    if !outside.contains('<') {
        return false;
    }
    let known_lower: std::collections::HashSet<String> =
        tool_names.iter().map(|s| s.to_lowercase()).collect();

    // 1. Qwen / DashScope XML format: `<function=edit_file><parameter=...>` (or known tool name / closing tag).
    if let Some(pos) = outside.find("<function=") {
        let rest = &outside[pos + "<function=".len()..];
        if let Some(end) = rest.find('>') {
            let fn_name = &rest[..end];
            if !fn_name.is_empty()
                && fn_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
            {
                let lower = fn_name.to_lowercase();
                if known_lower.is_empty()
                    || known_lower.contains(&lower)
                    || outside.contains("<parameter=")
                    || outside.contains("</function>")
                {
                    return true;
                }
            }
        }
    }

    // 2. `<tool_call>` JSON/XML envelope leaked into content.
    if let Some(pos) = outside.find("<tool_call>") {
        let after = outside[pos + "<tool_call>".len()..].trim_start();
        if after.starts_with("<function=")
            || after.starts_with("{\"name\"")
            || after.starts_with("{ \"name\"")
            || after.starts_with("{\n")
            || outside[pos + "<tool_call>".len()..].contains("</tool_call>")
        {
            return true;
        }
    }
    if outside.contains("</tool_call>") && outside.contains("<function=") {
        return true;
    }

    // 3. DeepSeek DSML / native tool tokens.
    for marker in [
        "<｜DSML｜function_calls",
        "<|DSML|function_calls",
        "<｜DSML｜invoke",
        "<|DSML|invoke",
        "<｜tool▁calls▁begin｜>",
        "<|tool_calls_begin|>",
        "<｜tool▁call▁begin｜>",
        "<|tool_call_begin|>",
    ] {
        if outside.contains(marker) {
            return true;
        }
    }

    // 4. Anthropic / compatible XML envelopes.
    if outside.contains("<antml:function_calls")
        || outside.contains("<antml:invoke")
        || (outside.contains("<function_calls>") && outside.contains("<invoke"))
    {
        return true;
    }

    // Direct XML calls, e.g. <read_file><path>...</path></read_file>.
    // Restrict these to registered tools and require a parameter or closing tag.
    let lower = outside.to_lowercase();
    known_lower.iter().any(|name| {
        lower
            .split_once(&format!("<{name}>"))
            .is_some_and(|(_, tail)| {
                tail.trim_start().starts_with('<') || tail.contains(&format!("</{name}>"))
            })
    })
}

/// Checks both visible text and thinking blocks (when visible text is empty) for leaked tool markup.
pub fn response_contains_leaked_tool_markup(resp: &LlmResponse, tool_names: &[String]) -> bool {
    let text: String = resp
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            Some(content_block::Kind::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    if detect_leaked_tool_markup_with_tools(&text, tool_names) {
        return true;
    }
    if text.trim().is_empty() {
        let thinking: String = resp
            .blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Some(content_block::Kind::Thinking(t)) => Some(t.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !thinking.is_empty() && detect_leaked_tool_markup_with_tools(&thinking, tool_names) {
            return true;
        }
    }
    false
}

/// Resolves the target HTTP endpoint URL matching HarnessStudio's `ProviderProfile.endpointURL`.
pub fn resolve_endpoint_url(endpoint: &ModelEndpoint) -> Result<String, LlmError> {
    let kind = ProviderKind::try_from(endpoint.kind).unwrap_or(ProviderKind::OpenaiCompatible);
    let mut base = endpoint.base_url.trim().trim_end_matches('/').to_string();
    if base.is_empty() && kind == ProviderKind::Chatgpt {
        base = "https://api.openai.com/v1".to_string();
    } else if base.is_empty() && kind == ProviderKind::Gemini {
        base = "https://generativelanguage.googleapis.com/v1beta".to_string();
    }
    if base.is_empty() {
        return Err(LlmError::Config("model base_url is empty".to_string()));
    }
    let url = match kind {
        ProviderKind::OpenaiCompatible | ProviderKind::Unspecified => {
            if base.ends_with("/chat/completions") {
                base
            } else {
                format!("{base}/chat/completions")
            }
        }
        ProviderKind::OpenaiResponses | ProviderKind::Chatgpt => {
            if base.ends_with("/responses") {
                base
            } else {
                if let Some(stripped) = base.strip_suffix("/chat/completions") {
                    base = stripped.trim_end_matches('/').to_string();
                }
                if base.eq_ignore_ascii_case("https://api.openai.com") {
                    format!("{base}/v1/responses")
                } else {
                    format!("{base}/responses")
                }
            }
        }
        ProviderKind::Anthropic => {
            if base.ends_with("/messages") {
                base
            } else if base.ends_with("/v1") {
                format!("{base}/messages")
            } else {
                format!("{base}/v1/messages")
            }
        }
        ProviderKind::Gemini => {
            if base.ends_with("/interactions") {
                base
            } else {
                for suffix in ["/chat/completions", "/responses", "/messages"] {
                    if let Some(stripped) = base.strip_suffix(suffix) {
                        base = stripped.trim_end_matches('/').to_string();
                        break;
                    }
                }
                if base.eq_ignore_ascii_case("https://generativelanguage.googleapis.com") {
                    format!("{base}/v1beta/interactions")
                } else {
                    format!("{base}/interactions")
                }
            }
        }
    };
    Ok(url)
}

#[derive(Clone, Default)]
struct ResponsesMessageMeta {
    id: Option<String>,
    phase: Option<String>,
    status: Option<String>,
}

#[derive(Clone, Default)]
struct ResponsesCallMeta {
    id: Option<String>,
    status: Option<String>,
}

/// Preserves OpenAI Responses output metadata (`id`, `phase`, `status`) across
/// stateless multi-turn replays so replayed assistant messages and function calls
/// match the exact rendered prefix for prompt caching.
#[derive(Default)]
struct ResponsesReplayMeta {
    scoped: bool,
    rejected: HashSet<String>,
    messages: HashMap<String, ResponsesMessageMeta>,
    calls: HashMap<String, ResponsesCallMeta>,
    turn_states: HashMap<String, String>,
}

impl ResponsesReplayMeta {
    fn record_turn_state(&mut self, cache_key: &str, state: &str) {
        let key = cache_key.trim();
        let val = state.trim();
        if key.is_empty() || val.is_empty() {
            return;
        }
        if !self.scoped && self.turn_states.len() > 2048 {
            self.turn_states.clear();
        }
        self.turn_states.insert(key.to_string(), val.to_string());
    }

    fn turn_state(&self, cache_key: &str) -> Option<String> {
        self.turn_states.get(cache_key.trim()).cloned()
    }

    fn record_from_completed(&mut self, v: &Value, local_id: &str) {
        if self.scoped && local_id.is_empty() {
            return;
        }
        let mut block = 0usize;
        if !self.scoped && self.messages.len() > 2048 {
            self.messages.clear();
        }
        if !self.scoped && self.calls.len() > 2048 {
            self.calls.clear();
        }
        let Some(items) = v.get("output").and_then(Value::as_array) else {
            return;
        };
        for item in items {
            match item.get("type").and_then(Value::as_str).unwrap_or("") {
                "reasoning" => {
                    block += usize::from(
                        item["summary"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|x| x["text"].is_string())),
                    );
                    block += usize::from(
                        item["encrypted_content"]
                            .as_str()
                            .is_some_and(|s| !s.is_empty()),
                    );
                }
                "message" => {
                    let start = block;
                    block += item["content"].as_array().map_or(0, |a| {
                        a.iter()
                            .filter(|x| x["text"].as_str().is_some_and(|s| !s.is_empty()))
                            .count()
                    });
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let phase = item
                        .get("phase")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let status = item
                        .get("status")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    if id.is_none() && phase.is_none() && status.is_none() {
                        continue;
                    }
                    if let Some(contents) = item.get("content").and_then(Value::as_array) {
                        let mut joined = String::new();
                        for c in contents {
                            if let Some(t) = c.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    joined.push_str(t);
                                }
                            }
                        }
                        if !joined.is_empty() {
                            self.messages.insert(
                                if self.scoped {
                                    format!("{local_id}:{start}")
                                } else {
                                    short_sha256(joined.as_bytes())
                                },
                                ResponsesMessageMeta { id, phase, status },
                            );
                        }
                    }
                }
                "function_call" => {
                    let start = block;
                    block += usize::from(item["name"].as_str().is_some_and(|s| !s.is_empty()));
                    let call_id = item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty());
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let status = item
                        .get("status")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    if let Some(cid) = call_id {
                        if id.is_some() || status.is_some() {
                            self.calls.insert(
                                if self.scoped {
                                    format!("{local_id}:{start}")
                                } else {
                                    cid.to_string()
                                },
                                ResponsesCallMeta { id, status },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl LlmRequest {
    fn requests_priority(&self, endpoint: &ModelEndpoint) -> bool {
        self.is_main_turn && endpoint.priority && endpoint.kind == ProviderKind::Chatgpt as i32
    }
}

#[derive(Clone)]
pub struct LlmClient {
    message_id: String,
    sessions: std::sync::Arc<std::sync::Mutex<replay::Sessions>>,
    credentials: std::sync::Arc<gateway::Credentials>,
    http: reqwest::Client,
    responses_meta: std::sync::Arc<std::sync::Mutex<ResponsesReplayMeta>>,
    ws_pool: std::sync::Arc<ws::ResponsesWsPool>,
}

impl Default for LlmClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LlmClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            credentials: Default::default(),
            message_id: String::new(),
            sessions: Default::default(),
            responses_meta: std::sync::Arc::new(std::sync::Mutex::new(
                ResponsesReplayMeta::default(),
            )),
            ws_pool: std::sync::Arc::new(ws::ResponsesWsPool::default()),
        }
    }

    pub async fn complete_streaming<F>(
        &self,
        endpoint: &ModelEndpoint,
        req: &LlmRequest,
        cancel: &CancellationToken,
        on_delta: F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        diagnostics::track_call(
            endpoint,
            Box::pin(self.complete_streaming_inner(endpoint, req, cancel, on_delta)),
        )
            .await
    }

    async fn complete_streaming_inner<F>(
        &self,
        endpoint: &ModelEndpoint,
        req: &LlmRequest,
        cancel: &CancellationToken,
        mut on_delta: F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let secret = SecretApiKey::new(endpoint.api_key.clone());
        let kind = ProviderKind::try_from(endpoint.kind).unwrap_or(ProviderKind::OpenaiCompatible);
        match kind {
            ProviderKind::OpenaiCompatible | ProviderKind::Unspecified => {
                self.call_openai_chat(endpoint, &secret, req, cancel, &mut on_delta)
                    .await
            }
            ProviderKind::OpenaiResponses | ProviderKind::Chatgpt => {
                let bucket = self.replay_bucket(
                    endpoint,
                    req.prompt_cache_key.as_deref().unwrap_or_default(),
                );
                let mut scoped = self.clone();
                if experiments::enabled("33") {
                    scoped.responses_meta = bucket.clone().unwrap_or_else(|| {
                        std::sync::Arc::new(std::sync::Mutex::new(ResponsesReplayMeta {
                            scoped: true,
                            ..Default::default()
                        }))
                    });
                }
                let result = scoped
                    .call_openai_responses(endpoint, &secret, req, cancel, &mut on_delta)
                    .await;
                if req.requests_priority(endpoint) {
                    result.map_err(LlmError::with_priority_hint)
                } else {
                    result
                }
            }
            ProviderKind::Anthropic => {
                self.call_anthropic(endpoint, &secret, req, cancel, &mut on_delta)
                    .await
            }
            ProviderKind::Gemini => {
                self.call_gemini(endpoint, &secret, req, cancel, &mut on_delta)
                    .await
            }
        }
    }

    async fn call_openai_chat<F>(
        &self,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let url = resolve_endpoint_url(endpoint)?;
        let mut messages = encode_openai_chat_messages(
            &req.system,
            &req.messages,
            model_accepts_images(&endpoint.model),
        );
        if let Some(ctx) = req
            .runtime_context
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            messages.push(json!({ "role": "user", "content": ctx }));
        }
        let mut body = json!({
            "model": endpoint.model.trim(),
            "messages": messages,
            "stream": endpoint.stream,
        });
        if endpoint.stream {
            body["stream_options"] = json!({ "include_usage": true });
        }
        if endpoint.max_tokens > 0 {
            if endpoint.use_max_completion_tokens {
                body["max_completion_tokens"] = json!(endpoint.max_tokens);
            } else {
                body["max_tokens"] = json!(endpoint.max_tokens);
            }
        }
        if let Some(temp) = endpoint.temperature {
            body["temperature"] = json!(temp);
        }
        if !req.tools.is_empty() {
            let tools: Vec<Value> = req
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        }
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
        }

        let mut builder = self
            .http
            .post(&url)
            .header("Content-Type", "application/json");
        if !secret.is_empty() {
            builder = builder.bearer_auth(secret.expose());
        }
        if endpoint.stream {
            builder = builder.header(reqwest::header::ACCEPT, "text/event-stream");
        }
        for (k, v) in &endpoint.extra_headers {
            builder = builder.header(k, v);
        }

        let resp = self.send_json(builder, body, endpoint, cancel).await?;
        let meta = ResponseMeta::from_response(&resp);

        let mut text_buf = String::new();
        let mut thinking_buf = String::new();
        let mut tool_map: Vec<ToolAcc> = Vec::new();
        let mut usage = TokenUsage::default();
        let mut cache_reported = false;
        let mut stop_reason = "end_turn".to_string();
        let mut diag = StreamDiag::default();

        let body_kind = read_provider_body(resp, cancel, endpoint.stream, |event_name, data| {
            if data == "[DONE]" {
                diag.note("[DONE]", data);
                return;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                diag.note(event_name, data);
                return;
            };
            let ev_type = v.get("type").and_then(Value::as_str).unwrap_or(event_name);
            diag.note(if ev_type.is_empty() { "chunk" } else { ev_type }, data);
            if diag.failed() {
                return;
            }
            // In-stream error object, e.g. {"error":{"message":...}} (aligned with HarnessStudio).
            if ev_type == "error" || v.get("error").is_some_and(|e| !e.is_null()) {
                let code = extract_provider_error_code(&v);
                let msg = provider_error_message(&v, "provider stream error");
                diag.fail(
                    format!("provider stream error: {msg}"),
                    provider_error_is_transient_with_code(code.as_deref(), &msg),
                );
                return;
            }
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                let (parsed, reported) = parse_openai_usage_with_meta(u);
                usage = parsed;
                cache_reported = cache_reported || reported;
            }
            let Some(choice) = v.get("choices").and_then(|c| c.get(0)) else {
                return;
            };
            if diag.terminal {
                diag.fail("unexpected choice after finish_reason".into(), true);
                return;
            }
            if let Some(fr) = choice
                .get("finish_reason")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                diag.terminal = true;
                stop_reason = match fr {
                    "length" | "max_tokens" | "max_output_tokens" => "max_tokens".to_string(),
                    "tool_calls" | "function_call" => "tool_use".to_string(),
                    other => other.to_string(),
                };
            }
            let Some(delta) = choice.get("delta") else {
                return;
            };
            if let Some(rc) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(Value::as_str)
            {
                if !rc.is_empty() {
                    thinking_buf.push_str(rc);
                    on_delta(LlmStreamDelta::Thinking(rc.to_string()));
                }
            }
            if let Some(c) = delta.get("content").and_then(Value::as_str) {
                if !c.is_empty() {
                    text_buf.push_str(c);
                    on_delta(LlmStreamDelta::Text(c.to_string()));
                }
            }
            if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let idx = tc
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(0);
                    while tool_map.len() <= idx {
                        tool_map.push(ToolAcc::default());
                    }
                    if let Some(acc) = tool_map.get_mut(idx) {
                        if let Some(id) = tc.get("id").and_then(Value::as_str) {
                            if !id.is_empty() {
                                acc.id = id.to_string();
                            }
                        }
                        if let Some(func) = tc.get("function") {
                            if let Some(name) = func.get("name").and_then(Value::as_str) {
                                if !name.is_empty() {
                                    acc.name.push_str(name);
                                }
                            }
                            if !acc.started && !acc.name.is_empty() {
                                if acc.id.is_empty() {
                                    acc.id = format!("call_{}", Uuid::new_v4().simple());
                                }
                                acc.started = true;
                                on_delta(LlmStreamDelta::ToolStart {
                                    id: acc.id.clone(),
                                    name: acc.name.clone(),
                                });
                            }
                            if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                                if !args.is_empty() {
                                    acc.args.push_str(args);
                                    if acc.started {
                                        on_delta(LlmStreamDelta::ToolInput {
                                            id: acc.id.clone(),
                                            partial_json: args.to_string(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        })
        .await;
        diag.usage = usage;
        let body_kind = body_kind.map_err(|err| match err {
            LlmError::Http(_) if !diag.events.is_empty() => {
                meta.interrupted(&diag, "transport error")
            }
            other => other,
        })?;
        if let ProviderBody::Json(raw) = body_kind {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    let code = extract_provider_error_code(&v);
                    let msg = provider_error_message(&v, "provider error");
                    return Err(meta.stream_failure(
                        format!("provider returned an error: {msg}"),
                        provider_error_is_transient_with_code(code.as_deref(), &msg),
                        &StreamDiag::default(),
                        &raw,
                    ));
                }
            }
            return parse_openai_chat_non_stream(&raw, on_delta)
                .map_err(|e| meta.attach_json_context(e, &raw));
        }
        if let Some(err) = diag.take_error(&meta) {
            return Err(err);
        }

        if !diag.terminal {
            return Err(meta.interrupted(
                &diag,
                "missing finish_reason, no text or tool call accepted",
            ));
        }
        if !tool_map.is_empty()
            && (!matches!(stop_reason.as_str(), "tool_use" | "max_tokens")
                || tool_map
                    .iter()
                    .any(|t| t.name.is_empty() || !valid_tool_args(&t.args)))
        {
            return Err(meta.interrupted(&diag, "incomplete tool_calls"));
        }
        let mut blocks = Vec::new();
        if !thinking_buf.is_empty() {
            blocks.push(ContentBlock {
                kind: Some(content_block::Kind::Thinking(thinking_buf)),
            });
        }
        if !text_buf.is_empty() {
            blocks.push(ContentBlock {
                kind: Some(content_block::Kind::Text(text_buf)),
            });
        }
        let limit_history = if stop_reason == "max_tokens" {
            std::mem::take(&mut tool_map)
        } else {
            Vec::new()
        };
        for acc in tool_map {
            if !acc.name.is_empty() {
                let id = if acc.id.is_empty() {
                    format!("call_{}", Uuid::new_v4().simple())
                } else {
                    acc.id
                };
                let normalized_json = normalize_tool_json(&acc.args);
                blocks.push(ContentBlock {
                    kind: Some(content_block::Kind::ToolUse(ToolUse {
                        id,
                        name: acc.name,
                        input_json: normalized_json,
                    })),
                });
                if stop_reason != "max_tokens" {
                    stop_reason = "tool_use".to_string();
                }
            }
        }

        let out = LlmResponse {
            limit_history,
            blocks,
            stop_reason,
            usage,
            cache_reported,
            response_id: None,
            cache_diagnostics: None,
        };
        if response_is_empty(&out) {
            let why = if diag.terminal {
                "provider stream completed without any text or tool call"
            } else {
                "provider stream ended before completion (truncated) with no text or tool call"
            };
            return Err(meta.stream_failure(why.to_string(), true, &diag, ""));
        }
        Ok(out)
    }

    async fn call_openai_responses<F>(
        &self,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let url = resolve_endpoint_url(endpoint)?;
        let mut body = {
            let guard = self.responses_meta.lock().ok();
            build_openai_responses_body_with_meta(endpoint, req, guard.as_deref())
        };
        let rejection_cache = if experiments::enabled("37") {
            self.replay_bucket(
                endpoint,
                req.prompt_cache_key.as_deref().unwrap_or_default(),
            )
        } else {
            None
        };
        if let Some(cache) = &rejection_cache {
            let meta = cache.lock().unwrap_or_else(|p| p.into_inner());
            if !meta.rejected.is_empty() {
                if let Some(items) = body["input"].as_array_mut() {
                    items.retain(|item| {
                        !replay::reasoning_key(item).is_some_and(|k| meta.rejected.contains(&k))
                    });
                }
            }
        }
        let fp = responses_prefix_fingerprint(&body);

        let mut emitted_any = false;
        let res = {
            let mut tracking_delta = |d: LlmStreamDelta| {
                emitted_any = true;
                on_delta(d);
            };
            self.call_openai_responses_once(
                &url,
                endpoint,
                secret,
                req,
                &body,
                &fp,
                cancel,
                &mut tracking_delta,
            )
            .await
        };

        if let Err(ref err) = res {
            if !emitted_any && is_invalid_encrypted_content_error(err) {
                let rejected = rejection_cache
                    .as_ref()
                    .and_then(|_| replay::rejected_item(err, &body));
                let stripped = if let Some(key) = &rejected {
                    let mut filtered = body.clone();
                    if let Some(input) = filtered["input"].as_array_mut() {
                        input.retain(|item| replay::reasoning_key(item).as_ref() != Some(key));
                    }
                    Some(filtered)
                } else {
                    strip_reasoning_items_from_responses_body(&body)
                };
                if let Some(stripped_body) = stripped {
                    diagnostics::note_decision(
                        "responses_strip_invalid_encrypted_content_retry",
                        json!({
                            "model": endpoint.model.trim(),
                            "error": err.to_string(),
                        }),
                    );
                    tracing::warn!(
                        model = %endpoint.model.trim(),
                        "Responses API rejected encrypted_content; retrying without prior reasoning items"
                    );
                    let stripped_fp = responses_prefix_fingerprint(&stripped_body);
                    let retry = self
                        .call_openai_responses_once(
                            &url,
                            endpoint,
                            secret,
                            req,
                            &stripped_body,
                            &stripped_fp,
                            cancel,
                            on_delta,
                        )
                        .await;
                    if let (Ok(_), Some(cache), Some(key)) = (&retry, rejection_cache, rejected) {
                        cache
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .rejected
                            .insert(key);
                    }
                    return retry;
                }
            }
        }

        res
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_openai_responses_once<F>(
        &self,
        url: &str,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        body: &Value,
        fp: &ResponsesPrefixFingerprint,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        if ws::should_use_responses_websocket(endpoint, url) {
            match self
                .call_openai_responses_ws(url, endpoint, secret, req, body, fp, cancel, on_delta)
                .await
            {
                ws::WsCallOutcome::Done(res) => return res,
                ws::WsCallOutcome::FallbackHttp(reason) => {
                    tracing::warn!(%reason, url = %url, "Responses WebSocket fell back to HTTP SSE");
                    let http_url = ws::to_http_fallback_url(url);
                    return self
                        .call_openai_responses_http(
                            &http_url,
                            endpoint,
                            secret,
                            req,
                            body.clone(),
                            fp,
                            cancel,
                            on_delta,
                        )
                        .await;
                }
            }
        }

        self.call_openai_responses_http(
            url,
            endpoint,
            secret,
            req,
            body.clone(),
            fp,
            cancel,
            on_delta,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_openai_responses_http<F>(
        &self,
        url: &str,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        body: Value,
        fp: &ResponsesPrefixFingerprint,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let is_chatgpt = ProviderKind::try_from(endpoint.kind) == Ok(ProviderKind::Chatgpt);
        let stream_enabled = is_chatgpt || endpoint.stream;

        let mut builder = self
            .http
            .post(url)
            .header("Content-Type", "application/json");
        if !secret.is_empty() {
            builder = builder.bearer_auth(secret.expose());
        }
        if stream_enabled {
            builder = builder.header(reqwest::header::ACCEPT, "text/event-stream");
        }
        for (k, v) in &endpoint.extra_headers {
            builder = builder.header(k, v);
        }
        let has_explicit_turn_state = endpoint
            .extra_headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("x-codex-turn-state"));
        let has_explicit_session_id = endpoint
            .extra_headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("session-id"));
        let has_explicit_thread_id = endpoint
            .extra_headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("thread-id"));
        if let Some(cache_key) = req
            .prompt_cache_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            if !has_explicit_session_id {
                builder = builder.header("session-id", cache_key);
            }
            if !has_explicit_thread_id {
                builder = builder.header("thread-id", cache_key);
            }
            if !has_explicit_turn_state {
                if let Some(state) = self
                    .responses_meta
                    .lock()
                    .ok()
                    .and_then(|m| m.turn_state(cache_key))
                {
                    builder = builder.header("x-codex-turn-state", state);
                }
            }
        }

        let resp = self.send_json(builder, body, endpoint, cancel).await?;
        if let Some(cache_key) = req
            .prompt_cache_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            if let Some(turn_state) = resp
                .headers()
                .get("x-codex-turn-state")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Ok(mut rm) = self.responses_meta.lock() {
                    rm.record_turn_state(cache_key, turn_state);
                }
            }
        }
        let meta = ResponseMeta::from_response(&resp);
        let mut acc = ResponsesStreamAccumulator::new();

        let body_kind = read_provider_body(resp, cancel, stream_enabled, |event_name, data| {
            acc.feed_raw(event_name, data, self, on_delta);
        })
        .await
        .map_err(|err| match err {
            LlmError::Http(_) if !acc.diag.events.is_empty() => {
                meta.interrupted(&acc.diag, "transport error")
            }
            other => other,
        })?;
        if let ProviderBody::Json(raw) = body_kind {
            let v: Value = serde_json::from_str(&raw).map_err(|e| meta.invalid_json(e, &raw))?;
            if let Some((msg, retryable)) = responses_json_error(&v) {
                return Err(meta.stream_failure(msg, retryable, &acc.diag, &raw));
            }
            if let Ok(mut rm) = self.responses_meta.lock() {
                rm.record_from_completed(&v, &self.message_id);
            }
            let parsed = parse_responses_completed_object(&v, true, on_delta);
            if response_is_empty(&parsed) {
                return Err(meta.stream_failure(
                    "provider returned an empty response (no text or tool call)".to_string(),
                    true,
                    &acc.diag,
                    &raw,
                ));
            }
            log_responses_cache_metrics(
                &endpoint.model,
                fp,
                &parsed.usage,
                parsed.response_id.as_deref(),
                parsed.cache_diagnostics.as_deref(),
            );
            return Ok(parsed);
        }
        acc.finish(&meta, &endpoint.model, fp)
    }

    async fn call_anthropic<F>(
        &self,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let url = resolve_endpoint_url(endpoint)?;
        let body = build_anthropic_body(endpoint, req);

        let mut builder = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("anthropic-version", "2023-06-01");
        if !secret.is_empty() {
            builder = builder
                .header("x-api-key", secret.expose())
                .bearer_auth(secret.expose());
        }
        if endpoint.stream {
            builder = builder.header(reqwest::header::ACCEPT, "text/event-stream");
        }
        for (k, v) in &endpoint.extra_headers {
            builder = builder.header(k, v);
        }

        let resp = self.send_json(builder, body, endpoint, cancel).await?;
        let meta = ResponseMeta::from_response(&resp);

        enum AnthBlock {
            Text(String),
            Thinking(String),
            Tool {
                id: String,
                name: String,
                json_buf: String,
            },
        }
        let mut active_blocks: Vec<AnthBlock> = Vec::new();
        let mut usage = TokenUsage::default();
        let mut cache_reported = false;
        let mut stop_reason = "end_turn".to_string();
        let mut open_tools = HashSet::new();
        let mut diag = StreamDiag::default();

        let body_kind = read_provider_body(resp, cancel, endpoint.stream, |event_name, data| {
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                diag.note(event_name, data);
                return;
            };
            let ev_type = v.get("type").and_then(Value::as_str).unwrap_or(event_name);
            diag.note(ev_type, data);
            if diag.failed() {
                return;
            }
            if diag.terminal {
                diag.fail("event after response completion".into(), true);
                return;
            }
            match ev_type {
                "content_block_stop" => {
                    if let Some(idx) = v.get("index").and_then(Value::as_u64) {
                        open_tools.remove(&(idx as usize));
                    }
                }
                "message_stop" => {
                    diag.terminal = true;
                }
                "error" => {
                    let code = extract_provider_error_code(&v);
                    let msg = provider_error_message(&v, "provider stream error");
                    diag.fail(
                        format!("provider stream error: {msg}"),
                        provider_error_is_transient_with_code(code.as_deref(), &msg),
                    );
                }
                "message_start" => {
                    if let Some(u) = v.get("message").and_then(|m| m.get("usage")) {
                        let (parsed, reported) = parse_anthropic_usage_with_meta(u);
                        usage.input_tokens = parsed.input_tokens;
                        usage.cache_read_tokens = parsed.cache_read_tokens;
                        usage.cache_write_tokens = parsed.cache_write_tokens;
                        usage.output_tokens = parsed.output_tokens;
                        cache_reported = cache_reported || reported;
                    }
                }
                "content_block_start" => {
                    let idx = v
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(active_blocks.len());
                    while active_blocks.len() <= idx {
                        active_blocks.push(AnthBlock::Text(String::new()));
                    }
                    if let Some(cb) = v.get("content_block") {
                        match cb.get("type").and_then(Value::as_str).unwrap_or("") {
                            "thinking" => {
                                let init = cb
                                    .get("thinking")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                if !init.is_empty() {
                                    on_delta(LlmStreamDelta::Thinking(init.clone()));
                                }
                                if let Some(slot) = active_blocks.get_mut(idx) {
                                    *slot = AnthBlock::Thinking(init);
                                }
                            }
                            "tool_use" => {
                                open_tools.insert(idx);
                                let id = cb
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let name = cb
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                on_delta(LlmStreamDelta::ToolStart {
                                    id: id.clone(),
                                    name: name.clone(),
                                });
                                if let Some(slot) = active_blocks.get_mut(idx) {
                                    *slot = AnthBlock::Tool {
                                        id,
                                        name,
                                        json_buf: String::new(),
                                    };
                                }
                            }
                            _ => {
                                let init = cb
                                    .get("text")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                if !init.is_empty() {
                                    on_delta(LlmStreamDelta::Text(init.clone()));
                                }
                                if let Some(slot) = active_blocks.get_mut(idx) {
                                    *slot = AnthBlock::Text(init);
                                }
                            }
                        }
                    }
                }
                "content_block_delta" => {
                    let idx = v
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(0);
                    if let (Some(slot), Some(d)) = (active_blocks.get_mut(idx), v.get("delta")) {
                        if matches!(
                            d.get("type").and_then(Value::as_str),
                            Some("input_json_delta" | "arguments_delta" | "arguments")
                        ) && !open_tools.contains(&idx)
                        {
                            diag.fail("tool delta outside open item".into(), true);
                            return;
                        }
                        match d.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text_delta" => {
                                if let Some(t) = d.get("text").and_then(Value::as_str) {
                                    if let AnthBlock::Text(buf) = slot {
                                        buf.push_str(t);
                                    }
                                    on_delta(LlmStreamDelta::Text(t.to_string()));
                                }
                            }
                            "thinking_delta" => {
                                if let Some(t) = d.get("thinking").and_then(Value::as_str) {
                                    if let AnthBlock::Thinking(buf) = slot {
                                        buf.push_str(t);
                                    }
                                    on_delta(LlmStreamDelta::Thinking(t.to_string()));
                                }
                            }
                            "input_json_delta" => {
                                if let Some(pj) = d.get("partial_json").and_then(Value::as_str) {
                                    if let AnthBlock::Tool { id, json_buf, .. } = slot {
                                        json_buf.push_str(pj);
                                        on_delta(LlmStreamDelta::ToolInput {
                                            id: id.clone(),
                                            partial_json: pj.to_string(),
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "message_delta" => {
                    if let Some(sr) = v
                        .get("delta")
                        .and_then(|d| d.get("stop_reason"))
                        .and_then(Value::as_str)
                    {
                        stop_reason = sr.to_string();
                    }
                    if let Some(u) = v.get("usage") {
                        if let Some(out) = u.get("output_tokens").and_then(Value::as_i64) {
                            usage.output_tokens = out;
                        }
                    }
                }
                _ => {}
            }
        })
        .await;
        diag.usage = usage;
        let body_kind = body_kind.map_err(|err| match err {
            LlmError::Http(_) if !diag.events.is_empty() => {
                meta.interrupted(&diag, "transport error")
            }
            other => other,
        })?;
        if let ProviderBody::Json(raw) = body_kind {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if v.get("type").and_then(Value::as_str) == Some("error")
                    || v.get("error").is_some_and(|e| !e.is_null())
                {
                    let msg = provider_error_message(&v, "provider error");
                    return Err(meta.stream_failure(
                        format!("provider returned an error: {msg}"),
                        provider_error_is_transient(&msg),
                        &diag,
                        &raw,
                    ));
                }
            }
            return parse_anthropic_non_stream(&raw, on_delta)
                .map_err(|e| meta.attach_json_context(e, &raw));
        }
        if let Some(err) = diag.take_error(&meta) {
            return Err(err);
        }

        if !diag.terminal || !open_tools.is_empty() {
            return Err(meta.interrupted(
                &diag,
                "missing message_stop or content_block_stop, no text or tool call accepted",
            ));
        }
        for block in &active_blocks {
            if let AnthBlock::Tool { id, name, json_buf } = block {
                if id.is_empty()
                    || name.is_empty()
                    || stop_reason != "tool_use"
                    || (!json_buf.is_empty() && !valid_tool_args(json_buf))
                {
                    return Err(meta.interrupted(&diag, "incomplete tool_use"));
                }
            }
        }
        let mut blocks = Vec::new();
        for b in active_blocks {
            match b {
                AnthBlock::Text(t) if !t.is_empty() => blocks.push(ContentBlock {
                    kind: Some(content_block::Kind::Text(t)),
                }),
                AnthBlock::Thinking(t) if !t.is_empty() => blocks.push(ContentBlock {
                    kind: Some(content_block::Kind::Thinking(t)),
                }),
                AnthBlock::Tool { id, name, json_buf } if !name.is_empty() => {
                    blocks.push(ContentBlock {
                        kind: Some(content_block::Kind::ToolUse(ToolUse {
                            id,
                            name,
                            input_json: normalize_tool_json(&json_buf),
                        })),
                    });
                    if stop_reason != "max_tokens" {
                        stop_reason = "tool_use".to_string();
                    }
                }
                _ => {}
            }
        }

        let out = LlmResponse {
            limit_history: Vec::new(),
            blocks,
            stop_reason,
            usage,
            cache_reported,
            response_id: None,
            cache_diagnostics: None,
        };
        if response_is_empty(&out) {
            let why = if diag.terminal {
                "provider stream completed without any text or tool call"
            } else {
                "provider stream ended before message_stop (truncated) with no text or tool call"
            };
            return Err(meta.stream_failure(why.to_string(), true, &diag, ""));
        }
        Ok(out)
    }

    async fn call_gemini<F>(
        &self,
        endpoint: &ModelEndpoint,
        secret: &SecretApiKey,
        req: &LlmRequest,
        cancel: &CancellationToken,
        on_delta: &mut F,
    ) -> Result<LlmResponse, LlmError>
    where
        F: FnMut(LlmStreamDelta) + Send,
    {
        let url = resolve_endpoint_url(endpoint)?;
        let body = build_gemini_interactions_body(endpoint, req);

        let mut builder = self
            .http
            .post(&url)
            .header("Content-Type", "application/json");
        if !secret.is_empty() {
            builder = builder.header("x-goog-api-key", secret.expose());
        }
        if endpoint.stream {
            builder = builder.header(reqwest::header::ACCEPT, "text/event-stream");
        }
        for (k, v) in &endpoint.extra_headers {
            builder = builder.header(k, v);
        }

        let resp = self.send_json(builder, body, endpoint, cancel).await?;
        let meta = ResponseMeta::from_response(&resp);

        enum GeminiStep {
            Thought {
                summary: String,
                signature: String,
            },
            ModelOutput(String),
            FunctionCall {
                id: String,
                name: String,
                args_buf: String,
                initial_args: Option<Value>,
            },
        }
        let mut steps: Vec<GeminiStep> = Vec::new();
        let mut usage = TokenUsage::default();
        let mut cache_reported = false;
        let mut interaction_id: Option<String> = None;
        let mut incomplete = false;
        let mut open_tools = HashSet::new();
        let mut diag = StreamDiag::default();

        let body_kind = read_provider_body(resp, cancel, endpoint.stream, |event_name, data| {
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                diag.note(event_name, data);
                return;
            };
            let ev_type = v
                .get("event_type")
                .and_then(Value::as_str)
                .or_else(|| v.get("type").and_then(Value::as_str))
                .unwrap_or(event_name);
            diag.note(ev_type, data);
            if diag.failed() {
                return;
            }
            if diag.terminal {
                diag.fail("event after response completion".into(), true);
                return;
            }
            if let Some(u) = v
                .pointer("/interaction/usage")
                .or_else(|| v.get("usage"))
                .filter(|v| v.is_object())
            {
                let (parsed, reported) = parse_gemini_usage_with_meta(u);
                usage = parsed;
                cache_reported = cache_reported || reported;
            }
            match ev_type {
                "step.stop" => {
                    if let Some(idx) = v.get("index").and_then(Value::as_u64) {
                        open_tools.remove(&(idx as usize));
                    }
                }
                "interaction.created" => {
                    if let Some(id) = v
                        .get("interaction")
                        .and_then(|i| i.get("id"))
                        .and_then(Value::as_str)
                    {
                        if !id.is_empty() {
                            interaction_id = Some(id.to_string());
                        }
                    }
                }
                "step.start" => {
                    let idx = v
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(steps.len());
                    while steps.len() <= idx {
                        steps.push(GeminiStep::ModelOutput(String::new()));
                    }
                    if let Some(st) = v.get("step") {
                        match st.get("type").and_then(Value::as_str).unwrap_or("") {
                            "thought" => {
                                let signature = st
                                    .get("signature")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let mut summary = String::new();
                                if let Some(arr) = st.get("summary").and_then(Value::as_array) {
                                    for item in arr {
                                        if let Some(t) = item.get("text").and_then(Value::as_str) {
                                            summary.push_str(t);
                                        }
                                    }
                                }
                                if !summary.is_empty() {
                                    on_delta(LlmStreamDelta::Thinking(summary.clone()));
                                }
                                if let Some(slot) = steps.get_mut(idx) {
                                    *slot = GeminiStep::Thought { summary, signature };
                                }
                            }
                            "function_call" => {
                                open_tools.insert(idx);
                                let id = st
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let name = st
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let initial_args = st
                                    .get("arguments")
                                    .filter(|a| !a.is_null() && a.as_object().is_some_and(|m| !m.is_empty()))
                                    .cloned();
                                if !name.is_empty() {
                                    on_delta(LlmStreamDelta::ToolStart {
                                        id: id.clone(),
                                        name: name.clone(),
                                    });
                                }
                                if let Some(slot) = steps.get_mut(idx) {
                                    *slot = GeminiStep::FunctionCall {
                                        id,
                                        name,
                                        args_buf: String::new(),
                                        initial_args,
                                    };
                                }
                            }
                            _ => {
                                let mut init = String::new();
                                if let Some(arr) = st.get("content").and_then(Value::as_array) {
                                    for item in arr {
                                        let ctype = item.get("type").and_then(Value::as_str).unwrap_or("text");
                                        if ctype == "text" {
                                            if let Some(t) = item.get("text").and_then(Value::as_str) {
                                                init.push_str(t);
                                            }
                                        }
                                    }
                                }
                                if !init.is_empty() {
                                    on_delta(LlmStreamDelta::Text(init.clone()));
                                }
                                if let Some(slot) = steps.get_mut(idx) {
                                    *slot = GeminiStep::ModelOutput(init);
                                }
                            }
                        }
                    }
                }
                "step.delta" => {
                    let idx = v
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(0);
                    if let (Some(slot), Some(d)) = (steps.get_mut(idx), v.get("delta")) {
                        if matches!(
                            d.get("type").and_then(Value::as_str),
                            Some("input_json_delta" | "arguments_delta" | "arguments")
                        ) && !open_tools.contains(&idx)
                        {
                            diag.fail("tool delta outside open item".into(), true);
                            return;
                        }
                        match d.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => {
                                if let Some(t) = d.get("text").and_then(Value::as_str) {
                                    if let GeminiStep::ModelOutput(buf) = slot {
                                        buf.push_str(t);
                                    }
                                    if !t.is_empty() {
                                        on_delta(LlmStreamDelta::Text(t.to_string()));
                                    }
                                }
                            }
                            "thought_summary" => {
                                let t = d
                                    .get("content")
                                    .and_then(|c| c.get("text"))
                                    .and_then(Value::as_str)
                                    .or_else(|| d.get("text").and_then(Value::as_str))
                                    .unwrap_or("");
                                if !t.is_empty() {
                                    if let GeminiStep::Thought { summary, .. } = slot {
                                        summary.push_str(t);
                                    }
                                    on_delta(LlmStreamDelta::Thinking(t.to_string()));
                                }
                            }
                            "thought_signature" => {
                                if let Some(sig) = d.get("signature").and_then(Value::as_str) {
                                    if let GeminiStep::Thought { signature, .. } = slot {
                                        signature.push_str(sig);
                                    }
                                }
                            }
                            "arguments_delta" => {
                                if let Some(chunk) = d.get("arguments").and_then(Value::as_str) {
                                    if let GeminiStep::FunctionCall { id, args_buf, .. } = slot {
                                        args_buf.push_str(chunk);
                                        on_delta(LlmStreamDelta::ToolInput {
                                            id: id.clone(),
                                            partial_json: chunk.to_string(),
                                        });
                                    }
                                }
                            }
                            "arguments" => {
                                if let Some(pa) = d.get("partial_arguments") {
                                    if let GeminiStep::FunctionCall { id, args_buf, initial_args, .. } = slot {
                                        if let Some(s) = pa.as_str() {
                                            args_buf.push_str(s);
                                            on_delta(LlmStreamDelta::ToolInput {
                                                id: id.clone(),
                                                partial_json: s.to_string(),
                                            });
                                        } else if pa.is_object() {
                                            *initial_args = Some(pa.clone());
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "interaction.completed" => {
                    diag.terminal = true;
                    if let Some(inter) = v.get("interaction") {
                        diagnostics::note_completed(inter);
                        if let Some(id) = inter.get("id").and_then(Value::as_str) {
                            if !id.is_empty() {
                                interaction_id = Some(id.to_string());
                            }
                        }

                        match inter.get("status").and_then(Value::as_str).unwrap_or("") {
                            "failed" => {
                                let msg = provider_error_message(inter, "Gemini interaction failed");
                                diag.fail(
                                    format!("provider interaction failed: {msg}"),
                                    provider_error_is_transient(&msg),
                                );
                            }
                            "incomplete" => {
                                incomplete = true;
                            }
                            _ => {}
                        }
                    }
                }
                "error" => {
                    let code = extract_provider_error_code(&v);
                    let msg = provider_error_message(&v, "provider stream error");
                    diag.fail(
                        format!("provider stream error: {msg}"),
                        provider_error_is_transient_with_code(code.as_deref(), &msg),
                    );
                }
                _ => {}
            }
        })
        .await;
        diag.usage = usage;
        let body_kind = body_kind.map_err(|err| match err {
            LlmError::Http(_) if !diag.events.is_empty() => {
                meta.interrupted(&diag, "transport error")
            }
            other => other,
        })?;

        if let ProviderBody::Json(raw) = body_kind {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if v.get("error").is_some_and(|e| !e.is_null())
                    || v.get("status").and_then(Value::as_str) == Some("failed")
                {
                    let msg = provider_error_message(&v, "Gemini interaction error");
                    return Err(meta.stream_failure(
                        format!("provider returned an error: {msg}"),
                        provider_error_is_transient(&msg),
                        &diag,
                        &raw,
                    ));
                }
            }
            return parse_gemini_non_stream(&raw, on_delta)
                .map_err(|e| meta.attach_json_context(e, &raw));
        }
        if let Some(err) = diag.take_error(&meta) {
            return Err(err);
        }

        if !diag.terminal || !open_tools.is_empty() {
            return Err(meta.interrupted(&diag, "missing interaction.completed or step.stop"));
        }
        for step in &steps {
            if let GeminiStep::FunctionCall { name, args_buf, .. } = step {
                if incomplete
                    || name.is_empty()
                    || (!args_buf.is_empty() && !valid_tool_args(args_buf))
                {
                    return Err(meta.interrupted(&diag, "incomplete function_call"));
                }
            }
        }
        let mut blocks = Vec::new();
        let mut has_tool_use = false;
        for (idx, step) in steps.into_iter().enumerate() {
            match step {
                GeminiStep::Thought { summary, signature } => {
                    if !summary.is_empty() {
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::Thinking(summary.clone())),
                        });
                    }
                    if !signature.is_empty() {
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
                                id: String::new(),
                                summary: if summary.is_empty() {
                                    Vec::new()
                                } else {
                                    vec![summary]
                                },
                                encrypted_content: signature,
                            })),
                        });
                    }
                }
                GeminiStep::ModelOutput(t) if !t.is_empty() => {
                    blocks.push(ContentBlock {
                        kind: Some(content_block::Kind::Text(t)),
                    });
                }
                GeminiStep::FunctionCall {
                    id,
                    name,
                    args_buf,
                    initial_args,
                } if !name.is_empty() => {
                    let call_id = if id.is_empty() {
                        format!("call_{idx}")
                    } else {
                        id
                    };
                    let input_json = if !args_buf.is_empty() {
                        normalize_tool_json(&args_buf)
                    } else if let Some(val) = initial_args {
                        serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_string())
                    } else {
                        "{}".to_string()
                    };
                    blocks.push(ContentBlock {
                        kind: Some(content_block::Kind::ToolUse(ToolUse {
                            id: call_id,
                            name,
                            input_json,
                        })),
                    });
                    has_tool_use = true;
                }
                _ => {}
            }
        }

        let stop_reason = if incomplete {
            "max_tokens".to_string()
        } else if has_tool_use {
            "tool_use".to_string()
        } else {
            "end_turn".to_string()
        };
        let out = LlmResponse {
            limit_history: Vec::new(),
            blocks,
            stop_reason,
            usage,
            cache_reported,
            response_id: interaction_id,
            cache_diagnostics: None,
        };
        if response_is_empty(&out) {
            let why = if diag.terminal {
                "provider stream completed without any text or tool call"
            } else {
                "provider stream ended before interaction.completed (truncated) with no text or tool call"
            };
            return Err(meta.stream_failure(why.to_string(), true, &diag, ""));
        }
        Ok(out)
    }
}

/// Result of reading a successful provider response body.
enum ProviderBody {
    /// The body was framed as Server-Sent Events and every event was dispatched.
    Streamed,
    /// No SSE line appeared; the whole body is returned for plain JSON decoding.
    Json(String),
}

/// Metadata of a provider response, used for diagnostic error messages.
struct ResponseMeta {
    status: u16,
    content_type: String,
}

impl ResponseMeta {
    fn from_response(resp: &reqwest::Response) -> Self {
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("<missing>")
            .to_string();
        Self {
            status: resp.status().as_u16(),
            content_type,
        }
    }

    fn invalid_json(&self, source: serde_json::Error, raw: &str) -> LlmError {
        let preview = sanitize_body_preview(raw);
        tracing::warn!(
            status = self.status,
            content_type = %self.content_type,
            preview = %preview,
            error = %source,
            "invalid JSON response from provider"
        );
        LlmError::InvalidResponse {
            status: self.status,
            content_type: self.content_type.clone(),
            preview,
            source,
        }
    }

    fn stream_failure(
        &self,
        message: String,
        retryable: bool,
        diag: &StreamDiag,
        raw: &str,
    ) -> LlmError {
        let preview_src = if raw.is_empty() {
            diag.preview.as_str()
        } else {
            raw
        };
        let preview = sanitize_body_preview(preview_src);
        let events = diag.events_text();
        tracing::warn!(
            status = self.status,
            content_type = %self.content_type,
            events = %events,
            preview = %preview,
            retryable,
            message = %message,
            "provider stream failed or returned no usable output"
        );
        LlmError::StreamFailure {
            message,
            status: self.status,
            content_type: self.content_type.clone(),
            events,
            preview,
            retryable,
            usage: Box::new(diag.usage),
        }
    }

    fn interrupted(&self, diag: &StreamDiag, message: &str) -> LlmError {
        self.stream_failure(
            format!("provider stream truncated: {message}"),
            true,
            diag,
            "",
        )
    }

    fn attach_json_context(&self, err: LlmError, raw: &str) -> LlmError {
        match err {
            LlmError::Json(source) => self.invalid_json(source, raw),
            other => other,
        }
    }
}

/// Diagnostics collected while consuming a provider SSE stream.
#[derive(Default)]
struct StreamDiag {
    usage: TokenUsage,
    events: Vec<String>,
    preview: String,
    terminal: bool,
    error: Option<(String, bool)>,
}

impl StreamDiag {
    fn note(&mut self, ev_type: &str, data: &str) {
        if self.events.len() < 12 && self.events.last().map(String::as_str) != Some(ev_type) {
            self.events.push(ev_type.to_string());
        }
        if self.preview.len() < 600 {
            self.preview.push_str(data);
            self.preview.push(' ');
        }
    }

    fn failed(&self) -> bool {
        self.error.is_some()
    }

    fn fail(&mut self, message: String, retryable: bool) {
        if self.error.is_none() {
            self.error = Some((message, retryable));
        }
    }

    fn events_text(&self) -> String {
        if self.events.is_empty() {
            "<none>".to_string()
        } else {
            self.events.join(", ")
        }
    }

    fn take_error(&mut self, meta: &ResponseMeta) -> Option<LlmError> {
        let (message, retryable) = self.error.take()?;
        Some(meta.stream_failure(message, retryable, self, ""))
    }
}

/// Shared event accumulator for OpenAI Responses streaming (both HTTP SSE and WebSocket).
pub(crate) struct ResponsesStreamAccumulator {
    final_resp: Option<LlmResponse>,
    text_acc: String,
    thinking_acc: String,
    fc_calls: HashMap<String, String>,
    open_tools: HashSet<String>,
    usage: TokenUsage,
    cache_reported: bool,
    pub(crate) diag: StreamDiag,
    incomplete_reason: Option<String>,
    last_error_code: Option<String>,
}

impl ResponsesStreamAccumulator {
    pub(crate) fn new() -> Self {
        Self {
            final_resp: None,
            text_acc: String::new(),
            thinking_acc: String::new(),
            fc_calls: HashMap::new(),
            open_tools: HashSet::new(),
            usage: TokenUsage::default(),
            cache_reported: false,
            diag: StreamDiag::default(),
            incomplete_reason: None,
            last_error_code: None,
        }
    }

    pub(crate) fn is_terminal(&self) -> bool {
        self.diag.terminal || self.diag.failed()
    }

    pub(crate) fn error_code(&self) -> Option<&str> {
        self.last_error_code.as_deref()
    }

    pub(crate) fn feed_raw<F>(
        &mut self,
        event_name: &str,
        data: &str,
        client: &LlmClient,
        on_delta: &mut F,
    ) where
        F: FnMut(LlmStreamDelta),
    {
        if data == "[DONE]" {
            self.diag.note("[DONE]", data);
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            self.diag.note(event_name, data);
            return;
        };
        let ev_type = v.get("type").and_then(Value::as_str).unwrap_or(event_name);
        self.diag.note(ev_type, data);
        if self.diag.failed() || self.diag.terminal {
            return;
        }
        if let Some(u) = v
            .pointer("/response/usage")
            .or_else(|| v.get("usage"))
            .filter(|v| v.as_object().is_some_and(|obj| !obj.is_empty()))
        {
            let (parsed, reported) = parse_responses_usage_with_meta(u);
            self.usage = parsed;
            self.cache_reported = self.cache_reported || reported;
            self.diag.usage = self.usage;
        }
        match ev_type {
            "response.output_item.done" => {
                if let Some(item) = v.get("item").filter(|i| i["type"] == "function_call") {
                    let id = item["id"].as_str().unwrap_or("");
                    if item["status"].as_str().is_some_and(|s| s != "completed") {
                        self.diag.fail("incomplete response tool item".into(), true);
                    } else {
                        self.open_tools.remove(id);
                    }
                }
            }
            "response.output_text.delta" => {
                if let Some(d) = v.get("delta").and_then(Value::as_str) {
                    self.text_acc.push_str(d);
                    on_delta(LlmStreamDelta::Text(d.to_string()));
                }
            }
            "response.reasoning_summary_text.delta" => {
                if let Some(d) = v.get("delta").and_then(Value::as_str) {
                    self.thinking_acc.push_str(d);
                    on_delta(LlmStreamDelta::Thinking(d.to_string()));
                }
            }
            "response.output_item.added" => {
                if let Some(item) = v.get("item") {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        let item_id = item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let call_id = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or(&item_id)
                            .to_string();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if item_id.is_empty() || self.fc_calls.contains_key(&item_id) {
                            self.diag
                                .fail("missing or duplicate tool item id".into(), true);
                            return;
                        }
                        self.open_tools.insert(item_id.clone());
                        self.fc_calls.insert(item_id, call_id.clone());
                        on_delta(LlmStreamDelta::ToolStart { id: call_id, name });
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let item_id = v.get("item_id").and_then(Value::as_str).unwrap_or("");
                if !self.open_tools.contains(item_id) {
                    self.diag.fail("tool delta outside open item".into(), true);
                    return;
                }
                if let Some(d) = v.get("delta").and_then(Value::as_str) {
                    if let Some(call_id) = self.fc_calls.get(item_id) {
                        on_delta(LlmStreamDelta::ToolInput {
                            id: call_id.clone(),
                            partial_json: d.to_string(),
                        });
                    }
                }
            }
            "response.completed" | "response.incomplete" => {
                self.diag.terminal = true;
                if let Some(r_obj) = v.get("response") {
                    let mut calls = HashSet::new();
                    let items = r_obj["output"].as_array().into_iter().flatten();
                    for item in items.filter(|i| i["type"] == "function_call") {
                        let id = item["call_id"].as_str().unwrap_or("");
                        if ev_type != "response.completed"
                            || id.is_empty()
                            || !calls.insert(id)
                            || item["name"].as_str().is_none_or(str::is_empty)
                            || item["status"].as_str().is_some_and(|s| s != "completed")
                            || !item["arguments"].as_str().is_some_and(valid_tool_args)
                        {
                            self.diag
                                .fail("incomplete response function_call".into(), true);
                            return;
                        }
                    }
                    if !self.open_tools.is_empty()
                        || self
                            .fc_calls
                            .values()
                            .any(|id| !calls.contains(id.as_str()))
                        || (ev_type == "response.completed"
                            && r_obj["status"].as_str().is_some_and(|s| s != "completed"))
                    {
                        self.diag.fail(
                            "missing output_item.done or incomplete response".into(),
                            true,
                        );
                        return;
                    }
                    if let Ok(mut meta) = client.responses_meta.lock() {
                        meta.record_from_completed(r_obj, &client.message_id);
                    }
                    let mut parsed = parse_responses_completed_object(r_obj, false, on_delta);
                    if parsed.usage == TokenUsage::default() {
                        parsed.usage = self.usage;
                        parsed.cache_reported = self.cache_reported;
                    }
                    if ev_type == "response.incomplete" {
                        let reason = r_obj
                            .get("incomplete_details")
                            .and_then(|d| d.get("reason"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if reason.is_empty()
                            || reason == "max_output_tokens"
                            || reason == "max_tokens"
                        {
                            parsed.stop_reason = "max_tokens".to_string();
                        }
                        self.incomplete_reason = Some(reason);
                    }
                    self.final_resp = Some(parsed);
                } else if ev_type == "response.incomplete" {
                    self.incomplete_reason = Some(String::new());
                }
            }
            "response.failed" => {
                let code = extract_provider_error_code(&v);
                self.last_error_code = code.clone();
                let msg = provider_error_message(&v, "Response failed");
                self.diag.fail(
                    format!("provider response failed: {msg}"),
                    provider_error_is_transient_with_code(code.as_deref(), &msg),
                );
            }
            "error" => {
                let code = extract_provider_error_code(&v);
                self.last_error_code = code.clone();
                let msg = provider_error_message(&v, "provider stream error");
                self.diag.fail(
                    format!("provider stream error: {msg}"),
                    provider_error_is_transient_with_code(code.as_deref(), &msg),
                );
            }
            _ => {
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    let code = extract_provider_error_code(&v);
                    self.last_error_code = code.clone();
                    let msg = provider_error_message(&v, "provider stream error");
                    self.diag.fail(
                        format!("provider stream error: {msg}"),
                        provider_error_is_transient_with_code(code.as_deref(), &msg),
                    );
                }
            }
        }
    }

    pub(crate) fn finish(
        mut self,
        meta: &ResponseMeta,
        model: &str,
        fp: &ResponsesPrefixFingerprint,
    ) -> Result<LlmResponse, LlmError> {
        if let Some(err) = self.diag.take_error(meta) {
            return Err(err);
        }
        if self.final_resp.is_none() {
            return Err(meta.interrupted(&self.diag, "stream ended without response.completed"));
        }
        if let Some(done) = self.final_resp {
            if !response_is_empty(&done) {
                log_responses_cache_metrics(
                    model,
                    fp,
                    &done.usage,
                    done.response_id.as_deref(),
                    done.cache_diagnostics.as_deref(),
                );
                return Ok(done);
            }
        }

        let mut blocks = Vec::new();
        if !self.thinking_acc.is_empty() {
            blocks.push(ContentBlock {
                kind: Some(content_block::Kind::Thinking(self.thinking_acc)),
            });
        }
        if !self.text_acc.is_empty() {
            blocks.push(ContentBlock {
                kind: Some(content_block::Kind::Text(self.text_acc)),
            });
        }
        let stop_reason = "end_turn".to_string();
        let out = LlmResponse {
            limit_history: Vec::new(),
            blocks,
            stop_reason,
            usage: self.usage,
            cache_reported: self.cache_reported,
            response_id: None,
            cache_diagnostics: None,
        };
        if response_is_empty(&out) {
            let why = if let Some(reason) = &self.incomplete_reason {
                let reason = if reason.is_empty() {
                    "unknown"
                } else {
                    reason.as_str()
                };
                format!("provider response incomplete ({reason}) with no usable output")
            } else if self.diag.terminal {
                "provider completed the response without any text or tool call".to_string()
            } else {
                "provider stream ended without response.completed and produced no text or tool call (truncated or empty reply)".to_string()
            };
            return Err(meta.stream_failure(
                why,
                self.incomplete_reason.is_none(),
                &self.diag,
                "",
            ));
        }
        if let Some(reason) = &self.incomplete_reason {
            if reason.is_empty() || reason == "max_output_tokens" || reason == "max_tokens" {
                let mut out = out;
                out.stop_reason = "max_tokens".to_string();
                log_responses_cache_metrics(
                    model,
                    fp,
                    &out.usage,
                    out.response_id.as_deref(),
                    out.cache_diagnostics.as_deref(),
                );
                return Ok(out);
            }
        }
        log_responses_cache_metrics(
            model,
            fp,
            &out.usage,
            out.response_id.as_deref(),
            out.cache_diagnostics.as_deref(),
        );
        Ok(out)
    }
}

fn extract_provider_error_code(v: &Value) -> Option<String> {
    for obj in [
        v.get("response").and_then(|r| r.get("error")),
        v.get("error"),
        Some(v),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(code) = obj
            .get("code")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            return Some(code.to_string());
        }
    }
    None
}

/// Extracts a readable message (with code) from a provider error payload.
fn provider_error_message(v: &Value, fallback: &str) -> String {
    let objs = [
        v.get("response").and_then(|r| r.get("error")),
        v.get("error"),
    ];
    // Some tier rejections name the field only in `param`, not the message or code.
    let tier_param = objs
        .into_iter()
        .flatten()
        .chain([v])
        .any(|o| o.get("param").and_then(Value::as_str) == Some("service_tier"));
    let mut msg: Option<String> = None;
    let mut code: Option<String> = None;
    for o in objs.into_iter().flatten() {
        if o.is_null() {
            continue;
        }
        if let Some(t) = o.as_str() {
            if msg.is_none() && !t.is_empty() {
                msg = Some(t.to_string());
            }
            continue;
        }
        if msg.is_none() {
            msg = o
                .get("message")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(ToOwned::to_owned);
        }
        if code.is_none() {
            code = o
                .get("code")
                .or_else(|| o.get("type"))
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(ToOwned::to_owned);
        }
    }
    if msg.is_none() {
        msg = v
            .get("message")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned);
    }
    if code.is_none() {
        code = v
            .get("code")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned);
    }
    let mut msg = msg.unwrap_or_else(|| fallback.to_string());
    if let Some(code) = code {
        if !msg.contains(&code) {
            msg = format!("{msg} ({code})");
        }
    }
    if tier_param && !msg.contains("service_tier") {
        msg = format!("service_tier: {msg}");
    }
    sanitize_body_preview(&msg)
}

/// Transient provider-side failures worth retrying (aligned with HarnessStudio retry classification).
fn provider_error_is_transient(msg: &str) -> bool {
    provider_error_is_transient_with_code(None, msg)
}

fn provider_error_is_transient_with_code(code: Option<&str>, msg: &str) -> bool {
    if let Some(c) = code {
        let c_lower = c.trim().to_ascii_lowercase();
        if [
            "invalid_prompt",
            "invalid_request_error",
            "invalid_request",
            "invalid_value",
            "unsupported_value",
            "context_length_exceeded",
            "content_policy_violation",
            "invalid_encrypted_content",
            "invalid_api_key",
            "authentication_error",
            "permission_denied",
            "insufficient_quota",
            "model_not_found",
        ]
        .iter()
        .any(|k| c_lower == *k)
        {
            return false;
        }
    }
    let lower = msg.to_lowercase();
    if [
        "invalid prompt",
        "invalid_prompt",
        "invalid_request_error",
        "violating our usage policy",
        "content_policy_violation",
        "context_length_exceeded",
        "invalid_encrypted_content",
        "try again with a different",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return false;
    }
    [
        "overloaded",
        "rate limit",
        "rate_limit",
        "temporarily unavailable",
        "server_error",
        "server error",
        "too many requests",
        "timeout",
        "timed out",
        "internal error",
        "try again",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

/// Detects an error / failed status in a non-streaming Responses JSON body.
fn responses_json_error(v: &Value) -> Option<(String, bool)> {
    let top_error = v.get("error").is_some_and(|e| !e.is_null());
    if v.get("type").and_then(Value::as_str) == Some("error")
        || (top_error && v.get("output").is_none())
    {
        let code = extract_provider_error_code(v);
        let msg = provider_error_message(v, "provider error");
        return Some((
            format!("provider returned an error: {msg}"),
            provider_error_is_transient_with_code(code.as_deref(), &msg),
        ));
    }
    let resp = if v.get("output").is_some()
        || v.get("object").and_then(Value::as_str) == Some("response")
    {
        v
    } else {
        v.get("response").unwrap_or(v)
    };
    if resp.get("status").and_then(Value::as_str) == Some("failed")
        || resp.get("error").is_some_and(|e| !e.is_null())
    {
        let code = extract_provider_error_code(resp);
        let msg = provider_error_message(resp, "Response failed");
        return Some((
            format!("provider response failed: {msg}"),
            provider_error_is_transient_with_code(code.as_deref(), &msg),
        ));
    }
    None
}

/// Short, single-line preview of a response body with bearer tokens and sk- keys redacted.
fn sanitize_body_preview(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "<empty>".to_string();
    }
    let redacted = redact_secrets(&collapsed);
    let mut chars = redacted.chars();
    let preview: String = chars.by_ref().take(200).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

pub(crate) fn redact_secrets(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let is_token_byte =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=');
    while i < bytes.len() {
        let boundary = input.is_char_boundary(i);
        if boundary && lower[i..].starts_with("bearer ") {
            out.push_str(&input[i..i + 7]);
            i += 7;
            while i < bytes.len() && bytes[i] == b' ' {
                out.push(' ');
                i += 1;
            }
            if i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                out.push_str("***");
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
            }
            continue;
        }
        if boundary && lower[i..].starts_with("sk-") {
            out.push_str("sk-***");
            i += 3;
            while i < bytes.len() && is_token_byte(bytes[i]) {
                i += 1;
            }
            continue;
        }
        let Some(ch) = input[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// True for lines that belong to the SSE framing (event:, data:, id:, retry:, comments).
fn is_sse_line(line: &str) -> bool {
    line.starts_with(':')
        || line.starts_with("event:")
        || line.starts_with("data:")
        || line.starts_with("id:")
        || line.starts_with("retry:")
}

#[derive(Default)]
struct SseAssembler {
    current_event: String,
    current_data: Vec<String>,
}

impl SseAssembler {
    fn feed_line<F: FnMut(&str, &str)>(&mut self, line: &str, on_event: &mut F) {
        if line.is_empty() {
            self.flush(on_event);
            self.current_event.clear();
            return;
        }
        if line.starts_with(':') {
            return;
        }
        if let Some(rest) = line.strip_prefix("event:") {
            self.current_event = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data:") {
            self.current_data
                .push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        }
    }

    fn flush<F: FnMut(&str, &str)>(&mut self, on_event: &mut F) {
        if !self.current_data.is_empty() {
            let joined = self.current_data.join("\n");
            on_event(&self.current_event, &joined);
            self.current_data.clear();
        }
    }
}

/// Reads a provider response body, deciding between SSE and plain JSON by content rather
/// than by the Content-Type header (aligned with HarnessStudio's SSELineParser).
///
/// When stream_requested is true, lines are inspected as they arrive: as soon as an SSE
/// line (event:, data:, :, id:, retry:) appears the body is parsed as SSE and events are
/// dispatched incrementally, so streaming latency is preserved. If the stream ends without
/// any SSE line (e.g. the server ignored stream: true), the accumulated body is returned
/// as ProviderBody::Json.
///
/// When stream_requested is false the whole body is buffered; if it is nevertheless framed
/// as SSE it is parsed as SSE, otherwise it is returned as JSON.
async fn read_provider_body<F>(
    resp: reqwest::Response,
    cancel: &CancellationToken,
    stream_requested: bool,
    mut on_event: F,
) -> Result<ProviderBody, LlmError>
where
    F: FnMut(&str, &str),
{
    let mut stream = resp.bytes_stream();
    let mut raw: Vec<u8> = Vec::new();
    let mut line_buf: Vec<u8> = Vec::new();
    let mut assembler = SseAssembler::default();
    let mut saw_sse = false;
    let mut pending_lines: Vec<String> = Vec::new();
    let mut first_line = true;

    loop {
        let chunk_opt = tokio::select! {
            _ = cancel.cancelled() => return Err(LlmError::Cancelled),
            item = stream.next() => item,
        };
        let Some(chunk_res) = chunk_opt else {
            break;
        };
        let chunk = chunk_res?;
        raw.extend_from_slice(&chunk);
        if !stream_requested {
            continue;
        }
        line_buf.extend_from_slice(&chunk);
        while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
            let mut raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
            while matches!(raw_line.last(), Some(b'\n' | b'\r')) {
                let _ = raw_line.pop();
            }
            let mut line = String::from_utf8_lossy(&raw_line).into_owned();
            if first_line {
                first_line = false;
                if let Some(stripped) = line.strip_prefix('\u{feff}') {
                    line = stripped.to_string();
                }
            }
            handle_stream_line(
                line,
                &mut saw_sse,
                &mut pending_lines,
                &mut assembler,
                &mut on_event,
            );
        }
    }

    if stream_requested && !line_buf.is_empty() {
        let mut raw_line = std::mem::take(&mut line_buf);
        while matches!(raw_line.last(), Some(b'\n' | b'\r')) {
            let _ = raw_line.pop();
        }
        let mut line = String::from_utf8_lossy(&raw_line).into_owned();
        if first_line {
            if let Some(stripped) = line.strip_prefix('\u{feff}') {
                line = stripped.to_string();
            }
        }
        handle_stream_line(
            line,
            &mut saw_sse,
            &mut pending_lines,
            &mut assembler,
            &mut on_event,
        );
    }

    if !stream_requested {
        let text = String::from_utf8_lossy(&raw);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let looks_sse = text
            .lines()
            .map(|l| l.trim_end_matches('\r'))
            .any(is_sse_line);
        if !looks_sse {
            return Ok(ProviderBody::Json(text.to_string()));
        }
        for line in text.lines() {
            assembler.feed_line(line.trim_end_matches('\r'), &mut on_event);
        }
        assembler.flush(&mut on_event);
        return Ok(ProviderBody::Streamed);
    }

    if saw_sse {
        assembler.flush(&mut on_event);
        Ok(ProviderBody::Streamed)
    } else {
        let text = String::from_utf8_lossy(&raw);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        Ok(ProviderBody::Json(text.to_string()))
    }
}

fn handle_stream_line<F: FnMut(&str, &str)>(
    line: String,
    saw_sse: &mut bool,
    pending_lines: &mut Vec<String>,
    assembler: &mut SseAssembler,
    on_event: &mut F,
) {
    if *saw_sse {
        assembler.feed_line(&line, on_event);
        return;
    }
    if is_sse_line(&line) {
        *saw_sse = true;
        for prev in pending_lines.drain(..) {
            assembler.feed_line(&prev, on_event);
        }
        assembler.feed_line(&line, on_event);
        return;
    }
    pending_lines.push(line);
}

fn make_status_err(status: u16, body: String) -> LlmError {
    let context_exceeded = status == 413 || is_prompt_too_long_text(&body);
    LlmError::ApiStatus {
        status,
        body,
        context_exceeded,
        retry_after: None,
    }
}

fn valid_tool_args(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw).is_ok_and(|v| v.is_object())
}

fn normalize_tool_json(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "{}".to_string();
    }
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        trimmed.to_string()
    } else {
        json!({ "_raw": trimmed }).to_string()
    }
}

fn default_anthropic_max_tokens(model: &str) -> i32 {
    let m = model.trim().to_lowercase();
    if m.contains("claude-3-opus") || m.contains("claude-3-haiku") || m.contains("claude-3-sonnet")
    {
        4096
    } else if m.contains("claude-3-5") || m.contains("deepseek-chat") {
        8192
    } else {
        16384
    }
}

/// Models are assumed to take images unless the name matches a known text-only family
/// (aligned with HarnessStudio ProviderProfile.guessVision).
pub fn model_accepts_images(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    if m.contains("vision") || m.contains("-vl") || m.contains("vl-") {
        return true;
    }
    !["deepseek", "gpt-3.5", "o1-mini", "o1-preview", "o3-mini"]
        .iter()
        .any(|k| m.contains(k))
}

fn encode_image_data_url(img: &ImageRef) -> Option<String> {
    if !img.inline_bytes.is_empty() {
        let mime = if img.mime_type.is_empty() {
            "image/png"
        } else {
            &img.mime_type
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(&img.inline_bytes);
        Some(format!("data:{mime};base64,{b64}"))
    } else if !img.download_url.is_empty() && img.download_url.starts_with("http") {
        Some(img.download_url.clone())
    } else {
        None
    }
}

fn image_placeholder(img: &ImageRef) -> String {
    let label = if !img.filename.is_empty() {
        img.filename.as_str()
    } else if !img.artifact_id.is_empty() {
        img.artifact_id.as_str()
    } else {
        "image"
    };
    format!("[image omitted: {label}]")
}

fn encode_openai_chat_messages(
    system: &str,
    messages: &[ChatMessage],
    accepts_images: bool,
) -> Vec<Value> {
    let mut out = Vec::new();
    if !system.trim().is_empty() {
        out.push(json!({ "role": "system", "content": system }));
    }
    for msg in messages {
        if msg.role == "assistant" {
            let mut texts = Vec::new();
            let mut thinking = Vec::new();
            let mut tool_calls = Vec::new();
            for b in &msg.blocks {
                match &b.kind {
                    Some(content_block::Kind::Text(t)) => texts.push(t.as_str()),
                    Some(content_block::Kind::Thinking(t)) => thinking.push(t.as_str()),
                    Some(content_block::Kind::ToolUse(tu)) => {
                        tool_calls.push(json!({
                            "id": tu.id,
                            "type": "function",
                            "function": {
                                "name": tu.name,
                                "arguments": normalize_tool_json(&tu.input_json),
                            }
                        }));
                    }
                    _ => {}
                }
            }
            let mut obj = json!({
                "role": "assistant",
                "content": texts.join("\n"),
            });
            if !thinking.is_empty() {
                obj["reasoning_content"] = json!(thinking.join("\n"));
            }
            if !tool_calls.is_empty() {
                obj["tool_calls"] = Value::Array(tool_calls);
            }
            out.push(obj);
        } else {
            let mut user_parts: Vec<Value> = Vec::new();
            for b in &msg.blocks {
                match &b.kind {
                    Some(content_block::Kind::ToolResult(tr)) => {
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": tr.tool_use_id,
                            "content": tr.content,
                        }));
                    }
                    Some(content_block::Kind::Text(t)) => {
                        user_parts.push(json!({ "type": "text", "text": t }));
                    }
                    Some(content_block::Kind::Image(img)) => {
                        if !accepts_images {
                            user_parts
                                .push(json!({ "type": "text", "text": image_placeholder(img) }));
                        } else if let Some(data_url) = encode_image_data_url(img) {
                            user_parts.push(json!({
                                "type": "image_url",
                                "image_url": { "url": data_url }
                            }));
                        }
                    }
                    _ => {}
                }
            }
            if user_parts.len() == 1 {
                if let Some(t) = user_parts[0].get("text").and_then(Value::as_str) {
                    out.push(json!({ "role": "user", "content": t }));
                } else {
                    out.push(json!({ "role": "user", "content": user_parts }));
                }
            } else if !user_parts.is_empty() {
                out.push(json!({ "role": "user", "content": user_parts }));
            }
        }
    }
    out
}

/// True for OpenAI GPT-6.2+ Responses models (e.g. `gpt-6.2-sol`, `gpt-6.3-astra`, `gpt-7`),
/// where top-level `instructions` is appended after `input` beyond cache breakpoints.
pub fn is_gpt6_2_or_later(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if let Some(pos) = name.find("gpt-") {
        let rest = &name[pos + 4..];
        let major_digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(major) = major_digits.parse::<u32>() {
            if major > 6 {
                return true;
            }
            if major < 6 {
                return false;
            }
            let after_major = &rest[major_digits.len()..];
            if let Some(after_dot) = after_major.strip_prefix('.') {
                let minor_digits: String =
                    after_dot.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(minor) = minor_digits.parse::<u32>() {
                    return minor >= 2;
                }
            }
            return false;
        }
    }
    name.contains("astra")
}

/// Builds the Anthropic Messages API request body with ephemeral prompt caching
/// on system prompt, last tool, and trailing stable message block (aligned with HarnessStudio).
pub fn build_anthropic_body(endpoint: &ModelEndpoint, req: &LlmRequest) -> Value {
    let mut messages =
        encode_anthropic_messages(&req.messages, model_accepts_images(&endpoint.model));
    if let Some(last_msg) = messages.last_mut() {
        if let Some(blocks) = last_msg.get_mut("content").and_then(Value::as_array_mut) {
            if let Some(last_block) = blocks.last_mut().and_then(Value::as_object_mut) {
                last_block.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
            }
        }
    }
    if let Some(ctx) = req
        .runtime_context
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let ctx_block = json!({ "type": "text", "text": ctx });
        if let Some(last_msg) = messages
            .last_mut()
            .filter(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        {
            if let Some(blocks) = last_msg.get_mut("content").and_then(Value::as_array_mut) {
                blocks.push(ctx_block);
            }
        } else {
            messages.push(json!({ "role": "user", "content": [ctx_block] }));
        }
    }
    let max_toks = if endpoint.max_tokens > 0 {
        endpoint.max_tokens
    } else {
        default_anthropic_max_tokens(&endpoint.model)
    };
    let mut body = json!({
        "model": endpoint.model.trim(),
        "max_tokens": max_toks,
        "messages": messages,
        "stream": endpoint.stream,
    });
    if !req.system.trim().is_empty() {
        body["system"] = json!([{
            "type": "text",
            "text": req.system,
            "cache_control": { "type": "ephemeral" },
        }]);
    }
    if let Some(temp) = endpoint.temperature {
        body["temperature"] = json!(temp);
    }
    if !req.tools.is_empty() {
        let mut tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input_schema,
                })
            })
            .collect();
        if let Some(last_tool) = tools.last_mut().and_then(Value::as_object_mut) {
            last_tool.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
        }
        body["tools"] = Value::Array(tools);
    }
    body
}

/// Builds a Gemini Interactions API (`POST /v1beta/interactions`) stateless request body.
/// Keeps `system_instruction` and `tools` immutable across turns and places volatile
/// `runtime_context` in a trailing `user_input` step to maximize implicit prompt cache hits.
pub fn build_gemini_interactions_body(endpoint: &ModelEndpoint, req: &LlmRequest) -> Value {
    let mut steps = encode_gemini_steps(&req.messages, model_accepts_images(&endpoint.model));
    if let Some(ctx) = req
        .runtime_context
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        steps.push(json!({
            "type": "user_input",
            "content": [{ "type": "text", "text": ctx }],
        }));
    }
    let mut body = json!({
        "model": endpoint.model.trim(),
        "input": steps,
        "store": false,
        "stream": endpoint.stream,
    });
    if !req.system.trim().is_empty() {
        body["system_instruction"] = json!(req.system);
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema,
                })
            })
            .collect();
        body["tools"] = Value::Array(tools);
    }
    let mut gen_cfg = serde_json::Map::new();
    if endpoint.max_tokens > 0 {
        gen_cfg.insert("max_output_tokens".to_string(), json!(endpoint.max_tokens));
    }
    if let Some(temp) = endpoint.temperature {
        gen_cfg.insert("temperature".to_string(), json!(temp));
    }
    let effort = ReasoningEffort::try_from(endpoint.reasoning_effort)
        .unwrap_or(ReasoningEffort::Unspecified);
    let raw_level = if !endpoint.reasoning_level.trim().is_empty() {
        Some(endpoint.reasoning_level.trim().to_ascii_lowercase())
    } else {
        match effort {
            ReasoningEffort::Minimal => Some("minimal".to_string()),
            ReasoningEffort::Low => Some("low".to_string()),
            ReasoningEffort::Medium => Some("medium".to_string()),
            ReasoningEffort::High => Some("high".to_string()),
            ReasoningEffort::Unspecified => None,
        }
    };
    if let Some(level) = raw_level {
        let mapped = match level.as_str() {
            "ultra" | "max" => "xhigh",
            other => other,
        };
        gen_cfg.insert("thinking_level".to_string(), json!(mapped));
        gen_cfg.insert("thinking_summaries".to_string(), json!("auto"));
    }
    if !gen_cfg.is_empty() {
        body["generation_config"] = Value::Object(gen_cfg);
    }
    body
}

fn encode_gemini_steps(messages: &[ChatMessage], accepts_images: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let mut tool_names_by_id: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for msg in messages {
        if msg.role == "assistant" {
            let mut pending_text: Vec<Value> = Vec::new();
            let flush_text = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
                if !pending.is_empty() {
                    out.push(json!({
                        "type": "model_output",
                        "content": std::mem::take(pending),
                    }));
                }
            };
            for b in &msg.blocks {
                match &b.kind {
                    Some(content_block::Kind::Reasoning(r)) if !r.encrypted_content.is_empty() => {
                        flush_text(&mut out, &mut pending_text);
                        let mut step = serde_json::Map::new();
                        step.insert("type".to_string(), json!("thought"));
                        step.insert("signature".to_string(), json!(r.encrypted_content));
                        if !r.summary.is_empty() {
                            let summaries: Vec<Value> = r
                                .summary
                                .iter()
                                .filter(|s| !s.is_empty())
                                .map(|s| json!({ "type": "text", "text": s }))
                                .collect();
                            if !summaries.is_empty() {
                                step.insert("summary".to_string(), Value::Array(summaries));
                            }
                        }
                        out.push(Value::Object(step));
                    }
                    Some(content_block::Kind::Text(t)) if !t.is_empty() => {
                        pending_text.push(json!({ "type": "text", "text": t }));
                    }
                    Some(content_block::Kind::ToolUse(tu)) => {
                        flush_text(&mut out, &mut pending_text);
                        tool_names_by_id.insert(tu.id.clone(), tu.name.clone());
                        let parsed = serde_json::from_str::<Value>(&tu.input_json)
                            .ok()
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({}));
                        out.push(json!({
                            "type": "function_call",
                            "id": tu.id,
                            "name": tu.name,
                            "arguments": parsed,
                        }));
                    }
                    _ => {}
                }
            }
            flush_text(&mut out, &mut pending_text);
        } else {
            let mut user_parts: Vec<Value> = Vec::new();
            let flush_user = |out: &mut Vec<Value>, parts: &mut Vec<Value>| {
                if !parts.is_empty() {
                    out.push(json!({
                        "type": "user_input",
                        "content": std::mem::take(parts),
                    }));
                }
            };
            for b in &msg.blocks {
                match &b.kind {
                    Some(content_block::Kind::ToolResult(tr)) => {
                        flush_user(&mut out, &mut user_parts);
                        let name = tool_names_by_id
                            .get(&tr.tool_use_id)
                            .cloned()
                            .unwrap_or_else(|| "tool".to_string());
                        out.push(json!({
                            "type": "function_result",
                            "name": name,
                            "call_id": tr.tool_use_id,
                            "result": [{ "type": "text", "text": tr.content }],
                        }));
                    }
                    Some(content_block::Kind::Text(t)) if !t.is_empty() => {
                        user_parts.push(json!({ "type": "text", "text": t }));
                    }
                    Some(content_block::Kind::Image(img)) if !img.inline_bytes.is_empty() => {
                        if !accepts_images {
                            user_parts.push(json!({ "type": "text", "text": image_placeholder(img) }));
                        } else {
                            let mime = if img.mime_type.is_empty() {
                                "image/png"
                            } else {
                                &img.mime_type
                            };
                            let b64 =
                                base64::engine::general_purpose::STANDARD.encode(&img.inline_bytes);
                            user_parts.push(json!({
                                "type": "image",
                                "mime_type": mime,
                                "data": b64,
                            }));
                        }
                    }
                    _ => {}
                }
            }
            flush_user(&mut out, &mut user_parts);
        }
    }
    out
}

fn parse_gemini_usage_with_meta(u: &Value) -> (TokenUsage, bool) {
    let input_tokens = u
        .get("total_input_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let output_only = u
        .get("total_output_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let thought_tokens = u
        .get("total_thought_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cached_opt = u.get("total_cached_tokens").and_then(Value::as_i64);
    let cache_read_tokens = cached_opt.unwrap_or(0);
    (
        TokenUsage {
            input_tokens,
            output_tokens: output_only + thought_tokens,
            cache_read_tokens,
            cache_write_tokens: 0,
        },
        cached_opt.is_some(),
    )
}

fn parse_gemini_usage(u: &Value) -> TokenUsage {
    parse_gemini_usage_with_meta(u).0
}

fn parse_gemini_non_stream<F>(raw: &str, on_delta: &mut F) -> Result<LlmResponse, LlmError>
where
    F: FnMut(LlmStreamDelta),
{
    let v: Value = serde_json::from_str(raw)?;
    diagnostics::note_completed(&v);
    let interaction_id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let (usage, cache_reported) = v
        .get("usage")
        .map(parse_gemini_usage_with_meta)
        .unwrap_or_default();
    let status = v.get("status").and_then(Value::as_str).unwrap_or("");
    let mut blocks = Vec::new();
    let mut has_tool_use = false;
    if let Some(steps) = v.get("steps").and_then(Value::as_array) {
        for (idx, step) in steps.iter().enumerate() {
            match step.get("type").and_then(Value::as_str).unwrap_or("") {
                "thought" => {
                    let mut summaries = Vec::new();
                    if let Some(arr) = step.get("summary").and_then(Value::as_array) {
                        for item in arr {
                            if let Some(t) = item.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    summaries.push(t.to_string());
                                }
                            }
                        }
                    }
                    let joined = summaries.join("\n");
                    if !joined.is_empty() {
                        on_delta(LlmStreamDelta::Thinking(joined.clone()));
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::Thinking(joined)),
                        });
                    }
                    if let Some(sig) = step.get("signature").and_then(Value::as_str) {
                        if !sig.is_empty() {
                            blocks.push(ContentBlock {
                                kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
                                    id: String::new(),
                                    summary: summaries,
                                    encrypted_content: sig.to_string(),
                                })),
                            });
                        }
                    }
                }
                "model_output" => {
                    if let Some(arr) = step.get("content").and_then(Value::as_array) {
                        for item in arr {
                            let ctype = item.get("type").and_then(Value::as_str).unwrap_or("text");
                            if ctype == "text" {
                                if let Some(t) = item.get("text").and_then(Value::as_str) {
                                    if !t.is_empty() {
                                        on_delta(LlmStreamDelta::Text(t.to_string()));
                                        blocks.push(ContentBlock {
                                            kind: Some(content_block::Kind::Text(t.to_string())),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                "function_call" => {
                    let name = step
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if !name.is_empty() {
                        let id = step
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(ToString::to_string)
                            .unwrap_or_else(|| format!("call_{idx}"));
                        let input_json = step
                            .get("arguments")
                            .map(|a| serde_json::to_string(a).unwrap_or_else(|_| "{}".to_string()))
                            .unwrap_or_else(|| "{}".to_string());
                        on_delta(LlmStreamDelta::ToolStart {
                            id: id.clone(),
                            name: name.clone(),
                        });
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::ToolUse(ToolUse {
                                id,
                                name,
                                input_json,
                            })),
                        });
                        has_tool_use = true;
                    }
                }
                _ => {}
            }
        }
    }
    let stop_reason = if status == "incomplete" {
        "max_tokens".to_string()
    } else if has_tool_use {
        "tool_use".to_string()
    } else {
        "end_turn".to_string()
    };
    Ok(LlmResponse {
        limit_history: Vec::new(),
        blocks,
        stop_reason,
        usage,
        cache_reported,
        response_id: interaction_id,
        cache_diagnostics: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResponsesPrefixFingerprint {
    tools_hash: String,
    system_hash: String,
    instructions_hash: String,
    cache_key: String,
    input_items: usize,
}

fn short_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    hex::encode(&digest[..6])
}

fn responses_prefix_fingerprint(body: &Value) -> ResponsesPrefixFingerprint {
    let tools_bytes = body
        .get("tools")
        .and_then(|v| serde_json::to_vec(v).ok())
        .unwrap_or_default();
    let system_bytes = body
        .get("input")
        .and_then(|v| v.as_array())
        .and_then(|items| {
            items
                .first()
                .filter(|item| item.get("role").and_then(|r| r.as_str()) == Some("developer"))
        })
        .and_then(|v| serde_json::to_vec(v).ok())
        .unwrap_or_default();
    let instructions_bytes = body
        .get("instructions")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .as_bytes();
    let cache_key = body
        .get("prompt_cache_key")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let input_items = body
        .get("input")
        .and_then(|v| v.as_array())
        .map_or(0, Vec::len);
    ResponsesPrefixFingerprint {
        tools_hash: short_sha256(&tools_bytes),
        system_hash: short_sha256(&system_bytes),
        instructions_hash: short_sha256(instructions_bytes),
        cache_key,
        input_items,
    }
}

fn log_responses_cache_metrics(
    model: &str,
    fp: &ResponsesPrefixFingerprint,
    usage: &TokenUsage,
    response_id: Option<&str>,
    cache_diagnostics: Option<&str>,
) {
    // OpenAI Responses API `input_tokens` already includes `cached_tokens`.
    let total_input = usage.input_tokens;
    let hit_pct = if total_input > 0 {
        (usage.cache_read_tokens as f64 / total_input as f64) * 100.0
    } else {
        0.0
    };
    tracing::info!(
        model = %model,
        response_id = response_id.unwrap_or(""),
        cache_key = %fp.cache_key,
        tools_hash = %fp.tools_hash,
        system_hash = %fp.system_hash,
        instructions_hash = %fp.instructions_hash,
        input_items = fp.input_items,
        input_tokens = usage.input_tokens,
        cache_read_tokens = usage.cache_read_tokens,
        cache_write_tokens = usage.cache_write_tokens,
        output_tokens = usage.output_tokens,
        cache_hit_pct = format_args!("{hit_pct:.1}%"),
        cache_diagnostics = cache_diagnostics.unwrap_or(""),
        "openai_responses_cache_metrics"
    );
}

pub fn build_openai_responses_body(endpoint: &ModelEndpoint, req: &LlmRequest) -> Value {
    build_openai_responses_body_with_meta(endpoint, req, None)
}

fn build_openai_responses_body_with_meta(
    endpoint: &ModelEndpoint,
    req: &LlmRequest,
    replay_meta: Option<&ResponsesReplayMeta>,
) -> Value {
    let is_chatgpt = ProviderKind::try_from(endpoint.kind) == Ok(ProviderKind::Chatgpt);
    let gpt6_2_plus = is_gpt6_2_or_later(&endpoint.model);
    let namespace = if is_chatgpt {
        Some(CHATGPT_TOOL_NAMESPACE)
    } else {
        None
    };
    let mut input_items = Vec::new();
    // Per OpenAI Prompt Caching docs, GPT-6.2+ models never cache top-level `instructions`;
    // placing reusable static instructions in an initial `developer` message makes them
    // eligible for caching across all Responses models (and complies with Sign in with ChatGPT,
    // which rejects `role: "system"` but accepts `role: "developer"`).
    // For GPT-6.2+ models, also add an explicit cache breakpoint on the static developer block
    // (implicit mode remains active, guaranteeing the tools + developer prefix is cached).
    if !req.system.trim().is_empty() {
        let mut dev_text = json!({ "type": "input_text", "text": req.system });
        // The ChatGPT (Sign in with ChatGPT) backend rejects `prompt_cache_breakpoint` with
        // HTTP 400 `invalid_parameter` ("prompt_cache_breakpoint is not supported on this model"),
        // so only the public OpenAI Responses API gets the explicit breakpoint; ChatGPT keeps the
        // plain developer block and relies on implicit caching + `prompt_cache_key`.
        if gpt6_2_plus && !is_chatgpt {
            dev_text["prompt_cache_breakpoint"] = json!({ "mode": "explicit" });
        }
        input_items.push(json!({
            "type": "message",
            "role": "developer",
            "content": [dev_text],
        }));
    }
    input_items.extend(encode_responses_input_with_meta(
        &req.messages,
        namespace,
        model_accepts_images(&endpoint.model),
        gpt6_2_plus,
        replay_meta,
    ));
    let volatile_ctx = req
        .runtime_context
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(ctx) = volatile_ctx {
        if !gpt6_2_plus {
            // Earlier Responses models prepend top-level `instructions`, so keep volatile
            // runtime context at the tail of `input` as a standalone user message without
            // mutating prior messages.
            input_items.push(json!({
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": ctx }],
            }));
        }
    }
    let mut body = json!({
        "model": endpoint.model.trim(),
        "input": input_items,
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "stream": is_chatgpt || endpoint.stream,
    });
    if let Some(ctx) = volatile_ctx {
        if gpt6_2_plus {
            // On GPT-6.2+, top-level `instructions` is appended after `input`, beyond
            // eligible cache breakpoints, keeping `input` 100% append-only for cache hits.
            body["instructions"] = json!(ctx);
        }
    }
    if let Some(ref key) = req.prompt_cache_key {
        if !key.trim().is_empty() {
            body["prompt_cache_key"] = json!(key.trim());
        }
    }
    if let Some(ref prev_id) = req.comparison_response_id {
        if !prev_id.trim().is_empty() {
            body["prompt_cache_options"] = json!({
                "comparison_response_id": prev_id.trim(),
            });
        }
    }
    if req.requests_priority(endpoint) {
        body["service_tier"] = json!("priority");
    }
    if !is_chatgpt && endpoint.max_tokens > 0 {
        body["max_output_tokens"] = json!(endpoint.max_tokens);
    }
    if !is_chatgpt {
        if let Some(temp) = endpoint.temperature {
            body["temperature"] = json!(temp);
        }
    }
    let effort = ReasoningEffort::try_from(endpoint.reasoning_effort)
        .unwrap_or(ReasoningEffort::Unspecified);
    let effort_str = if is_chatgpt && !endpoint.reasoning_level.is_empty() {
        Some(endpoint.reasoning_level.as_str())
    } else {
        match effort {
            ReasoningEffort::Minimal => Some("minimal"),
            ReasoningEffort::Low => Some("low"),
            ReasoningEffort::Medium => Some("medium"),
            ReasoningEffort::High => Some("high"),
            ReasoningEffort::Unspecified => None,
        }
    };
    // "ultra" is a catalog preset (max reasoning with automatic task delegation), not a
    // Responses API reasoning.effort value; the ChatGPT API rejects it with HTTP 400.
    let effort_str = effort_str.map(|ef| {
        if ef.trim().eq_ignore_ascii_case("ultra") {
            "max"
        } else {
            ef
        }
    });
    if let Some(ef) = effort_str {
        if is_chatgpt {
            body["reasoning"] = json!({ "effort": ef });
        } else {
            body["reasoning"] = json!({ "effort": ef, "summary": "auto" });
        }
    }
    if !req.tools.is_empty() {
        let functions: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema,
                })
            })
            .collect();
        if let Some(ns) = namespace {
            body["tools"] = json!([{
                "type": "namespace",
                "name": ns,
                "description": "Local HarnessGroup agent tools (files, shell, tasks, MCP).",
                "tools": functions,
            }]);
        } else {
            body["tools"] = Value::Array(functions);
        }
    }
    body
}

/// Chinese explanation for ChatGPT-plan specific failures (aligned with HarnessStudio).
pub fn chatgpt_plan_error_hint(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if lower.contains("subscription_sharing_usage_limit_exceeded") {
        return Some("ChatGPT 套餐额度已用完（或达到该应用的用量上限）。可在 ChatGPT 设置 → 用量 中查看和调整。".to_string());
    }
    if lower.contains("subscription_sharing_user_not_eligible") {
        return Some(
            "当前 ChatGPT 账号或工作区不能把套餐额度用于此应用（需要 Plus 或 Pro）。".to_string(),
        );
    }
    if lower.contains("subscription_sharing_unsupported_capability") {
        let prefix: String = text.chars().take(300).collect();
        return Some(format!(
            "ChatGPT 套餐模式不支持本次请求中的某项参数或工具：{prefix}"
        ));
    }
    if lower.contains("subscription_sharing_route_not_supported") {
        return Some("ChatGPT 套餐模式不支持该接口。".to_string());
    }
    if lower.contains("subscription_sharing_invalid_user") || lower.contains("chatpass_v2_") {
        return Some("ChatGPT 登录凭证未被接受，请在 设置 → 模型 中重新登录 ChatGPT。".to_string());
    }
    if lower.contains("subscription_sharing_usage_unavailable")
        || lower.contains("subscription_sharing_user_unavailable")
    {
        return Some("ChatGPT 暂时无法确认用量，请稍后重试。".to_string());
    }
    None
}

fn build_replayed_assistant_message(
    content: Vec<Value>,
    has_tool_use: bool,
    gpt6_2_plus: bool,
    replay_meta: Option<&ResponsesReplayMeta>,
    local_id: &str,
    start: usize,
) -> Value {
    let mut joined = String::new();
    for part in &content {
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            joined.push_str(t);
        }
    }
    let meta = if !joined.is_empty() {
        replay_meta.and_then(|m| {
            if m.scoped {
                m.messages.get(&format!("{local_id}:{start}"))
            } else {
                m.messages.get(&short_sha256(joined.as_bytes()))
            }
        })
    } else {
        None
    };
    let mut item = json!({
        "type": "message",
        "role": "assistant",
        "content": content,
    });
    if let Some(m) = meta {
        if let Some(ref id) = m.id {
            item["id"] = json!(id);
        }
        if let Some(ref status) = m.status {
            item["status"] = json!(status);
        }
        if let Some(ref phase) = m.phase {
            item["phase"] = json!(phase);
        }
    } else if gpt6_2_plus {
        item["status"] = json!("completed");
        item["phase"] = json!(if has_tool_use { "commentary" } else { "final_answer" });
    }
    item
}

fn is_invalid_encrypted_content_error(err: &LlmError) -> bool {
    let msg = err.to_string().to_lowercase();
    msg.contains("invalid_encrypted_content")
        || msg.contains("encrypted content could not be decrypted")
        || (msg.contains("encrypted content") && msg.contains("could not be verified"))
}

fn strip_reasoning_items_from_responses_body(body: &Value) -> Option<Value> {
    let items = body.get("input").and_then(Value::as_array)?;
    let filtered: Vec<Value> = items
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) != Some("reasoning"))
        .cloned()
        .collect();
    if filtered.len() == items.len() {
        return None;
    }
    let mut next = body.clone();
    next["input"] = Value::Array(filtered);
    Some(next)
}

fn encode_responses_input_with_meta(
    messages: &[ChatMessage],
    tool_namespace: Option<&str>,
    accepts_images: bool,
    gpt6_2_plus: bool,
    replay_meta: Option<&ResponsesReplayMeta>,
) -> Vec<Value> {
    let mut items = Vec::new();
    for msg in messages {
        if msg.role == "assistant" {
            let has_tool_use = msg
                .blocks
                .iter()
                .any(|b| matches!(b.kind, Some(content_block::Kind::ToolUse(_))));
            let mut content = Vec::new();
            let mut start = 0;
            for (index, b) in msg.blocks.iter().enumerate() {
                match &b.kind {
                    Some(content_block::Kind::Reasoning(enc)) if !enc.encrypted_content.is_empty() => {
                        if !content.is_empty() {
                            items.push(build_replayed_assistant_message(
                                std::mem::take(&mut content),
                                has_tool_use,
                                gpt6_2_plus,
                                replay_meta,
                                &msg.id,
                                start,
                            ));
                        }
                        let summaries: Vec<Value> = enc
                            .summary
                            .iter()
                            .map(|s| json!({ "type": "summary_text", "text": s }))
                            .collect();
                        let mut item = json!({
                            "type": "reasoning",
                            "summary": summaries,
                            "encrypted_content": enc.encrypted_content,
                        });
                        if !enc.id.is_empty() {
                            item["id"] = json!(enc.id);
                        }
                        items.push(item);
                    }
                    Some(content_block::Kind::Text(t)) if !t.is_empty() => {
                        if !content.is_empty()
                            && replay_meta.is_some_and(|m| {
                                m.scoped && m.messages.contains_key(&format!("{}:{index}", msg.id))
                            })
                        {
                            items.push(build_replayed_assistant_message(
                                std::mem::take(&mut content),
                                has_tool_use,
                                gpt6_2_plus,
                                replay_meta,
                                &msg.id,
                                start,
                            ));
                        }
                        if content.is_empty() {
                            start = index;
                        }
                        content.push(json!({ "type": "output_text", "text": t }));
                    }
                    Some(content_block::Kind::ToolUse(tu)) => {
                        if !content.is_empty() {
                            items.push(build_replayed_assistant_message(
                                std::mem::take(&mut content),
                                has_tool_use,
                                gpt6_2_plus,
                                replay_meta,
                                &msg.id,
                                start,
                            ));
                        }
                        let mut call = json!({
                            "type": "function_call",
                            "call_id": tu.id,
                            "name": tu.name,
                            "arguments": normalize_tool_json(&tu.input_json),
                        });
                        if let Some(m) = replay_meta.and_then(|rm| {
                            if rm.scoped {
                                rm.calls.get(&format!("{}:{index}", msg.id))
                            } else {
                                rm.calls.get(&tu.id)
                            }
                        }) {
                            if let Some(ref id) = m.id {
                                call["id"] = json!(id);
                            }
                            if let Some(ref status) = m.status {
                                call["status"] = json!(status);
                            }
                        }
                        if let Some(ns) = tool_namespace {
                            call["namespace"] = json!(ns);
                        }
                        items.push(call);
                    }
                    _ => {}
                }
            }
            if !content.is_empty() {
                items.push(build_replayed_assistant_message(
                    content,
                    has_tool_use,
                    gpt6_2_plus,
                    replay_meta,
                    &msg.id,
                    start,
                ));
            }
        } else {
            let mut content = Vec::new();
            for b in &msg.blocks {
                match &b.kind {
                    Some(content_block::Kind::ToolResult(tr)) => {
                        if !content.is_empty() {
                            items.push(json!({
                                "type": "message",
                                "role": "user",
                                "content": std::mem::take(&mut content),
                            }));
                        }
                        items.push(json!({
                            "type": "function_call_output",
                            "call_id": tr.tool_use_id,
                            "output": tr.content,
                        }));
                    }
                    Some(content_block::Kind::Text(t)) => {
                        content.push(json!({ "type": "input_text", "text": t }));
                    }
                    Some(content_block::Kind::Image(img)) => {
                        if !accepts_images {
                            content.push(
                                json!({ "type": "input_text", "text": image_placeholder(img) }),
                            );
                        } else if let Some(url) = encode_image_data_url(img) {
                            content.push(json!({ "type": "input_image", "image_url": url }));
                        }
                    }
                    _ => {}
                }
            }
            if !content.is_empty() {
                items.push(json!({
                    "type": "message",
                    "role": "user",
                    "content": content,
                }));
            }
        }
    }
    items
}

fn encode_anthropic_messages(messages: &[ChatMessage], accepts_images: bool) -> Vec<Value> {
    let mut out: Vec<(String, Vec<Value>)> = Vec::new();
    for msg in messages {
        let role = if msg.role == "assistant" {
            "assistant".to_string()
        } else {
            "user".to_string()
        };
        let mut blocks = Vec::new();
        for b in &msg.blocks {
            match &b.kind {
                Some(content_block::Kind::Text(t)) if !t.is_empty() => {
                    blocks.push(json!({ "type": "text", "text": t }));
                }
                Some(content_block::Kind::ToolUse(tu)) => {
                    let parsed =
                        serde_json::from_str::<Value>(&tu.input_json).unwrap_or_else(|_| json!({}));
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": tu.id,
                        "name": tu.name,
                        "input": parsed,
                    }));
                }
                Some(content_block::Kind::ToolResult(tr)) => {
                    blocks.push(json!({
                        "type": "tool_result",
                        "tool_use_id": tr.tool_use_id,
                        "content": tr.content,
                        "is_error": tr.is_error,
                    }));
                }
                Some(content_block::Kind::Image(img)) if !img.inline_bytes.is_empty() => {
                    if !accepts_images {
                        blocks.push(json!({ "type": "text", "text": image_placeholder(img) }));
                    } else {
                        let mime = if img.mime_type.is_empty() {
                            "image/png"
                        } else {
                            &img.mime_type
                        };
                        let b64 =
                            base64::engine::general_purpose::STANDARD.encode(&img.inline_bytes);
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": mime,
                                "data": b64,
                            }
                        }));
                    }
                }
                _ => {}
            }
        }
        if blocks.is_empty() {
            continue;
        }
        // Coalesce adjacent same-role messages as required by Anthropic Messages API.
        if let Some((last_role, last_blocks)) = out.last_mut() {
            if *last_role == role {
                last_blocks.extend(blocks);
                continue;
            }
        }
        out.push((role, blocks));
    }
    out.into_iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect()
}

fn parse_openai_usage_with_meta(u: &Value) -> (TokenUsage, bool) {
    diagnostics::note_usage_value(u);
    let input = u.get("prompt_tokens").and_then(Value::as_i64).unwrap_or(0);
    let output = u
        .get("completion_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cache_read_opt = u
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .or_else(|| u.get("prompt_cache_hit_tokens"))
        .or_else(|| u.get("cached_tokens"))
        .and_then(Value::as_i64);
    (
        TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: cache_read_opt.unwrap_or(0),
            cache_write_tokens: 0,
        },
        cache_read_opt.is_some(),
    )
}

fn parse_openai_usage(u: &Value) -> TokenUsage {
    parse_openai_usage_with_meta(u).0
}

fn parse_responses_usage_with_meta(u: &Value) -> (TokenUsage, bool) {
    let input = u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0);
    let output = u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
    let details = u.get("input_tokens_details");
    let cache_read_opt = details
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_i64);
    let cache_write_opt = details
        .and_then(|d| d.get("cache_write_tokens"))
        .and_then(Value::as_i64);
    (
        TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: cache_read_opt.unwrap_or(0),
            cache_write_tokens: cache_write_opt.unwrap_or(0),
        },
        cache_read_opt.is_some_and(|n| n >= 0),
    )
}

fn parse_responses_usage(u: &Value) -> TokenUsage {
    parse_responses_usage_with_meta(u).0
}

fn parse_anthropic_usage_with_meta(u: &Value) -> (TokenUsage, bool) {
    diagnostics::note_usage_value(u);
    let cache_read_opt = u.get("cache_read_input_tokens").and_then(Value::as_i64);
    let cache_write_opt = u.get("cache_creation_input_tokens").and_then(Value::as_i64);
    (
        TokenUsage {
            input_tokens: u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0),
            output_tokens: u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0),
            cache_read_tokens: cache_read_opt.unwrap_or(0),
            cache_write_tokens: cache_write_opt.unwrap_or(0),
        },
        cache_read_opt.is_some() || cache_write_opt.is_some(),
    )
}

fn parse_anthropic_usage(u: &Value) -> TokenUsage {
    parse_anthropic_usage_with_meta(u).0
}

fn parse_openai_chat_non_stream<F>(raw: &str, on_delta: &mut F) -> Result<LlmResponse, LlmError>
where
    F: FnMut(LlmStreamDelta),
{
    let v: Value = serde_json::from_str(raw)?;
    let (usage, cache_reported) = v
        .get("usage")
        .map(parse_openai_usage_with_meta)
        .unwrap_or_default();
    let mut blocks = Vec::new();
    let mut stop_reason = "end_turn".to_string();

    if let Some(choice) = v.get("choices").and_then(|c| c.get(0)) {
        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
            stop_reason = match fr {
                "length" | "max_tokens" | "max_output_tokens" => "max_tokens".to_string(),
                "tool_calls" | "function_call" => "tool_use".to_string(),
                other => other.to_string(),
            };
        }
        if let Some(msg) = choice.get("message") {
            if let Some(rc) = msg
                .get("reasoning_content")
                .or_else(|| msg.get("reasoning"))
                .and_then(Value::as_str)
            {
                if !rc.is_empty() {
                    on_delta(LlmStreamDelta::Thinking(rc.to_string()));
                    blocks.push(ContentBlock {
                        kind: Some(content_block::Kind::Thinking(rc.to_string())),
                    });
                }
            }
            if let Some(c) = msg.get("content").and_then(Value::as_str) {
                if !c.is_empty() {
                    on_delta(LlmStreamDelta::Text(c.to_string()));
                    blocks.push(ContentBlock {
                        kind: Some(content_block::Kind::Text(c.to_string())),
                    });
                }
            }
            if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("call_{}", Uuid::new_v4().simple()));
                    let name = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let args_val = tc.get("function").and_then(|f| f.get("arguments"));
                    let args_str = match args_val {
                        Some(Value::String(s)) => normalize_tool_json(s),
                        Some(other) => other.to_string(),
                        None => "{}".to_string(),
                    };
                    if !name.is_empty() {
                        on_delta(LlmStreamDelta::ToolStart {
                            id: id.clone(),
                            name: name.clone(),
                        });
                        on_delta(LlmStreamDelta::ToolInput {
                            id: id.clone(),
                            partial_json: args_str.clone(),
                        });
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::ToolUse(ToolUse {
                                id,
                                name,
                                input_json: args_str,
                            })),
                        });
                        if stop_reason != "max_tokens" {
                            stop_reason = "tool_use".to_string();
                        }
                    }
                }
            }
        }
    }

    Ok(LlmResponse {
        limit_history: Vec::new(),
        blocks,
        stop_reason,
        usage,
        cache_reported,
        response_id: None,
        cache_diagnostics: None,
    })
}

fn parse_responses_completed_object<F>(
    v: &Value,
    emit_deltas: bool,
    on_delta: &mut F,
) -> LlmResponse
where
    F: FnMut(LlmStreamDelta),
{
    diagnostics::note_completed(v);
    let (usage, cache_reported) = v
        .get("usage")
        .map(parse_responses_usage_with_meta)
        .unwrap_or_default();
    let mut blocks = Vec::new();
    let mut stop_reason = "end_turn".to_string();

    if let Some(items) = v.get("output").and_then(Value::as_array) {
        for item in items {
            match item.get("type").and_then(Value::as_str).unwrap_or("") {
                "reasoning" => {
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let summaries: Vec<String> = item
                        .get("summary")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|s| s.get("text").and_then(Value::as_str))
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !summaries.is_empty() {
                        let joined = summaries.join("\n");
                        if emit_deltas {
                            on_delta(LlmStreamDelta::Thinking(joined.clone()));
                        }
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::Thinking(joined)),
                        });
                    }
                    if let Some(enc) = item.get("encrypted_content").and_then(Value::as_str) {
                        if !enc.is_empty() {
                            blocks.push(ContentBlock {
                                kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
                                    id,
                                    summary: summaries,
                                    encrypted_content: enc.to_string(),
                                })),
                            });
                        }
                    }
                }
                "message" => {
                    if let Some(contents) = item.get("content").and_then(Value::as_array) {
                        for c in contents {
                            if let Some(t) = c.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    if emit_deltas {
                                        on_delta(LlmStreamDelta::Text(t.to_string()));
                                    }
                                    blocks.push(ContentBlock {
                                        kind: Some(content_block::Kind::Text(t.to_string())),
                                    });
                                }
                            }
                        }
                    }
                }
                "function_call" => {
                    let call_id = item
                        .get("call_id")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let args = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}");
                    let norm = normalize_tool_json(args);
                    if !name.is_empty() {
                        if emit_deltas {
                            on_delta(LlmStreamDelta::ToolStart {
                                id: call_id.clone(),
                                name: name.clone(),
                            });
                            on_delta(LlmStreamDelta::ToolInput {
                                id: call_id.clone(),
                                partial_json: norm.clone(),
                            });
                        }
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::ToolUse(ToolUse {
                                id: call_id,
                                name,
                                input_json: norm,
                            })),
                        });
                        stop_reason = "tool_use".to_string();
                    }
                }
                _ => {}
            }
        }
    }

    let status = v.get("status").and_then(Value::as_str).unwrap_or("");
    let incomplete_reason = v
        .get("incomplete_details")
        .and_then(|d| d.get("reason"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if status == "incomplete"
        && (incomplete_reason.is_empty()
            || incomplete_reason == "max_output_tokens"
            || incomplete_reason == "max_tokens")
    {
        stop_reason = "max_tokens".to_string();
    }

    let response_id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let mut diag_obj = serde_json::Map::new();
    if let Some(pcd) = v.get("prompt_cache_diagnostics").filter(|x| !x.is_null()) {
        diag_obj.insert("prompt_cache_diagnostics".to_string(), pcd.clone());
    }
    if let Some(it) = v.get("input_transformations").filter(|x| match x {
        Value::Null => false,
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
        _ => true,
    }) {
        diag_obj.insert("input_transformations".to_string(), it.clone());
    }
    let cache_diagnostics = if diag_obj.is_empty() {
        None
    } else {
        serde_json::to_string(&Value::Object(diag_obj)).ok()
    };

    LlmResponse {
        limit_history: Vec::new(),
        blocks,
        stop_reason,
        usage,
        cache_reported,
        response_id,
        cache_diagnostics,
    }
}

fn parse_anthropic_non_stream<F>(raw: &str, on_delta: &mut F) -> Result<LlmResponse, LlmError>
where
    F: FnMut(LlmStreamDelta),
{
    let v: Value = serde_json::from_str(raw)?;
    let (usage, cache_reported) = v
        .get("usage")
        .map(parse_anthropic_usage_with_meta)
        .unwrap_or_default();
    let mut stop_reason = v
        .get("stop_reason")
        .and_then(Value::as_str)
        .unwrap_or("end_turn")
        .to_string();
    let mut blocks = Vec::new();

    if let Some(arr) = v.get("content").and_then(Value::as_array) {
        for cb in arr {
            match cb.get("type").and_then(Value::as_str).unwrap_or("") {
                "thinking" => {
                    if let Some(t) = cb.get("thinking").and_then(Value::as_str) {
                        if !t.is_empty() {
                            on_delta(LlmStreamDelta::Thinking(t.to_string()));
                            blocks.push(ContentBlock {
                                kind: Some(content_block::Kind::Thinking(t.to_string())),
                            });
                        }
                    }
                }
                "text" => {
                    if let Some(t) = cb.get("text").and_then(Value::as_str) {
                        if !t.is_empty() {
                            on_delta(LlmStreamDelta::Text(t.to_string()));
                            blocks.push(ContentBlock {
                                kind: Some(content_block::Kind::Text(t.to_string())),
                            });
                        }
                    }
                }
                "tool_use" => {
                    let id = cb
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let name = cb
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let input_str = cb
                        .get("input")
                        .map(Value::to_string)
                        .unwrap_or_else(|| "{}".to_string());
                    if !name.is_empty() {
                        on_delta(LlmStreamDelta::ToolStart {
                            id: id.clone(),
                            name: name.clone(),
                        });
                        on_delta(LlmStreamDelta::ToolInput {
                            id: id.clone(),
                            partial_json: input_str.clone(),
                        });
                        blocks.push(ContentBlock {
                            kind: Some(content_block::Kind::ToolUse(ToolUse {
                                id,
                                name,
                                input_json: input_str,
                            })),
                        });
                        if stop_reason != "max_tokens" {
                            stop_reason = "tool_use".to_string();
                        }
                    }
                }
                _ => {}
            }
        }
    }

    Ok(LlmResponse {
        limit_history: Vec::new(),
        blocks,
        stop_reason,
        usage,
        cache_reported,
        response_id: None,
        cache_diagnostics: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_three_provider_urls() {
        let mut ep = ModelEndpoint {
            kind: ProviderKind::OpenaiCompatible as i32,
            base_url: "https://api.deepseek.com/v1/".to_string(),
            ..Default::default()
        };
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://api.deepseek.com/v1/chat/completions"
        );

        ep.kind = ProviderKind::OpenaiResponses as i32;
        ep.base_url = "https://api.openai.com".to_string();
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://api.openai.com/v1/responses"
        );

        ep.kind = ProviderKind::Anthropic as i32;
        ep.base_url = "https://api.anthropic.com".to_string();
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
    }

    #[test]
    fn secret_key_redacts_debug() {
        let s = SecretApiKey::new("sk-top-secret");
        assert_eq!(format!("{s:?}"), "SecretApiKey(***)");
    }

    #[test]
    fn chatgpt_resolves_default_responses_url() {
        let ep = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            base_url: String::new(),
            ..Default::default()
        };
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://api.openai.com/v1/responses"
        );
    }

    #[test]
    fn priority_only_applies_to_opted_in_chatgpt_main_turns() {
        let mut ep = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            model: "gpt-5".into(),
            ..Default::default()
        };
        let mut req = request();
        assert!(build_openai_responses_body(&ep, &req)
            .get("service_tier")
            .is_none());
        ep.priority = true;
        let fast = build_openai_responses_body(&ep, &req);
        assert_eq!(fast["service_tier"], "priority");
        assert!(fast.get("reasoning").is_none());
        ep.reasoning_level = "max".into();
        let max = build_openai_responses_body(&ep, &req);
        assert_eq!(max["service_tier"], "priority");
        assert_eq!(max["reasoning"], json!({"effort":"max"}));
        req.is_main_turn = false;
        let summary = build_openai_responses_body(&ep, &req);
        assert!(summary.get("service_tier").is_none());
        assert_eq!(summary["reasoning"], max["reasoning"]);
        req.is_main_turn = true;
        ep.kind = ProviderKind::OpenaiResponses as i32;
        assert!(build_openai_responses_body(&ep, &req)
            .get("service_tier")
            .is_none());
    }

    #[test]
    fn chatgpt_responses_body_omits_restricted_fields_and_namespaces_tools() {
        let ep = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            base_url: "https://api.openai.com/v1".to_string(),
            model: "gpt-5".to_string(),
            max_tokens: 4096,
            temperature: Some(0.5),
            stream: false,
            reasoning_effort: ReasoningEffort::Medium as i32,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "Be concise".to_string(),
            messages: vec![ChatMessage {
                role: "assistant".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::ToolUse(ToolUse {
                        id: "call_1".to_string(),
                        name: "read_file".to_string(),
                        input_json: r#"{"path":"README.md"}"#.to_string(),
                    })),
                }],
                ..Default::default()
            }],
            tools: vec![ToolDefinition {
                name: "read_file".to_string(),
                description: "Read a file".to_string(),
                input_schema: json!({"type": "object"}),
            }],
            prompt_cache_key: None,
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: None,
        };
        let body = build_openai_responses_body(&ep, &req);
        let mut custom = ep.clone();
        custom.reasoning_level = "ultra".into();
        assert_eq!(
            build_openai_responses_body(&custom, &req)["reasoning"]["effort"],
            "max"
        );
        custom.reasoning_level = "Ultra".into();
        assert_eq!(
            build_openai_responses_body(&custom, &req)["reasoning"]["effort"],
            "max"
        );
        assert_eq!(body["stream"], json!(true));
        assert!(body.get("max_output_tokens").is_none());
        assert!(body.get("temperature").is_none());
        assert!(body.get("instructions").is_none());
        assert_eq!(body["reasoning"], json!({"effort": "medium"}));
        assert_eq!(body["tools"][0]["type"], json!("namespace"));
        assert_eq!(body["tools"][0]["name"], json!("harness"));
        assert_eq!(body["tools"][0]["tools"][0]["name"], json!("read_file"));
        assert_eq!(body["input"][0]["role"], json!("developer"));
        assert_eq!(body["input"][0]["content"][0]["text"], json!("Be concise"));
        assert_eq!(body["input"][1]["type"], json!("function_call"));
        assert_eq!(body["input"][1]["namespace"], json!("harness"));
    }

    #[test]
    fn gpt6_2_plus_places_static_system_in_developer_and_volatile_context_in_instructions() {
        assert!(is_gpt6_2_or_later("gpt-6.3-astra"));
        assert!(is_gpt6_2_or_later("gpt-6.2-sol"));
        assert!(is_gpt6_2_or_later("gpt-7"));
        assert!(!is_gpt6_2_or_later("gpt-6.1-sol"));
        assert!(!is_gpt6_2_or_later("gpt-5"));

        let ep_astra = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            model: "gpt-6.3-astra".to_string(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "Static system prompt".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("Fix bug".to_string())),
                }],
                ..Default::default()
            }],
            tools: vec![],
            prompt_cache_key: Some("hg-sess-astra".to_string()),
            runtime_context: Some("<runtime-context>\nround 2\n</runtime-context>".to_string()),
            is_main_turn: true,
            comparison_response_id: None,
        };
        let body = build_openai_responses_body(&ep_astra, &req);
        assert_eq!(body["input"].as_array().unwrap().len(), 2);
        assert_eq!(body["input"][0]["role"], json!("developer"));
        assert_eq!(body["input"][0]["content"][0]["text"], json!("Static system prompt"));
        assert_eq!(body["input"][1]["role"], json!("user"));
        assert_eq!(body["input"][1]["content"][0]["text"], json!("Fix bug"));
        assert_eq!(
            body["instructions"],
            json!("<runtime-context>\nround 2\n</runtime-context>")
        );

        // Earlier Responses model (gpt-5): volatile context goes at tail of input, not instructions.
        let ep_gpt5 = ModelEndpoint {
            kind: ProviderKind::OpenaiResponses as i32,
            model: "gpt-5".to_string(),
            stream: true,
            ..Default::default()
        };
        let body5 = build_openai_responses_body(&ep_gpt5, &req);
        assert!(body5.get("instructions").is_none());
        assert_eq!(body5["input"].as_array().unwrap().len(), 3);
        assert_eq!(body5["input"][0]["role"], json!("developer"));
        assert_eq!(body5["input"][1]["content"][0]["text"], json!("Fix bug"));
        assert_eq!(body5["input"][2]["role"], json!("user"));
        assert_eq!(
            body5["input"][2]["content"][0]["text"],
            json!("<runtime-context>\nround 2\n</runtime-context>")
        );
    }

    fn breakpoint_request(system: &str) -> LlmRequest {
        LlmRequest {
            system: system.to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("Fix bug".to_string())),
                }],
                ..Default::default()
            }],
            tools: vec![],
            prompt_cache_key: Some("hg-sess-bp".to_string()),
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: None,
        }
    }

    fn body_has_prompt_cache_breakpoint(body: &Value) -> bool {
        fn walk(v: &Value) -> bool {
            match v {
                Value::Object(map) => {
                    map.contains_key("prompt_cache_breakpoint") || map.values().any(walk)
                }
                Value::Array(items) => items.iter().any(walk),
                _ => false,
            }
        }
        walk(body)
    }

    #[test]
    fn chatgpt_gpt6_2_plus_never_sends_prompt_cache_breakpoint() {
        // Regression: ChatGPT returned HTTP 400 invalid_parameter
        // "prompt_cache_breakpoint is not supported on this model".
        let req = breakpoint_request("Static system prompt");
        for model in ["gpt-6.2-sol", "gpt-6.2-astra", "gpt-6.3-astra", "gpt-7", "gpt-6-astra"] {
            let ep = ModelEndpoint {
                kind: ProviderKind::Chatgpt as i32,
                model: model.to_string(),
                stream: true,
                ..Default::default()
            };
            let body = build_openai_responses_body(&ep, &req);
            assert!(
                !body_has_prompt_cache_breakpoint(&body),
                "ChatGPT {model} must not send prompt_cache_breakpoint: {body}"
            );
            // The cacheable static developer block itself is kept.
            assert_eq!(body["input"][0]["role"], json!("developer"));
            assert_eq!(body["prompt_cache_key"], json!("hg-sess-bp"));
        }
    }

    #[test]
    fn openai_responses_gpt6_2_plus_keeps_explicit_prompt_cache_breakpoint() {
        let req = breakpoint_request("Static system prompt");
        let ep = ModelEndpoint {
            kind: ProviderKind::OpenaiResponses as i32,
            model: "gpt-6.3-astra".to_string(),
            stream: true,
            ..Default::default()
        };
        let body = build_openai_responses_body(&ep, &req);
        assert_eq!(
            body["input"][0]["content"][0]["prompt_cache_breakpoint"],
            json!({ "mode": "explicit" })
        );
        let mut older = ep.clone();
        older.model = "gpt-5".to_string();
        assert!(!body_has_prompt_cache_breakpoint(&build_openai_responses_body(
            &older, &req
        )));
    }

    #[test]
    fn parse_responses_usage_extracts_cache_read_and_cache_write_tokens() {
        let u = json!({
            "input_tokens": 12000,
            "output_tokens": 450,
            "input_tokens_details": {
                "cached_tokens": 9000,
                "cache_write_tokens": 3000
            }
        });
        let parsed = parse_responses_usage(&u);
        assert_eq!(parsed.input_tokens, 12000);
        assert_eq!(parsed.output_tokens, 450);
        assert_eq!(parsed.cache_read_tokens, 9000);
        assert_eq!(parsed.cache_write_tokens, 3000);
    }

    #[test]
    fn chatgpt_plan_error_hints_match_studio() {
        assert!(
            chatgpt_plan_error_hint("subscription_sharing_usage_limit_exceeded")
                .unwrap()
                .contains("套餐额度已用完")
        );
        assert!(chatgpt_plan_error_hint("chatpass_v2_invalid")
            .unwrap()
            .contains("重新登录 ChatGPT"));
        assert!(chatgpt_plan_error_hint("ordinary error").is_none());
    }

    // ---- provider response parsing (SSE vs JSON) ----

    struct Canned {
        status: &'static str,
        content_type: Option<&'static str>,
        body: String,
    }

    /// Serves one canned HTTP response on a local port and records the request headers.
    async fn serve_once(canned: Canned) -> (String, std::sync::Arc<std::sync::Mutex<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let seen_clone = seen.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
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
                    let headers = &text[..pos];
                    let len = headers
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
            *seen_clone.lock().unwrap() = String::from_utf8_lossy(&buf).to_string();
            let mut resp = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                canned.status,
                canned.body.len()
            );
            if let Some(ct) = canned.content_type {
                resp.push_str(&format!("Content-Type: {ct}\r\n"));
            }
            resp.push_str("\r\n");
            resp.push_str(&canned.body);
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        });
        (format!("http://{addr}"), seen)
    }

    fn endpoint(kind: ProviderKind, base_url: String, stream: bool) -> ModelEndpoint {
        ModelEndpoint {
            kind: kind as i32,
            base_url,
            api_key: "sk-test-key-123".to_string(),
            model: "test-model".to_string(),
            stream,
            ..Default::default()
        }
    }

    fn request() -> LlmRequest {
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
            comparison_response_id: None,
        }
    }

    fn text_of(resp: &LlmResponse) -> String {
        resp.blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Some(content_block::Kind::Text(t)) => Some(t.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    async fn call(ep: &ModelEndpoint) -> (Result<LlmResponse, LlmError>, Vec<LlmStreamDelta>) {
        let client = LlmClient::new();
        let mut deltas = Vec::new();
        let res = client
            .complete_streaming(ep, &request(), &CancellationToken::new(), |d| {
                deltas.push(d)
            })
            .await;
        (res, deltas)
    }

    const RESPONSES_SSE: &str = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hel\"}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"lo\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\ndata: [DONE]\n\n";
    const CHAT_SSE: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    const ANTHROPIC_SSE: &str = "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";

    #[tokio::test]
    async fn streaming_sse_is_parsed_regardless_of_content_type() {
        let cases = [
            (ProviderKind::Chatgpt, RESPONSES_SSE),
            (ProviderKind::OpenaiResponses, RESPONSES_SSE),
            (ProviderKind::OpenaiCompatible, CHAT_SSE),
            (ProviderKind::Anthropic, ANTHROPIC_SSE),
        ];
        for ct in [None, Some("text/plain"), Some("application/json")] {
            for (kind, body) in cases {
                let (base, seen) = serve_once(Canned {
                    status: "200 OK",
                    content_type: ct,
                    body: body.to_string(),
                })
                .await;
                let ep = endpoint(kind, base, true);
                let (res, deltas) = call(&ep).await;
                let res = res.unwrap_or_else(|e| panic!("{kind:?} ct={ct:?}: {e}"));
                assert_eq!(text_of(&res), "Hello", "{kind:?} ct={ct:?}");
                assert!(
                    deltas.iter().any(|d| matches!(d, LlmStreamDelta::Text(_))),
                    "expected streamed text deltas for {kind:?}"
                );
                let req = seen.lock().unwrap().to_lowercase();
                assert!(
                    req.contains("accept: text/event-stream"),
                    "streaming request should send Accept: text/event-stream ({kind:?})"
                );
            }
        }
    }

    #[tokio::test]
    async fn streaming_request_with_plain_json_body_is_decoded_as_json() {
        let cases = [
            (
                ProviderKind::Chatgpt,
                r#"{"output":[{"type":"message","content":[{"type":"output_text","text":"Hello"}]}]}"#,
            ),
            (
                ProviderKind::OpenaiCompatible,
                r#"{"choices":[{"message":{"content":"Hello"},"finish_reason":"stop"}]}"#,
            ),
            (
                ProviderKind::Anthropic,
                r#"{"content":[{"type":"text","text":"Hello"}],"stop_reason":"end_turn"}"#,
            ),
        ];
        for (kind, body) in cases {
            let (base, _) = serve_once(Canned {
                status: "200 OK",
                content_type: Some("application/json"),
                body: body.to_string(),
            })
            .await;
            let ep = endpoint(kind, base, true);
            let (res, _) = call(&ep).await;
            let res = res.unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert_eq!(text_of(&res), "Hello", "{kind:?}");
        }
    }

    #[tokio::test]
    async fn non_streaming_request_with_sse_body_is_parsed_as_sse() {
        let (base, seen) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: CHAT_SSE.to_string(),
        })
        .await;
        let ep = endpoint(ProviderKind::OpenaiCompatible, base, false);
        let (res, _) = call(&ep).await;
        assert_eq!(text_of(&res.unwrap()), "Hello");
        let req = seen.lock().unwrap().to_lowercase();
        assert!(!req.contains("accept: text/event-stream"));
    }

    #[tokio::test]
    async fn non_json_html_and_empty_bodies_report_status_content_type_and_preview() {
        for kind in [
            ProviderKind::Chatgpt,
            ProviderKind::OpenaiCompatible,
            ProviderKind::Anthropic,
        ] {
            let (base, _) = serve_once(Canned {
                status: "200 OK",
                content_type: Some("text/html"),
                body: "<html>\n<body>Bad gateway\nAuthorization: Bearer abc.def-123 sk-secret999</body></html>"
                    .to_string(),
            })
            .await;
            let ep = endpoint(kind, base, true);
            let (res, _) = call(&ep).await;
            let msg = res.unwrap_err().to_string();
            assert!(
                msg.starts_with("invalid JSON response from provider"),
                "{msg}"
            );
            assert!(msg.contains("HTTP 200"), "{msg}");
            assert!(msg.contains("Content-Type: text/html"), "{msg}");
            assert!(msg.contains("<html> <body>Bad gateway"), "{msg}");
            assert!(!msg.contains("abc.def-123"), "bearer token leaked: {msg}");
            assert!(!msg.contains("sk-secret999"), "api key leaked: {msg}");

            let (base, _) = serve_once(Canned {
                status: "200 OK",
                content_type: None,
                body: String::new(),
            })
            .await;
            let ep = endpoint(kind, base, true);
            let (res, _) = call(&ep).await;
            let msg = res.unwrap_err().to_string();
            assert!(msg.contains("HTTP 200"), "{msg}");
            assert!(msg.contains("Content-Type: <missing>"), "{msg}");
            assert!(msg.contains("body preview: <empty>"), "{msg}");
        }
    }

    #[test]
    fn body_preview_collapses_whitespace_redacts_and_truncates() {
        let p = sanitize_body_preview("a\n\nb  Bearer tok123 and sk-abcdef_9");
        assert_eq!(p, "a b Bearer *** and sk-***");
        let long = "x".repeat(500);
        let p = sanitize_body_preview(&long);
        assert_eq!(p.chars().count(), 201);
        assert!(p.ends_with('…'));
    }

    #[test]
    fn responses_body_includes_prompt_cache_key() {
        let ep = ModelEndpoint {
            kind: ProviderKind::OpenaiResponses as i32,
            model: "gpt-5".to_string(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "sys".to_string(),
            messages: vec![],
            tools: vec![],
            prompt_cache_key: Some("hg-sess-123".to_string()),
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: Some("resp_prev_123".to_string()),
        };
        let body_diag = build_openai_responses_body(&ep, &req);
        assert_eq!(
            body_diag["prompt_cache_options"]["comparison_response_id"],
            "resp_prev_123"
        );
        let body = build_openai_responses_body(&ep, &req);
        assert_eq!(body["prompt_cache_key"], "hg-sess-123");
    }

    #[test]
    fn anthropic_body_sets_ephemeral_cache_control() {
        let ep = ModelEndpoint {
            kind: ProviderKind::Anthropic as i32,
            model: "claude-sonnet-4-5".to_string(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "You are helpful.".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("hello".to_string())),
                }],
                ..Default::default()
            }],
            tools: vec![ToolDefinition {
                name: "read_file".to_string(),
                description: "Read a file".to_string(),
                input_schema: json!({"type": "object"}),
            }],
            prompt_cache_key: None,
            runtime_context: None,
            is_main_turn: true,
            comparison_response_id: None,
        };
        let body = build_anthropic_body(&ep, &req);
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["tools"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(
            body["messages"][0]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
    }

    // ---- Streaming error / empty / truncated stream handling ----

    async fn responses_call(body: &str) -> Result<LlmResponse, LlmError> {
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: body.to_string(),
        })
        .await;
        let ep = endpoint(ProviderKind::Chatgpt, url, true);
        call(&ep).await.0
    }

    fn err_text(res: Result<LlmResponse, LlmError>) -> String {
        match res {
            Ok(r) => panic!("expected error, got Ok with {} blocks", r.blocks.len()),
            Err(e) => e.to_string(),
        }
    }

    #[tokio::test]
    async fn priority_rejection_hint_requires_an_opted_in_request_and_a_tier_error() {
        let tier =
            json!({"param":"service_tier", "code":"unsupported_value", "message":"Invalid value"});
        let failed = json!({"type":"response.failed", "response":{"error":tier}});
        let other =
            json!({"type":"error", "error":{"code":"invalid_prompt", "message":"Bad prompt"}});
        for (status, error, enabled, expect_hint) in [
            ("400 Bad Request", json!({"error":tier}), true, true),
            ("200 OK", failed.clone(), true, true),
            ("200 OK", failed, false, false),
            ("200 OK", other, true, false),
        ] {
            let stream = status == "200 OK";
            let (url, _) = serve_once(Canned {
                status,
                content_type: Some(if stream {
                    "text/event-stream"
                } else {
                    "application/json"
                }),
                body: if stream {
                    format!("data: {error}\n\n")
                } else {
                    error.to_string()
                },
            })
            .await;
            let mut ep = endpoint(ProviderKind::Chatgpt, url, true);
            ep.priority = enabled;
            let err = call(&ep).await.0.unwrap_err();
            assert!(!err.is_retryable(), "{err}");
            assert_eq!(
                err.to_string().contains("关闭 Priority"),
                expect_hint,
                "{err}"
            );
        }
    }

    #[tokio::test]
    async fn responses_failed_event_returns_error_with_message() {
        let body = "event: response.created\ndata: {\"type\":\"response.created\"}\n\nevent: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"code\":\"invalid_prompt\",\"message\":\"Bad prompt\"}}}\n\n";
        let err = responses_call(body).await;
        let retryable = matches!(
            &err,
            Err(LlmError::StreamFailure {
                retryable: false,
                ..
            })
        );
        let msg = err_text(err);
        assert!(msg.contains("Bad prompt"), "{msg}");
        assert!(msg.contains("invalid_prompt"), "{msg}");
        assert!(msg.contains("response.failed"), "{msg}");
        assert!(
            retryable,
            "non-transient failure should not be retryable: {msg}"
        );
    }

    #[tokio::test]
    async fn responses_failed_server_error_is_retryable() {
        let body = "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"server_error\",\"message\":\"The server had an error\"}}}\n\n";
        let err = responses_call(body).await;
        assert!(matches!(
            &err,
            Err(LlmError::StreamFailure {
                retryable: true,
                ..
            })
        ));
        assert!(err_text(err).contains("server had an error"));
    }

    #[tokio::test]
    async fn responses_invalid_prompt_with_try_again_phrase_is_not_retryable() {
        let body = "event: error\ndata: {\"type\":\"error\",\"error\":{\"code\":\"invalid_prompt\",\"message\":\"Invalid prompt: your prompt was flagged as potentially violating our usage policy. Please try again with a different prompt: https://platform.openai.com/docs/guides/reasoning#advice-on-prompting\"}}\n\n";
        let err = responses_call(body).await;
        assert!(
            matches!(
                &err,
                Err(LlmError::StreamFailure {
                    retryable: false,
                    ..
                })
            ),
            "invalid_prompt must never be retried even when message contains 'try again': {err:?}"
        );
    }

    #[tokio::test]
    async fn responses_error_event_returns_error_with_message() {
        let body = "event: error\ndata: {\"type\":\"error\",\"code\":\"rate_limit_exceeded\",\"message\":\"Rate limit reached\"}\n\n";
        let err = responses_call(body).await;
        assert!(matches!(
            &err,
            Err(LlmError::StreamFailure {
                retryable: true,
                ..
            })
        ));
        let msg = err_text(err);
        assert!(msg.contains("Rate limit reached"), "{msg}");
        assert!(msg.contains("rate_limit_exceeded"), "{msg}");
    }

    #[tokio::test]
    async fn responses_incomplete_with_output_is_surfaced_as_max_tokens() {
        let body = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\nevent: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"output\":[{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"partial\"}]}],\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n\n";
        let resp = responses_call(body)
            .await
            .expect("incomplete with output should succeed");
        assert_eq!(text_of(&resp), "partial");
        assert_eq!(resp.stop_reason, "max_tokens");
    }

    #[tokio::test]
    async fn responses_incomplete_without_output_returns_error_with_reason() {
        let body = "event: response.created\ndata: {\"type\":\"response.created\"}\n\nevent: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"content_filter\"},\"output\":[],\"usage\":{}}}\n\n";
        let msg = err_text(responses_call(body).await);
        assert!(msg.contains("incomplete"), "{msg}");
        assert!(msg.contains("content_filter"), "{msg}");
    }

    #[tokio::test]
    async fn responses_stream_ending_without_completed_and_empty_returns_error() {
        // The observed failure: blank stream, no deltas, usage {}, no response.completed.
        let body = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"usage\":{}}}\n\nevent: response.in_progress\ndata: {\"type\":\"response.in_progress\"}\n\n";
        let msg = err_text(responses_call(body).await);
        assert!(msg.contains("without response.completed"), "{msg}");
        assert!(msg.contains("HTTP 200"), "{msg}");
        assert!(msg.contains("text/event-stream"), "{msg}");
        assert!(msg.contains("response.created"), "{msg}");
    }

    #[tokio::test]
    async fn responses_completely_empty_stream_returns_error() {
        let msg = err_text(responses_call("").await);
        assert!(msg.contains("empty") || msg.contains("without"), "{msg}");
    }

    #[tokio::test]
    async fn responses_completed_with_empty_output_returns_error() {
        let body = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[],\"usage\":{}}}\n\n";
        let msg = err_text(responses_call(body).await);
        assert!(msg.contains("without any text or tool call"), "{msg}");
    }

    #[tokio::test]
    async fn responses_stream_without_completed_rejects_text() {
        let body = RESPONSES_SSE
            .split("data: {\"type\":\"response.completed")
            .next()
            .unwrap();
        assert!(responses_call(body).await.unwrap_err().is_retryable());
    }

    #[tokio::test]
    async fn responses_json_failed_status_returns_error() {
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("application/json"),
            body: r#"{"status":"failed","error":{"code":"server_error","message":"boom"},"output":[]}"#.to_string(),
        })
        .await;
        let ep = endpoint(ProviderKind::OpenaiResponses, url, false);
        let msg = err_text(call(&ep).await.0);
        assert!(msg.contains("boom"), "{msg}");
    }

    #[tokio::test]
    async fn chat_stream_error_object_and_empty_stream_return_errors() {
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: "data: {\"error\":{\"message\":\"upstream exploded\",\"code\":\"server_error\"}}\n\n".to_string(),
        })
        .await;
        let msg = err_text(
            call(&endpoint(ProviderKind::OpenaiCompatible, url, true))
                .await
                .0,
        );
        assert!(msg.contains("upstream exploded"), "{msg}");

        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: "data: {\"choices\":[{\"delta\":{}}]}\n\n".to_string(),
        })
        .await;
        let msg = err_text(
            call(&endpoint(ProviderKind::OpenaiCompatible, url, true))
                .await
                .0,
        );
        assert!(msg.contains("no text or tool call"), "{msg}");
    }

    #[tokio::test]
    async fn anthropic_stream_error_event_and_empty_stream_return_errors() {
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n".to_string(),
        })
        .await;
        let err = call(&endpoint(ProviderKind::Anthropic, url, true)).await.0;
        assert!(matches!(
            &err,
            Err(LlmError::StreamFailure {
                retryable: true,
                ..
            })
        ));
        assert!(err_text(err).contains("Overloaded"));

        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{}}}\n\n".to_string(),
        })
        .await;
        let msg = err_text(call(&endpoint(ProviderKind::Anthropic, url, true)).await.0);
        assert!(msg.contains("no text or tool call"), "{msg}");
    }

    #[tokio::test]
    async fn stream_failure_preview_redacts_secrets() {
        let body = "event: error\ndata: {\"type\":\"error\",\"message\":\"bad key sk-abcdef123456 and Bearer tok-xyz\"}\n\n";
        let msg = err_text(responses_call(body).await);
        assert!(!msg.contains("sk-abcdef123456"), "{msg}");
        assert!(!msg.contains("tok-xyz"), "{msg}");
    }

    #[tokio::test]
    async fn streamed_tools_require_protocol_and_item_completion() {
        let cases = [
            (
                ProviderKind::OpenaiCompatible,
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"x","function":{"name":"write_file","arguments":"{}"}}]}}]}),
                None,
                json!({"choices":[{"finish_reason":"tool_calls","delta":{}}]}),
            ),
            (
                ProviderKind::Anthropic,
                json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"x","name":"write_file","input":{}}}),
                Some(json!({"type":"content_block_stop","index":0})),
                json!({"type":"message_stop"}),
            ),
            (
                ProviderKind::Gemini,
                json!({"event_type":"step.start","index":0,"step":{"type":"function_call","id":"x","name":"write_file","arguments":{}}}),
                Some(json!({"event_type":"step.stop","index":0})),
                json!({"event_type":"interaction.completed","interaction":{"status":"requires_action"}}),
            ),
        ];
        for (kind, start, close, end) in cases {
            for (item, terminal) in [(true, false), (false, true), (true, true)] {
                if !item && close.is_none() {
                    continue;
                }
                let mut body = format!("data: {start}\n\n");
                if let (true, Some(ev)) = (item, &close) {
                    body.push_str(&format!("data: {ev}\n\n"));
                }
                if kind == ProviderKind::Anthropic {
                    body.push_str("data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n");
                }
                if terminal {
                    body.push_str(&format!("data: {end}\n\n"));
                }
                body.push_str("data: [DONE]\n\n");
                let (url, _) = serve_once(Canned {
                    status: "200 OK",
                    content_type: Some("text/event-stream"),
                    body,
                })
                .await;
                let res = call(&endpoint(kind, url, true)).await.0;
                if terminal && item {
                    let resp = res.unwrap();
                    assert_eq!(
                        resp.blocks
                            .iter()
                            .filter(|b| matches!(b.kind, Some(content_block::Kind::ToolUse(_))))
                            .count(),
                        1
                    );
                } else {
                    assert!(res.unwrap_err().is_retryable(), "{kind:?}");
                }
            }
        }
    }

    #[tokio::test]
    async fn explicit_length_stop_keeps_closed_calls_out_of_execution() {
        let chunk = json!({"choices":[{"finish_reason":"length","delta":{"tool_calls":[{
            "index":0,"id":"limited","function":{"name":"write_file","arguments":"{}"}
        }]}}]});
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: format!("data: {chunk}\n\n"),
        }).await;
        let r = call(&endpoint(ProviderKind::OpenaiCompatible, url, true)).await.0.unwrap();
        assert!(r.is_max_tokens_stop());
        assert!(r.blocks.is_empty());
        assert!(!response_is_empty(&r));
        assert_eq!(r.limit_history.len(), 1);
    }

    #[tokio::test]
    async fn truncated_stream_tools_fail_closed_and_plain_json_preserves_stop() {
        // 1. OpenAI Chat SSE: partial tool_calls + finish_reason="length"
        let chat_sse = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\"\"}}]},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n";
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: chat_sse.to_string(),
        })
        .await;
        assert!(call(&endpoint(ProviderKind::OpenaiCompatible, url, true))
            .await
            .0
            .unwrap_err()
            .is_retryable());

        // 2. OpenAI Chat non-streaming JSON: finish_reason="length" with tool_calls
        let chat_json = r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","tool_calls":[{"id":"call_2","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"b.txt\""}}]}}],"usage":{"prompt_tokens":5,"completion_tokens":10}}"#;
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("application/json"),
            body: chat_json.to_string(),
        })
        .await;
        let resp = call(&endpoint(ProviderKind::OpenaiCompatible, url, false))
            .await
            .0
            .expect("chat json truncated tool call");
        assert!(resp.is_max_tokens_stop(), "got {}", resp.stop_reason);

        // 3. OpenAI Responses SSE: response.incomplete with max_output_tokens + function_call
        let responses_sse = "event: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"output\":[{\"type\":\"function_call\",\"call_id\":\"call_3\",\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\"}],\"usage\":{\"input_tokens\":8,\"output_tokens\":16}}}\n\n";
        assert!(responses_call(responses_sse)
            .await
            .unwrap_err()
            .is_retryable());

        // 4. Anthropic SSE: tool_use block + message_delta stop_reason="max_tokens"
        let anth_sse = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":9,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"write_file\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"c\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":20}}\n\n";
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("text/event-stream"),
            body: anth_sse.to_string(),
        })
        .await;
        assert!(call(&endpoint(ProviderKind::Anthropic, url, true))
            .await
            .0
            .unwrap_err()
            .is_retryable());

        // 5. Anthropic non-streaming JSON: stop_reason="max_tokens" with tool_use
        let anth_json = r#"{"content":[{"type":"tool_use","id":"toolu_2","name":"write_file","input":{}}],"stop_reason":"max_tokens","usage":{"input_tokens":4,"output_tokens":10}}"#;
        let (url, _) = serve_once(Canned {
            status: "200 OK",
            content_type: Some("application/json"),
            body: anth_json.to_string(),
        })
        .await;
        let resp = call(&endpoint(ProviderKind::Anthropic, url, false))
            .await
            .0
            .expect("anthropic json truncated tool call");
        assert!(resp.is_max_tokens_stop(), "got {}", resp.stop_reason);
    }

    #[test]
    fn leaked_tool_markup_detector_ignores_code_regions_and_catches_raw_tags() {
        let tools = vec![
            "read_file".to_string(),
            "write_file".to_string(),
            "bash".to_string(),
        ];
        assert!(detect_leaked_tool_markup_with_tools(
            "<tool_call>{\"name\":\"bash\"}</tool_call>",
            &tools
        ));
        assert!(detect_leaked_tool_markup_with_tools(
            "Let me run:\n<function=bash>\n<parameter=command>ls</parameter>",
            &tools
        ));
        assert!(detect_leaked_tool_markup_with_tools(
            "<｜DSML｜function_calls><｜DSML｜invoke name=\"bash\">",
            &tools
        ));
        assert!(detect_leaked_tool_markup_with_tools(
            "<antml:function_calls><antml:invoke name=\"read_file\">",
            &tools
        ));
        assert!(detect_leaked_tool_markup_with_tools(
            "<read_file>\n<path>src/lib.rs</path>\n</read_file>",
            &tools
        ));

        // Fenced code blocks and inline backticks must NOT false-positive.
        let doc_explanation = "Here is how XML tool tags look:\n```xml\n<tool_call>{\"name\":\"bash\"}</tool_call>\n<function=bash>\n```\nAnd inline `<tool_call>` or `<｜DSML｜function_calls>` or\n~~~xml\n<antml:invoke name=\"bash\">\n~~~\nare ignored.";
        assert!(!detect_leaked_tool_markup_with_tools(
            doc_explanation,
            &tools
        ));

        // Thinking-only response vs leaked markup inside thinking block.
        let thinking_only = LlmResponse {
            limit_history: Vec::new(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Thinking(
                    "I should inspect Cargo.toml next.".to_string(),
                )),
            }],
            stop_reason: "end_turn".to_string(),
            usage: TokenUsage::default(),
            cache_reported: false,
            response_id: None,
            cache_diagnostics: None,
        };
        assert!(response_is_thinking_only(&thinking_only));
        assert!(!response_contains_leaked_tool_markup(
            &thinking_only,
            &tools
        ));

        let thinking_leaked = LlmResponse {
            limit_history: Vec::new(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Thinking(
                    "<tool_call>{\"name\":\"read_file\"}</tool_call>".to_string(),
                )),
            }],
            stop_reason: "end_turn".to_string(),
            usage: TokenUsage::default(),
            cache_reported: false,
            response_id: None,
            cache_diagnostics: None,
        };
        assert!(response_contains_leaked_tool_markup(
            &thinking_leaked,
            &tools
        ));
    }

    #[test]
    fn context_exceeded_error_classification() {
        assert!(make_status_err(413, "Payload Too Large".into()).is_context_exceeded());
        assert!(!make_status_err(400, "tool name too long".into()).is_context_exceeded());
        assert!(LlmError::ApiStatus {retry_after:None,
            status: 400,
            body: r#"{"error":{"code":"context_length_exceeded","message":"This model's maximum context length is 128000 tokens."}}"#.to_string(),
            context_exceeded: false,
        }
        .is_context_exceeded());
        assert!(LlmError::ApiStatus {retry_after:None,
            status: 400,
            body: r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 215000 tokens > 200000 maximum"}}"#.to_string(),
            context_exceeded: false,
        }
        .is_context_exceeded());
        assert!(LlmError::ApiStatus {
            retry_after: None,
            status: 413,
            body: "Payload Too Large".to_string(),
            context_exceeded: true,
        }
        .is_context_exceeded());
        assert!(LlmError::StreamFailure {
            message: "OpenAI Responses stream failed: context_length_exceeded".to_string(),
            status: 200,
            content_type: "text/event-stream".to_string(),
            events: "response.failed".to_string(),
            preview: String::new(),
            retryable: false,
            usage: Box::default(),
        }
        .is_context_exceeded());

        assert!(!LlmError::ApiStatus {
            retry_after: None,
            status: 400,
            body: r#"{"error":{"message":"invalid temperature value"}}"#.to_string(),
            context_exceeded: false,
        }
        .is_context_exceeded());
        assert!(!LlmError::ApiStatus {
            retry_after: None,
            status: 401,
            body: "Invalid API key".to_string(),
            context_exceeded: false,
        }
        .is_context_exceeded());
    }

    #[test]
    fn responses_prefix_fingerprint_keeps_tools_and_system_stable_across_turns() {
        let ep = ModelEndpoint {
            kind: ProviderKind::Chatgpt as i32,
            model: "gpt-6.3-astra".to_string(),
            stream: true,
            ..Default::default()
        };
        let tools = vec![ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        }];
        let req_turn1 = LlmRequest {
            system: "Static system prompt".to_string(),
            runtime_context: Some("Round 1 runtime state".to_string()),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("hello".to_string())),
                }],
                ..Default::default()
            }],
            tools: tools.clone(),
            prompt_cache_key: Some("sess-123".to_string()),
            is_main_turn: true,
            comparison_response_id: None,
        };
        let mut req_turn2 = req_turn1.clone();
        req_turn2.runtime_context = Some("Round 2 updated todos".to_string());
        req_turn2.messages.push(ChatMessage {
            role: "assistant".to_string(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Text("hi".to_string())),
            }],
            ..Default::default()
        });
        let fp1 = responses_prefix_fingerprint(&build_openai_responses_body(&ep, &req_turn1));
        let fp2 = responses_prefix_fingerprint(&build_openai_responses_body(&ep, &req_turn2));
        assert_eq!(fp1.tools_hash, fp2.tools_hash);
        assert_eq!(fp1.system_hash, fp2.system_hash);
        assert_ne!(fp1.instructions_hash, fp2.instructions_hash);
        assert_eq!(fp1.cache_key, "sess-123");
        assert_eq!(fp2.input_items, fp1.input_items + 1);
    }

    #[test]
    fn parse_responses_completed_extracts_id_and_cache_diagnostics() {
        let payload = json!({
            "id": "resp_diag_42",
            "status": "completed",
            "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "ok"}]}
            ],
            "usage": {
                "input_tokens": 2000,
                "output_tokens": 10,
                "input_tokens_details": {"cached_tokens": 1024}
            },
            "prompt_cache_diagnostics": {"status": "partial_hit"},
            "input_transformations": [{"type": "reasoning_dropped", "reason": "prefix_mismatch"}]
        });
        let resp = parse_responses_completed_object(&payload, false, &mut |_| {});
        assert_eq!(resp.response_id.as_deref(), Some("resp_diag_42"));
        let diag = resp.cache_diagnostics.as_deref().unwrap_or("");
        assert!(diag.contains("partial_hit"), "{diag}");
        assert!(diag.contains("prefix_mismatch"), "{diag}");
    }

    #[test]
    fn encode_responses_input_preserves_text_before_reasoning_order() {
        let msgs = vec![ChatMessage {
            role: "assistant".to_string(),
            blocks: vec![
                ContentBlock {
                    kind: Some(content_block::Kind::Text("first".to_string())),
                },
                ContentBlock {
                    kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
                        id: "rs_1".to_string(),
                        summary: vec![],
                        encrypted_content: "enc_blob".to_string(),
                    })),
                },
                ContentBlock {
                    kind: Some(content_block::Kind::Text("second".to_string())),
                },
            ],
            ..Default::default()
        }];
        let items = encode_responses_input_with_meta(&msgs, None, true, false, None);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["type"], "message");
        assert_eq!(items[0]["content"][0]["text"], "first");
        assert_eq!(items[1]["type"], "reasoning");
        assert_eq!(items[1]["id"], "rs_1");
        assert_eq!(items[2]["type"], "message");
        assert_eq!(items[2]["content"][0]["text"], "second");
    }

    #[test]
    fn encode_responses_input_replays_phase_id_and_status() {
        let mut meta = ResponsesReplayMeta::default();
        meta.record_from_completed(
            &json!({
                "output": [
                    {
                        "type": "message",
                        "id": "msg_abc",
                        "phase": "commentary",
                        "status": "completed",
                        "content": [{ "type": "output_text", "text": "Checking files..." }]
                    },
                    {
                        "type": "function_call",
                        "id": "fc_123",
                        "call_id": "call_1",
                        "name": "grep",
                        "arguments": "{\"pattern\":\"foo\"}",
                        "status": "completed"
                    }
                ]
            }),
            "",
        );
        let msgs = vec![
            ChatMessage {
                role: "assistant".to_string(),
                blocks: vec![
                    ContentBlock {
                        kind: Some(content_block::Kind::Text("Checking files...".to_string())),
                    },
                    ContentBlock {
                        kind: Some(content_block::Kind::ToolUse(ToolUse {
                            id: "call_1".to_string(),
                            name: "grep".to_string(),
                            input_json: "{\"pattern\":\"foo\"}".to_string(),
                        })),
                    },
                ],
                ..Default::default()
            },
            ChatMessage {
                role: "assistant".to_string(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("All done.".to_string())),
                }],
                ..Default::default()
            },
        ];
        let items = encode_responses_input_with_meta(&msgs, None, true, true, Some(&meta));
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["type"], "message");
        assert_eq!(items[0]["id"], "msg_abc");
        assert_eq!(items[0]["phase"], "commentary");
        assert_eq!(items[0]["status"], "completed");
        assert_eq!(items[1]["type"], "function_call");
        assert_eq!(items[1]["id"], "fc_123");
        assert_eq!(items[1]["status"], "completed");
        assert_eq!(items[2]["type"], "message");
        assert_eq!(items[2]["phase"], "final_answer");
        assert_eq!(items[2]["status"], "completed");
    }

    #[tokio::test]
    async fn responses_captures_and_echoes_codex_turn_state_header() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen_clone = seen_requests.clone();
        tokio::spawn(async move {
            for turn in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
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
                        let headers = &text[..pos];
                        let len = headers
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
                seen_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                let body = r#"{"output":[{"type":"message","content":[{"type":"output_text","text":"ok"}]}]}"#;
                let turn_header = if turn == 0 {
                    "x-codex-turn-state: ts-sticky-1\r\n"
                } else {
                    ""
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{turn_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let client = LlmClient::new();
        let ep = endpoint(ProviderKind::Chatgpt, format!("http://{addr}"), false);
        let mut req = request();
        req.prompt_cache_key = Some("hg-sticky-sess".to_string());

        let _ = client
            .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        let _ = client
            .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
            .await
            .unwrap();

        let reqs = seen_requests.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(!reqs[0].to_ascii_lowercase().contains("x-codex-turn-state"));
        assert!(
            reqs[1]
                .to_ascii_lowercase()
                .contains("x-codex-turn-state: ts-sticky-1"),
            "second request missing sticky header: {}",
            reqs[1]
        );
    }

    #[test]
    fn gemini_resolves_interactions_url() {
        let mut ep = ModelEndpoint {
            kind: ProviderKind::Gemini as i32,
            base_url: String::new(),
            ..Default::default()
        };
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );

        ep.base_url = "https://generativelanguage.googleapis.com".to_string();
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );

        ep.base_url = "https://generativelanguage.googleapis.com/v1beta/interactions/".to_string();
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );

        ep.base_url = "https://generativelanguage.googleapis.com/v1beta/chat/completions".to_string();
        assert_eq!(
            resolve_endpoint_url(&ep).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/interactions"
        );
    }

    #[test]
    fn gemini_request_body_encodes_steps_thoughts_tools_images_and_cache_prefix() {
        use harness_proto::harness::v1::ToolResult;
        let ep = ModelEndpoint {
            kind: ProviderKind::Gemini as i32,
            model: "gemini-2.5-pro".to_string(),
            max_tokens: 4096,
            temperature: Some(0.2),
            reasoning_level: "ultra".to_string(),
            stream: true,
            ..Default::default()
        };
        let req = LlmRequest {
            system: "Static system prompt.".to_string(),
            runtime_context: Some("Current time: 2026-12-24".to_string()),
            messages: vec![
                ChatMessage {
                    role: "user".to_string(),
                    blocks: vec![
                        ContentBlock {
                            kind: Some(content_block::Kind::Text("Check image".to_string())),
                        },
                        ContentBlock {
                            kind: Some(content_block::Kind::Image(ImageRef {
                                mime_type: "image/png".to_string(),
                                inline_bytes: vec![1, 2, 3],
                                ..Default::default()
                            })),
                        },
                    ],
                    ..Default::default()
                },
                ChatMessage {
                    role: "assistant".to_string(),
                    blocks: vec![
                        ContentBlock {
                            kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
                                id: String::new(),
                                summary: vec!["Checking weather".to_string()],
                                encrypted_content: "sig_abc123".to_string(),
                            })),
                        },
                        ContentBlock {
                            kind: Some(content_block::Kind::ToolUse(ToolUse {
                                id: "call_1".to_string(),
                                name: "get_weather".to_string(),
                                input_json: r#"{"city":"SF"}"#.to_string(),
                            })),
                        },
                    ],
                    ..Default::default()
                },
                ChatMessage {
                    role: "user".to_string(),
                    blocks: vec![ContentBlock {
                        kind: Some(content_block::Kind::ToolResult(ToolResult {
                            tool_use_id: "call_1".to_string(),
                            content: "Sunny 20C".to_string(),
                            is_error: false,
                            images: Vec::new(),
                        })),
                    }],
                    ..Default::default()
                },
            ],
            tools: vec![ToolDefinition {
                name: "get_weather".to_string(),
                description: "Fetch weather".to_string(),
                input_schema: json!({"type": "object", "properties": {"city": {"type": "string"}}}),
            }],
            prompt_cache_key: None,
            comparison_response_id: None,
            is_main_turn: true,
        };
        let body = build_gemini_interactions_body(&ep, &req);
        assert_eq!(body["model"], "gemini-2.5-pro");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["system_instruction"], "Static system prompt.");
        assert_eq!(body["generation_config"]["max_output_tokens"], 4096);
        assert_eq!(body["generation_config"]["thinking_level"], "xhigh");
        assert_eq!(body["generation_config"]["thinking_summaries"], "auto");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["name"], "get_weather");

        let steps = body["input"].as_array().unwrap();
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0]["type"], "user_input");
        assert_eq!(steps[0]["content"][1]["type"], "image");
        assert_eq!(steps[0]["content"][1]["mime_type"], "image/png");
        assert_eq!(steps[1]["type"], "thought");
        assert_eq!(steps[1]["signature"], "sig_abc123");
        assert_eq!(steps[2]["type"], "function_call");
        assert_eq!(steps[2]["arguments"]["city"], "SF");
        assert_eq!(steps[3]["type"], "function_result");
        assert_eq!(steps[3]["name"], "get_weather");
        assert_eq!(steps[3]["call_id"], "call_1");
        assert_eq!(steps[4]["type"], "user_input");
        assert_eq!(steps[4]["content"][0]["text"], "Current time: 2026-12-24");
    }

    #[tokio::test]
    async fn gemini_streaming_and_non_streaming_parse_steps_and_usage() {
        let sse_body = concat!(
            "event: interaction.created\n",
            "data: {\"event_type\":\"interaction.created\",\"interaction\":{\"id\":\"int_stream_1\",\"status\":\"in_progress\"}}\n\n",
            "event: step.start\n",
            "data: {\"event_type\":\"step.start\",\"index\":0,\"step\":{\"type\":\"thought\",\"summary\":[{\"type\":\"text\",\"text\":\"Plan \"}]}}\n\n",
            "event: step.delta\n",
            "data: {\"event_type\":\"step.delta\",\"index\":0,\"delta\":{\"type\":\"thought_summary\",\"content\":{\"type\":\"text\",\"text\":\"step\"}}}\n\n",
            "event: step.delta\n",
            "data: {\"event_type\":\"step.delta\",\"index\":0,\"delta\":{\"type\":\"thought_signature\",\"signature\":\"sig_xyz\"}}\n\n",
            "event: step.start\n",
            "data: {\"event_type\":\"step.start\",\"index\":1,\"step\":{\"type\":\"model_output\",\"content\":[{\"type\":\"text\",\"text\":\"Hel\"}]}}\n\n",
            "event: step.delta\n",
            "data: {\"event_type\":\"step.delta\",\"index\":1,\"delta\":{\"type\":\"text\",\"text\":\"lo\"}}\n\n",
            "event: step.start\n",
            "data: {\"event_type\":\"step.start\",\"index\":2,\"step\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"name\":\"lookup\"}}\n\n",
            "event: step.delta\n",
            "data: {\"event_type\":\"step.delta\",\"index\":2,\"delta\":{\"type\":\"arguments_delta\",\"arguments\":\"{\\\"q\\\":\\\"rust\\\"}\"}}\n\n",
            "data: {\"event_type\":\"step.stop\",\"index\":2}\n\n",
            "event: interaction.completed\n",
            "data: {\"event_type\":\"interaction.completed\",\"interaction\":{\"id\":\"int_stream_1\",\"status\":\"requires_action\",\"usage\":{\"total_input_tokens\":500,\"total_output_tokens\":40,\"total_thought_tokens\":60,\"total_cached_tokens\":350}}}\n\n",
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_headers = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let seen_clone = seen_headers.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = tokio::io::AsyncReadExt::read(&mut socket, &mut buf)
                .await
                .unwrap();
            *seen_clone.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse_body.len(),
                sse_body
            );
            tokio::io::AsyncWriteExt::write_all(&mut socket, resp.as_bytes())
                .await
                .unwrap();
            let _ = tokio::io::AsyncWriteExt::shutdown(&mut socket).await;
        });

        let client = LlmClient::new();
        let mut ep = endpoint(ProviderKind::Gemini, format!("http://{addr}"), true);
        ep.api_key = "gem-key".to_string();
        let mut req = request();
        req.messages = vec![ChatMessage {
            role: "user".to_string(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Text("hi".to_string())),
            }],
            ..Default::default()
        }];
        let mut deltas = Vec::new();
        let resp = client
            .complete_streaming(&ep, &req, &CancellationToken::new(), |d| deltas.push(d))
            .await
            .unwrap();

        let raw_req = seen_headers.lock().unwrap().to_ascii_lowercase();
        assert!(raw_req.contains("post /interactions "), "req={raw_req}");
        assert!(raw_req.contains("x-goog-api-key: gem-key"), "req={raw_req}");
        assert!(!raw_req.contains("authorization:"), "req={raw_req}");
        assert_eq!(resp.response_id.as_deref(), Some("int_stream_1"));
        assert_eq!(resp.stop_reason, "tool_use");
        assert_eq!(resp.usage.input_tokens, 500);
        assert_eq!(resp.usage.output_tokens, 100);
        assert_eq!(resp.usage.cache_read_tokens, 350);
        assert!(resp.blocks.iter().any(|b| matches!(
            &b.kind,
            Some(content_block::Kind::Reasoning(r)) if r.encrypted_content == "sig_xyz"
        )));
        assert!(resp.blocks.iter().any(|b| matches!(
            &b.kind,
            Some(content_block::Kind::Text(t)) if t == "Hello"
        )));
        assert!(resp.blocks.iter().any(|b| matches!(
            &b.kind,
            Some(content_block::Kind::ToolUse(tu)) if tu.id == "fc_1" && tu.name == "lookup"
        )));

        let mut ns_deltas = Vec::new();
        let json_raw = r#"{"id":"int_json_1","status":"completed","steps":[{"type":"thought","signature":"sig_ns","summary":[{"type":"text","text":"Thinking"}]},{"type":"model_output","content":[{"type":"text","text":"Done"}]}],"usage":{"total_input_tokens":100,"total_output_tokens":10,"total_thought_tokens":20,"total_cached_tokens":75}}"#;
        let ns_resp = parse_gemini_non_stream(json_raw, &mut |d| ns_deltas.push(d)).unwrap();
        assert_eq!(ns_resp.response_id.as_deref(), Some("int_json_1"));
        assert_eq!(ns_resp.stop_reason, "end_turn");
        assert_eq!(ns_resp.usage.input_tokens, 100);
        assert_eq!(ns_resp.usage.output_tokens, 30);
        assert_eq!(ns_resp.usage.cache_read_tokens, 75);
    }

    #[test]
    fn invalid_encrypted_content_detection_and_strip() {
        let err = LlmError::StreamFailure {
            message: "provider stream error: The encrypted content EuwM...UoZm could not be verified. Reason: Encrypted content could not be decrypted or parsed. (invalid_encrypted_content)".to_string(),
            status: 101,
            content_type: "application/websocket+json".to_string(),
            events: "codex.response.metadata, error".to_string(),
            preview: String::new(),
            retryable: false,
            usage: Box::default(),
        };
        assert!(is_invalid_encrypted_content_error(&err));
        let http_err = LlmError::ApiStatus {
            status: 400,
            body: r#"{"error":{"code":"invalid_encrypted_content","message":"Encrypted content could not be decrypted or parsed."}}"#.to_string(),
            retry_after: None,
            context_exceeded: false,
        };
        assert!(is_invalid_encrypted_content_error(&http_err));
        let other = LlmError::StreamFailure {
            message: "rate limit exceeded".to_string(),
            status: 429,
            content_type: "text/event-stream".to_string(),
            events: "error".to_string(),
            preview: String::new(),
            retryable: true,
            usage: Box::default(),
        };
        assert!(!is_invalid_encrypted_content_error(&other));

        let body = json!({
            "model": "gpt-6.3-astra",
            "input": [
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]},
                {"type": "reasoning", "summary": [], "encrypted_content": "EuwM...UoZm"},
                {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "hello"}]},
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "next"}]}
            ]
        });
        let stripped = strip_reasoning_items_from_responses_body(&body).expect("should strip");
        let items = stripped["input"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|it| it["type"] != "reasoning"));
        assert!(strip_reasoning_items_from_responses_body(&stripped).is_none());
    }
}
