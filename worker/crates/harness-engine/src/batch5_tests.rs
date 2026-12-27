use serde_json::json as j5;

fn batch5_json(body: Value) -> MockHttpReply {
    MockHttpReply {
        status: "200 OK",
        content_type: "application/json",
        body: body.to_string(),
    }
}
fn batch5_requests(raw: &[String]) -> Vec<Value> {
    raw.iter()
        .map(|s| serde_json::from_str(s.split_once("\r\n\r\n").unwrap().1).unwrap())
        .collect()
}
fn batch5_response(id: &str) -> MockHttpReply {
    batch5_json(
        j5!({"id":id,"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"done"}]}]}),
    )
}

#[tokio::test]
async fn batch5_protocol_replay() {
    for (kind, model) in [
        (ProviderKind::OpenaiResponses, "gpt-6.3-astra"),
        (ProviderKind::OpenaiResponses, "gpt-5"),
        (ProviderKind::Gemini, "gemini-4-neon"),
        (ProviderKind::Anthropic, "claude"),
        (ProviderKind::OpenaiCompatible, "chat"),
    ] {
        let args = j5!({"pattern":"*.rs"});
        let replies = match kind {
            ProviderKind::Gemini => vec![
                batch5_json(
                    j5!({"status":"completed","steps":[{"type":"function_call","name":"glob","id":"pair","arguments":args}]}),
                ),
                batch5_json(
                    j5!({"status":"completed","steps":[{"type":"model_output","content":[{"type":"text","text":"done"}]}]}),
                ),
            ],
            ProviderKind::Anthropic => vec![
                batch5_json(
                    j5!({"stop_reason":"tool_use","content":[{"type":"tool_use","id":"pair","name":"glob","input":args}]}),
                ),
                batch5_json(
                    j5!({"stop_reason":"end_turn","content":[{"type":"text","text":"done"}]}),
                ),
            ],
            ProviderKind::OpenaiCompatible => {
                vec![chat_reply("", &[("glob", args)]), chat_reply("done", &[])]
            }
            _ => vec![
                batch5_json(
                    j5!({"status":"completed","output":[{"type":"function_call","name":"glob","call_id":"pair","arguments":args.to_string()}]}),
                ),
                batch5_response("end"),
            ],
        };
        let (url, count, raw) = serve_http_replies(replies).await;
        let mut b = chat_bundle(url);
        b.session_id = "fixture".into();
        let ep = b.models.as_mut().unwrap().main.as_mut().unwrap();
        ep.model = model.into();
        ep.kind = kind as i32;
        let (commit, _) = run_bundle(b).await;
        assert!(
            commit.error_message.is_empty(),
            "{model} {}",
            commit.error_message
        );
        assert_eq!(count.load(Ordering::SeqCst), 2, "{model}");
        let bodies = batch5_requests(&raw.lock().unwrap());
        let a = &bodies[0];
        let b = &bodies[1];
        for field in [
            "system",
            "system_instruction",
            "tools",
            "instructions",
            "prompt_cache_key",
        ] {
            assert_eq!(a[field], b[field], "{model} {field}");
        }
        assert!(a["tools"].as_array().is_some_and(|v| !v.is_empty()));
        let key = if a["input"].is_array() {
            "input"
        } else {
            "messages"
        };
        let before = a[key].as_array().unwrap();
        let after = b[key].as_array().unwrap();
        if kind == ProviderKind::Anthropic {
            assert_eq!(
                before[0]["content"][0]["text"],
                after[0]["content"][0]["text"]
            );
            assert_eq!(
                before[0]["content"][0]["cache_control"]["type"],
                "ephemeral"
            );
            assert!(after[0]["content"][0].get("cache_control").is_none());
        } else {
            assert_eq!(before[0], after[0]);
        }
        let pair = if kind == ProviderKind::OpenaiCompatible {
            "id0"
        } else {
            "pair"
        };
        assert_eq!(
            after
                .iter()
                .filter(|v| v.to_string().contains(&format!("\"{pair}\"")))
                .count(),
            2,
            "{model}"
        );
        if kind == ProviderKind::OpenaiResponses {
            assert_eq!(a["prompt_cache_key"], "hg-fixture");
            assert_eq!(a["instructions"].is_string(), model == "gpt-6.3-astra");
        }
        if kind == ProviderKind::Anthropic {
            assert_eq!(a["system"][0]["cache_control"]["type"], "ephemeral");
            assert!(a["tools"].as_array().unwrap().last().unwrap()["cache_control"].is_object());
            assert!(after
                .iter()
                .any(|i| i.to_string().contains("cache_control")));
        }
        if key == "input" {
            assert_eq!(
                after.starts_with(before),
                model == "gpt-6.3-astra" || experiment("65"),
                "{model}"
            );
        }
        if let Some(dir) = std::env::var_os("HG_REPLAY_DIR") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{model}.json")),
                serde_json::to_vec(&bodies).unwrap(),
            )
            .unwrap();
        }
    }
}

#[tokio::test]
async fn batch5_alias_budget_and_conflict() {
    let mut conflict = j5!({"role":"explore","agent":"acp:other"});
    assert!(agents::normalize_role(&mut conflict).is_err());
    let mut schemas = vec![];
    for field in ["role", "agent"] {
        let (url, _, _) = serve_http_replies(vec![
            chat_reply(
                "",
                &[(
                    "subagent",
                    j5!({(field):"explore","prompt":"inspect","token_budget":1}),
                )],
            ),
            chat_reply("done", &[]),
        ])
        .await;
        let (light, count, raw) = serve_http_replies(vec![
            chat_reply("partial", &[("glob", j5!({"pattern":"*.rs"}))]),
            chat_reply("synthesized", &[]),
        ])
        .await;
        let mut b = chat_bundle(url);
        b.policy = Some(ExecutionPolicy {
            permission_mode: PermissionMode::AutoApprove as i32,
            ..default_policy()
        });
        b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;
        let (_, events) = run_bundle(b).await;
        if field == "agent" && !experiment("09") {
            assert_eq!(count.load(Ordering::SeqCst), 0);
            continue;
        }
        let task = events
            .into_iter()
            .rev()
            .find_map(|e| match e.payload {
                Some(run_event::Payload::TaskUpdated(t)) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            task.status,
            if experiment("17") {
                "paused"
            } else {
                "completed"
            },
            "{}",
            task.output
        );
        assert_eq!(
            count.load(Ordering::SeqCst),
            if experiment("17") { 1 } else { 2 }
        );
        schemas.push(batch5_requests(&raw.lock().unwrap())[0]["tools"].clone());
    }
    if experiment("09") {
        assert_eq!(schemas[0], schemas[1]);
    }
}

#[tokio::test]
async fn batch5_encrypted_rejection_scoped_to_session() {
    use harness_proto::harness::v1::EncryptedReasoning;
    let (url,count,raw)=serve_http_replies(vec![
        MockHttpReply{status:"400 Bad Request",content_type:"application/json",body:j5!({"error":{"code":"invalid_encrypted_content","message":"invalid_encrypted_content"}}).to_string()},
        batch5_response("ok")]).await;
    let ep = ModelEndpoint {
        base_url: url,
        model: "gpt-5".into(),
        kind: ProviderKind::OpenaiResponses as i32,
        api_key: "test".into(),
        ..Default::default()
    };
    let reasoning = |blob: &str| ContentBlock {
        kind: Some(content_block::Kind::Reasoning(EncryptedReasoning {
            encrypted_content: blob.into(),
            ..Default::default()
        })),
    };
    let mut req = LlmRequest {
        messages: vec![ChatMessage {
            role: "assistant".into(),
            blocks: vec![reasoning("stale_blob")],
            ..Default::default()
        }],
        prompt_cache_key: Some("hg-a".into()),
        system: String::new(),
        tools: vec![],
        runtime_context: None,
        comparison_response_id: None,
        is_main_turn: true,
    };
    let c = LlmClient::new();
    let cancel = CancellationToken::new();
    c.complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    req.messages[0].blocks.push(reasoning("fresh_blob"));
    c.complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    req.prompt_cache_key = Some("hg-b".into());
    c.complete_streaming(&ep, &req, &cancel, |_| {})
        .await
        .unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 4);
    let raw = raw.lock().unwrap();
    assert!(!raw[1].contains("stale_blob"));
    assert_eq!(raw[2].contains("stale_blob"), !experiment("37"));
    assert!(raw[2].contains("fresh_blob") && raw[3].contains("stale_blob"));
}

#[tokio::test]
async fn batch5_plan_schema_and_runtime_gate() {
    let mut schemas = vec![];
    for plan_mode in [true, false] {
        let (url, _, raw) = serve_http_replies(vec![
            chat_reply(
                "",
                &[("write_file", j5!({"path":"file.txt","content":"ok"}))],
            ),
            chat_reply("done", &[]),
        ])
        .await;
        let mut b = chat_bundle(url);
        b.policy = Some(ExecutionPolicy {
            plan_mode,
            permission_mode: PermissionMode::AutoApprove as i32,
            ..default_policy()
        });
        let (commit, _) = run_bundle(b).await;
        let denied = commit
            .final_messages
            .iter()
            .flat_map(|m| &m.blocks)
            .find_map(|b| match &b.kind {
                Some(content_block::Kind::ToolResult(t)) => Some(t.is_error),
                _ => None,
            });
        assert_eq!(denied, Some(plan_mode));
        schemas.push(batch5_requests(&raw.lock().unwrap())[0]["tools"].clone());
    }
    assert_eq!(schemas[0] == schemas[1], experiment("66_PLAN"));
}

#[test]
fn batch5_pure_image_survives_recompaction() {
    let image = ImageRef {
        inline_bytes: vec![3; 4096],
        ..Default::default()
    };
    let initial = vec![ChatMessage {
        role: "user".into(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Image(image)),
        }],
        ..Default::default()
    }];
    let once = build_compacted_history(&initial, "first");
    let twice = build_compacted_history(&once, "second");
    assert_eq!(
        twice[0].compacted_images.len(),
        usize::from(experiment("38"))
    );
    assert!(twice[0].compacted_request.is_empty());
    assert!(!render_transcript(&twice).contains("first"));
    let mut commit = TaskCommitBundle {
        final_messages: twice,
        archive_delta: initial,
        ..Default::default()
    };
    deduplicate_commit_images(&mut commit);
    assert_eq!(commit.final_messages.iter().chain(&commit.archive_delta).flat_map(|m|&m.blocks).filter(|b| matches!(&b.kind,Some(content_block::Kind::Image(img)) if !img.inline_bytes.is_empty())).count(),1);
    assert!(commit.final_messages[0]
        .compacted_images
        .iter()
        .all(|i| i.inline_bytes.is_empty()));
}

fn batch5_history(n: usize, chars: usize) -> Vec<ChatMessage> {
    let mut history = vec![ChatMessage {
        role: "user".into(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Text("old request".into())),
        }],
        ..Default::default()
    }];
    for i in 0..n {
        let id = format!("old-{i}");
        history.push(ChatMessage {
            id: format!("a{i}"),
            role: "assistant".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::ToolUse(ToolUse {
                    id: id.clone(),
                    name: "glob".into(),
                    input_json: "{}".into(),
                })),
            }],
            ..Default::default()
        });
        history.push(ChatMessage {
            id: format!("r{i}"),
            role: "user".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::ToolResult(ToolResult {
                    tool_use_id: id,
                    content: "x".repeat(chars),
                    ..Default::default()
                })),
            }],
            ..Default::default()
        });
    }
    history
}

#[tokio::test]
async fn batch5_breaker_and_task_anchor_replay() {
    for (n, cached) in [
        (7, None),
        (7, Some(0)),
        (7, Some(4096)),
        (44, Some(4096)),
        (45, Some(4096)),
        (48, Some(4096)),
    ] {
        let mut usage = j5!({"input_tokens":5600,"input_tokens_details":{"cache_write_tokens":10}});
        if let Some(tokens) = cached {
            usage["input_tokens_details"]["cached_tokens"] = j5!(tokens);
        }
        let mut replies:Vec<_>=(0..3).map(|i|batch5_json(j5!({"status":"completed","usage":usage,"output":[{"type":"function_call","call_id":format!("active-{i}"),"name":"glob","arguments":format!("{{\"pattern\":\"*.{i}\"}}")}]}))).collect();
        replies.push(batch5_response("final"));
        let (url, count, raw) = serve_http_replies(replies).await;
        let mut b = chat_bundle(url);
        b.history_messages = batch5_history(n, if n == 7 { 3100 } else { 8 });
        let ep = b.models.as_mut().unwrap().main.as_mut().unwrap();
        ep.kind = ProviderKind::OpenaiResponses as i32;
        ep.model = "gpt-6.3-astra".into();
        let (commit, _) = run_bundle(b).await;
        assert_eq!(count.load(Ordering::SeqCst), 4, "{}", commit.error_message);
        let requests = batch5_requests(&raw.lock().unwrap());
        let prefix = |i: usize| {
            requests[i]["input"]
                .as_array()
                .unwrap()
                .starts_with(requests[i - 1]["input"].as_array().unwrap())
        };
        if n == 7 {
            assert_eq!(prefix(2), experiment("34") || cached == Some(4096));
            if experiment("34") {
                assert_eq!(prefix(3), cached != Some(0));
            }
        } else if experiment("35") {
            assert!(prefix(1) && prefix(2) && prefix(3));
            assert!(requests[3].to_string().contains("active-0"));
        }
    }
}

#[test]
fn batch5_epoch_anchor_runtime_and_catalog() {
    let mut old = batch5_history(60, 20);
    let current = batch5_history(4, 40);
    old.extend(current.clone());
    let end = old.len() - 2;
    cache::trim_old_tasks(&mut old, end);
    assert_eq!(old, current);
    let mut history = batch5_history(18, 4000);
    history.push(ChatMessage {
        role: "assistant".into(),
        ..Default::default()
    });
    let keep = cache::epoch_keep(&history, 8).unwrap();
    micro_compact_messages_with(&mut history, keep);
    assert_eq!(aged_consumed_tool_result_chars_with(&history, 8), 12000);
    assert!(cache::epoch_keep(&history, 8).is_none());
    let mut policy = default_policy();
    policy.plan_mode = true;
    let state = cache::runtime_change(&[], &policy).unwrap();
    let mut messages = vec![state];
    assert!(cache::runtime_change(&messages, &policy).is_none());
    policy.plan_mode = false;
    messages.push(cache::runtime_change(&messages, &policy).unwrap());
    assert!(cache::runtime_change(&messages, &policy).is_none());
    let mut live = vec![MemoryItem {
        slug: "a".into(),
        description: "first".into(),
        ..Default::default()
    }];
    let initial = cache::frozen_catalog("project", "one", &live);
    live.push(MemoryItem {
        slug: "b".into(),
        ..Default::default()
    });
    assert_eq!(cache::frozen_catalog("project", "one", &live), initial);
    assert_eq!(cache::frozen_catalog("project", "two", &live).len(), 2);
    assert!(cache::frozen_catalog("project", "one", &[]).is_empty());
}

#[test]
fn batch5_memory_order_and_mcp_error_verbosity() {
    use harness_proto::harness::v1::McpServerSpec;
    let sandbox = harness_sandbox::EffectiveSandboxStatus {
        backend: harness_sandbox::SandboxBackend::None,
        enabled: false,
        filesystem_restricted: false,
        network_restricted: false,
        in_container: false,
        detail: String::new(),
    };
    // A prefix collision yields a failed server without starting any subprocess.
    let servers = ["a", "b"].map(|id| McpServerSpec {
        id: id.into(),
        name: "same".into(),
        ..Default::default()
    });
    let hub = McpHub::from_specs(&servers, &ProcessRegistry::new());
    let error = hub.configured_servers_summary()[1].4.clone();
    assert!(!error.is_empty());
    let mut memories = ["beta", "alpha"].map(|slug| MemoryItem {
        slug: slug.into(),
        name: slug.into(),
        ..Default::default()
    });
    let root = std::path::Path::new("/tmp/batch5-mock");
    let prompt = |ms: &[MemoryItem]| {
        build_system_prompt(root, root, &default_policy(), ms, &[], &sandbox, &hub)
    };
    let before = prompt(&memories);
    memories.reverse();
    assert_eq!(before == prompt(&memories), experiment("64"));
    assert_eq!(before.contains(&error), !experiment("64"));
}
