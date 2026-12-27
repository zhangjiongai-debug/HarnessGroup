use super::*;
use std::sync::{Arc, Mutex};

type Session = (String, String);
type Bucket = Arc<Mutex<ResponsesReplayMeta>>;

#[derive(Default)]
pub(super) struct Sessions {
    clock: u64,
    entries: HashMap<Session, (u64, Bucket)>,
}

impl Sessions {
    fn acquire(&mut self, key: Session) -> Bucket {
        self.clock += 1;
        if let Some((stamp, bucket)) = self.entries.get_mut(&key) {
            *stamp = self.clock;
            return bucket.clone();
        }
        // Active runs pin their bucket, including while tools are executing.
        while self.entries.len() >= 256 {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, (_, b))| Arc::strong_count(b) == 1)
                .min_by_key(|(_, (stamp, _))| *stamp)
                .map(|(k, _)| k.clone());
            let Some(oldest) = oldest else { break };
            self.entries.remove(&oldest);
        }
        let bucket = Arc::new(Mutex::new(ResponsesReplayMeta {
            scoped: true,
            ..Default::default()
        }));
        self.entries.insert(key, (self.clock, bucket.clone()));
        bucket
    }
}

impl LlmClient {
    pub fn with_message_id(&self, id: &str) -> Self {
        Self {
            message_id: id.to_owned(),
            ..self.clone()
        }
    }

    pub fn pin_replay(&self, ep: &ModelEndpoint, key: &str) -> impl Send + Sync + 'static {
        self.replay_bucket(ep, key)
    }

    pub(super) fn replay_bucket(&self, ep: &ModelEndpoint, key: &str) -> Option<Bucket> {
        if key.trim().is_empty() || !(experiments::enabled("33") || experiments::enabled("37")) {
            return None;
        }
        Some(
            self.sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .acquire((ep.profile_id.clone(), key.trim().into())),
        )
    }
}

pub(super) fn reasoning_key(item: &Value) -> Option<String> {
    if item["type"] != "reasoning" {
        return None;
    }
    let blob = item["encrypted_content"].as_str()?;
    Some(diagnostics::sha256_hex(blob.as_bytes()))
}

// A successful strip of several items does not prove that each one was bad.
// Remember only an explicitly identified item or the single possible culprit.
pub(super) fn rejected_item(err: &LlmError, body: &Value) -> Option<String> {
    let text = match err {
        LlmError::ApiStatus { body, .. } => body.as_str(),
        LlmError::StreamFailure { message, .. } => message.as_str(),
        _ => return None,
    };
    if !text.contains("invalid_encrypted_content") {
        return None;
    }
    let items = body["input"].as_array()?;
    let mut candidates = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item["type"] == "reasoning");
    let (_, first) = candidates.next()?;
    if candidates.next().is_none() {
        return reasoning_key(first);
    }
    // An HTTP diagnostic suffix may follow the provider JSON object.
    let error = serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()?
        .ok()?;
    let index = error["error"]["param"]
        .as_str()?
        .strip_prefix("input[")?
        .split_once(']')?
        .0
        .parse::<usize>()
        .ok()?;
    reasoning_key(items.get(index)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn batch5_pinned_lru_and_distinct_local_messages() {
        let mut sessions = Sessions::default();
        let key = ("p".to_owned(), "hg-a".to_owned());
        let a = sessions.acquire(key.clone());
        let mut messages = vec![];
        for (local, remote) in [("one", "a"), ("two", "b")] {
            a.lock().unwrap().record_from_completed(&json!({"output":[{"type":"message","phase":"commentary","id":remote,"content":[{"text":"ok"}]}]}),local);
            messages.push(ChatMessage {
                id: local.into(),
                role: "assistant".into(),
                blocks: vec![ContentBlock {
                    kind: Some(content_block::Kind::Text("ok".into())),
                }],
                ..Default::default()
            });
        }
        a.lock().unwrap().record_turn_state("hg-a", "state");
        let encode = |bucket: &Bucket| {
            encode_responses_input_with_meta(
                &messages,
                None,
                true,
                false,
                Some(&bucket.lock().unwrap()),
            )
        };
        let before = encode(&a);
        assert_eq!(before[0]["id"], "a");
        assert_eq!(before[1]["id"], "b");
        for i in 0..2100 {
            let other = sessions.acquire((format!("profile{i}"), "hg-a".into()));
            assert!(encode(&other)[0].get("id").is_none());
            other.lock().unwrap().record_from_completed(
                &json!({"output":[{"type":"message","id":"other","content":[{"text":"ok"}]}]}),
                "one",
            );
        }
        // The active bucket must also survive crossing the old per-table cutoff.
        for i in 0..2050 {
            a.lock().unwrap().record_from_completed(&json!({"output":[{"type":"message","id":format!("item{i}"),"content":[{"text":"ok"}]}]}), &format!("other{i}"));
        }
        assert_eq!(sessions.entries.len(), 256);
        assert_eq!(encode(&sessions.acquire(key)), before);
        assert_eq!(
            a.lock().unwrap().turn_state("hg-a").as_deref(),
            Some("state")
        );
    }

    #[test]
    fn batch5_ambiguous_error_does_not_poison_valid_items() {
        let body = json!({"input":[{"type":"reasoning","encrypted_content":"ok"},{"type":"reasoning","encrypted_content":"bad"}]});
        let err = |param: &str| {
            make_status_err(
                400,
                json!({"error":{"code":"invalid_encrypted_content","param":param}}).to_string(),
            )
        };
        assert!(rejected_item(&err(""), &body).is_none());
        assert_eq!(
            rejected_item(&err("input[1].encrypted_content"), &body),
            reasoning_key(&body["input"][1])
        );
    }
}
