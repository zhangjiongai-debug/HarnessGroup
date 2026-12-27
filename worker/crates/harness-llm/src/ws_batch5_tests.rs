fn batch5_ws(addr: std::net::SocketAddr) -> (ModelEndpoint, LlmRequest) {
    (
        ModelEndpoint {
            profile_id: "p".into(),
            kind: ProviderKind::Chatgpt as i32,
            base_url: format!("ws://{addr}/v1"),
            api_key: "test".into(),
            model: "gpt-5".into(),
            stream: true,
            ..Default::default()
        },
        LlmRequest {
            system: String::new(),
            messages: vec![batch5_message("user", "question")],
            tools: vec![],
            prompt_cache_key: None,
            runtime_context: None,
            is_main_turn: false,
            comparison_response_id: None,
        },
    )
}
fn batch5_message(role: &str, text: &str) -> ChatMessage {
    ChatMessage {
        role: role.into(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Text(text.into())),
        }],
        ..Default::default()
    }
}
fn batch5_reply(id: &str) -> Message {
    Message::Text(json!({"type":"response.completed","response":{"id":id,"status":"completed","output":[{"type":"message","id":format!("msg_{id}"),"content":[{"type":"output_text","text":id}]}]}}).to_string().into())
}

#[tokio::test]
async fn batch5_outer_timeout_drops_pending_socket() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (ep, req) = batch5_ws(listener.local_addr().unwrap());
    let (seen, ready) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut a = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        a.next().await.unwrap().unwrap();
        seen.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        let _ = a.send(batch5_reply("A")).await;
        let mut b = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        b.next().await.unwrap().unwrap();
        b.send(batch5_reply("B")).await.unwrap();
    });
    let c = LlmClient::new();
    let cancel = CancellationToken::new();
    {
        let fut = c.complete_streaming(&ep, &req, &cancel, |_| {});
        tokio::pin!(fut);
        tokio::select! { _=ready=>{}, _=&mut fut=>panic!("unexpected early response") }
        assert!(tokio::time::timeout(Duration::from_millis(10), fut)
            .await
            .is_err());
    }
    let second = tokio::time::timeout(
        Duration::from_secs(3),
        c.complete_streaming(&ep, &req, &cancel, |_| {}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(second.response_id.as_deref(), Some("B"));
    server.await.unwrap();
}

#[tokio::test]
async fn batch5_ws_rejected_turn_and_accepted_turn() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (ep, mut req) = batch5_ws(listener.local_addr().unwrap());
    req.prompt_cache_key = Some("hg-ws".into());
    let server = tokio::spawn(async move {
        let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        let mut payloads = vec![];
        for id in ["bad", "good", "end"] {
            let raw = ws.next().await.unwrap().unwrap();
            payloads.push(serde_json::from_str::<Value>(raw.to_text().unwrap()).unwrap());
            ws.send(batch5_reply(id)).await.unwrap();
        }
        payloads
    });
    let c = LlmClient::new();
    let cancel = CancellationToken::new();
    c.with_message_id("bad_local")
        .complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    req.messages.push(batch5_message("user", "correct"));
    let good = c
        .with_message_id("good_local")
        .complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    req.messages.push(ChatMessage {
        id: "good_local".into(),
        role: "assistant".into(),
        blocks: good.blocks,
        ..Default::default()
    });
    req.messages.push(batch5_message("user", "next"));
    c.complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    let frames = server.await.unwrap();
    assert_eq!(
        frames[1].get("previous_response_id").is_none(),
        experiments::enabled("32")
    );
    assert_eq!(frames[2]["previous_response_id"], "good");
    assert_eq!(frames[2]["input"].as_array().unwrap().len(), 1);
    let bucket = c.replay_bucket(&ep, "hg-ws");
    let replay = bucket
        .as_ref()
        .filter(|_| experiments::enabled("33"))
        .unwrap_or(&c.responses_meta)
        .lock()
        .unwrap();
    let full = build_openai_responses_body_with_meta(&ep, &req, Some(&replay));
    let mut logical = frames[0]["input"].as_array().unwrap().clone();
    logical.push(full["input"][1].clone());
    if experiments::enabled("32") {
        assert_eq!(frames[1]["input"], json!(logical));
    }
    logical.push(json!({"type":"message","role":"assistant","id":"msg_good","content":[{"type":"output_text","text":"good"}]}));
    logical.extend(frames[2]["input"].as_array().unwrap().clone());
    assert_eq!(json!(logical), full["input"]);
}
