//! Candidate policies for opt-in, protocol-specific replay experiments.
use super::*;
use harness_proto::harness::v1::ProviderKind;

pub(super) fn append_runtime(ep: &ModelEndpoint) -> bool {
    experiment("65")
        && match ProviderKind::try_from(ep.kind) {
            Ok(ProviderKind::Gemini) => true,
            Ok(ProviderKind::OpenaiResponses | ProviderKind::Chatgpt) => {
                !harness_llm::is_gpt6_2_or_later(&ep.model)
            }
            _ => false,
        }
}

pub(super) fn runtime_change(
    messages: &[ChatMessage],
    policy: &ExecutionPolicy,
) -> Option<ChatMessage> {
    const CLEARED: &str = "<runtime-context>Goal and Plan Mode are inactive.</runtime-context>";
    let previous = messages
        .iter()
        .rev()
        .filter(|m| m.synthetic && m.role == "user")
        .find_map(|m| match m.blocks.as_slice() {
            [ContentBlock {
                kind: Some(content_block::Kind::Text(t)),
            }] if t.starts_with("<runtime-context>") => Some(t.as_str()),
            _ => None,
        });
    let active = build_static_runtime_context(policy, None);
    let current = active.as_deref().unwrap_or(CLEARED);
    if previous.unwrap_or(CLEARED) == current {
        return None;
    }
    Some(ChatMessage {
        id: Uuid::new_v4().to_string(),
        role: "user".into(),
        synthetic: true,
        created_at_unix_ms: now_ms(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Text(current.to_owned())),
        }],
        ..Default::default()
    })
}

pub(super) fn misses(
    previous: usize,
    usage: &TokenUsage,
    reported: bool,
    cold: bool,
    strict: bool,
) -> usize {
    if usage.cache_read_tokens > 0
        || (strict
            && (cold
                || !reported
                || usage.cache_read_tokens != 0
                || usage.input_tokens < CACHE_MISS_BREAKER_MIN_INPUT_TOKENS))
    {
        0
    } else if usage.input_tokens >= CACHE_MISS_BREAKER_MIN_INPUT_TOKENS {
        previous.saturating_add(1)
    } else {
        previous
    }
}

// Trim whole older tasks. A pending tool pair and the entire current task stay together.
pub(super) fn trim_old_tasks(messages: &mut Vec<ChatMessage>, consumed: usize) {
    let Some(anchor) = messages.iter().rposition(is_task_anchor) else {
        return;
    };
    let target = messages.len().saturating_sub(SNIP_TARGET);
    if target == 0 || anchor == 0 || anchor > consumed {
        return;
    }
    let cut = messages[..=anchor]
        .iter()
        .enumerate()
        .find(|(i, m)| *i >= target && is_task_anchor(m))
        .map_or(anchor, |(i, _)| i);
    messages.drain(..cut);
}

// Ignore already compacted previews and tiny immutable results when computing
// pressure. Release a batch down to the low watermark, always keeping recent tools.
pub(super) fn epoch_keep(messages: &[ChatMessage], keep: usize) -> Option<usize> {
    let sizes: Vec<_> = messages[..consumed_message_end(messages)]
        .iter()
        .filter(|m| m.role == "user")
        .flat_map(|m| &m.blocks)
        .filter_map(|b| match &b.kind {
            Some(content_block::Kind::ToolResult(tr)) => Some(
                if tr.content.len() > 400
                    && !tr.content.starts_with("[Earlier tool result compacted")
                {
                    tr.content.len()
                } else {
                    0
                },
            ),
            _ => None,
        })
        .collect();
    let old = &sizes[..sizes.len().saturating_sub(keep)];
    let mut bytes: usize = old.iter().sum();
    if bytes <= AGED_TOOL_RESULT_CHAR_BUDGET {
        return None;
    }
    for (i, n) in old.iter().enumerate() {
        bytes -= n;
        if bytes <= AGED_TOOL_RESULT_CHAR_BUDGET / 3 {
            return Some(sizes.len() - i - 1);
        }
    }
    None
}

// Only cache the bounded catalog text. The live memory list always drives recall.
// Deletion/disable invalidates a snapshot so removed data cannot reappear.
pub(super) fn frozen_catalog(project: &str, session: &str, live: &[MemoryItem]) -> Vec<MemoryItem> {
    use std::sync::{LazyLock, Mutex};
    type Snapshots = std::collections::VecDeque<((String, String), Vec<MemoryItem>)>;
    static HISTORY: LazyLock<Mutex<Snapshots>> = LazyLock::new(Default::default);
    let mut history = HISTORY.lock().unwrap_or_else(|p| p.into_inner());
    let key = (project.to_string(), session.to_string());
    let old = history
        .iter()
        .position(|(k, _)| *k == key)
        .and_then(|i| history.remove(i));
    let items = old
        .map(|(_, items)| items)
        .filter(|items| items.iter().all(|m| live.iter().any(|n| n.slug == m.slug)))
        .unwrap_or_else(|| {
            let mut sorted: Vec<_> = live.iter().collect();
            sorted.sort_by_key(|m| &m.slug);
            sorted
                .into_iter()
                .take(100)
                .map(|m| MemoryItem {
                    name: m.name.clone(),
                    slug: m.slug.clone(),
                    memory_type: m.memory_type.clone(),
                    description: if m.description.trim().is_empty() {
                        m.body.trim()
                    } else {
                        m.description.trim()
                    }
                    .chars()
                    .take(120)
                    .collect(),
                    ..Default::default()
                })
                .collect()
        });
    if history.len() >= 256 {
        history.pop_front();
    }
    history.push_back((key, items.clone()));
    items
}

pub(super) fn snip(messages: &mut Vec<ChatMessage>, consumed: usize) {
    if experiment("35") {
        trim_old_tasks(messages, consumed);
    } else {
        snip_compact_messages(messages, consumed);
    }
}
