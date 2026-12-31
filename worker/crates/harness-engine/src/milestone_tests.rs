use harness_proto::harness::v1::SkillBundle;

fn chat_bundle(url: String) -> TaskDispatchBundle {
    let mut b = bundle(url);
    let m = b.models.as_mut().unwrap().main.as_mut().unwrap();
    m.kind = ProviderKind::OpenaiCompatible as i32;
    m.stream = false;
    b
}

fn chat_reply(text: &str, calls: &[(&str, Value)]) -> MockHttpReply {
    let calls:Vec<_>=calls.iter().enumerate().map(|(i,(name,args))|serde_json::json!({"id":format!("id{i}"),"type":"function","function":{"name":name,"arguments":args.to_string()}})).collect();
    MockHttpReply{status:"200 OK",content_type:"application/json",body:serde_json::json!({"choices":[{"finish_reason":if calls.is_empty(){"stop"}else{"tool_calls"},"message":{"role":"assistant","content":text,"tool_calls":calls}}]}).to_string()}
}

#[tokio::test]
async fn m01_compact_waits_for_siblings_and_preserves_pending_result() {
    let (url, count, requests) = serve_http_replies(vec![
        chat_reply(
            "",
            &[
                ("compact", serde_json::json!({})),
                ("glob", serde_json::json!({"pattern":"*.rs"})),
            ],
        ),
        chat_reply("State summary", &[]),
        chat_reply("done", &[]),
    ])
    .await;
    let (commit, _) = run_bundle(chat_bundle(url)).await;
    assert_eq!(count.load(Ordering::SeqCst), 3, "{}", commit.error_message);
    assert_eq!(commit.final_messages[0].compacted_request, "hello");
    assert_eq!(commit.archive_delta.len(), 3);
    let req = &requests.lock().unwrap()[2];
    assert!(
        req.contains("State summary")
            && req.contains("id1")
            && req.contains("Compaction scheduled")
    );
}

#[tokio::test]
async fn m02_all_segments_and_archive_survive_migration_and_failure() {
    let (url, _, requests) = serve_http_replies(vec![
        chat_reply("first", &[]),
        chat_reply("middle: test passed", &[]),
        chat_reply("last", &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.models.as_mut().unwrap().main.as_mut().unwrap().model = "gpt-3.5-turbo".into();
    b.compact_context = true;
    b.history_messages = vec![
        ChatMessage {
            id: "old".into(),
            role: "assistant".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::Text(format!(
                    "{}MIDDLE src/foo.rs decision test passed{}",
                    "a".repeat(90000),
                    "b".repeat(90000)
                ))),
            }],
            ..Default::default()
        },
        b.user_input.take().unwrap(),
    ];
    let original = b.history_messages.clone();
    let (c, _) = run_bundle(b.clone()).await;
    assert_eq!(c.archive_delta, original);
    assert!(requests.lock().unwrap()[1].contains("MIDDLE"));
    assert!(render_transcript(&c.final_messages).contains("middle: test passed"));
    let fresh = context::Archive::new(c.archive_delta);
    let result = fresh
        .read(
            &serde_json::json!({"position":1,"offset":89000}),
            None,
            &CancellationToken::new(),
        )
        .await;
    assert!(result.content.contains("MIDDLE src/foo.rs"));
    let (url, _, _) = serve_http_replies(vec![chat_reply("first", &[]), chat_reply("", &[])]).await;
    b.models.as_mut().unwrap().main.as_mut().unwrap().base_url = url;
    let (failed, _) = run_bundle(b).await;
    assert_eq!(failed.final_messages, original);
    assert!(!failed.error_message.is_empty());
}

#[tokio::test]
async fn m03_provider_downgrades_and_single_refresh() {
    let req = LlmRequest {
        system: "test".into(),
        messages: vec![bundle(String::new()).user_input.unwrap()],
        tools: vec![],
        prompt_cache_key: None,
        runtime_context: None,
        is_main_turn: false,
        comparison_response_id: None,
    };
    for (kind, key) in [
        (ProviderKind::OpenaiCompatible, "stream_options"),
        (ProviderKind::OpenaiResponses, "include"),
        (ProviderKind::Anthropic, "cache_control"),
        (ProviderKind::Anthropic, "max_tokens"),
    ] {
        let (url, count, requests) = serve_http_replies(vec![
            MockHttpReply {
                status: "400 Bad Request",
                content_type: "application/json",
                body: format!("unsupported parameter: {key}"),
            },
            MockHttpReply {
                status: "403 Forbidden",
                content_type: "application/json",
                body: "stop".into(),
            },
        ])
        .await;
        let ep = ModelEndpoint {
            kind: kind as i32,
            base_url: url,
            model: "example".into(),
            stream: true,
            temperature: Some(0.4),
            ..Default::default()
        };
        let _ = LlmClient::new()
            .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
            .await;
        assert_eq!(count.load(Ordering::SeqCst), 2, "{key}");
        let raw = requests.lock().unwrap();
        let bodies: Vec<Value> = raw
            .iter()
            .map(|s| serde_json::from_str(s.split_once("\r\n\r\n").unwrap().1).unwrap())
            .collect();
        assert!(bodies[0].to_string().contains(key));
        assert_eq!(bodies[1]["temperature"], 0.4);
        if key == "max_tokens" {
            assert_eq!(bodies[1][key], 4096)
        } else {
            assert!(!bodies[1].to_string().contains(key))
        }
    }
    let (url, count, requests) = serve_http_replies(vec![MockHttpReply {
        status: "401 Unauthorized",
        content_type: "application/json",
        body: "expired".into(),
    }])
    .await;
    let refresh = StdArc::new(AtomicUsize::new(0));
    let n = refresh.clone();
    let client = LlmClient::new().with_refresh(StdArc::new(move |_| {
        n.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(harness_llm::RefreshedToken::new("renewed")) })
    }));
    let ep = bundle(url).models.unwrap().main.unwrap();
    let err = client
        .complete_streaming(&ep, &req, &CancellationToken::new(), |_| {})
        .await
        .unwrap_err();
    assert!(err.to_string().contains("401"));
    assert_eq!(refresh.load(Ordering::SeqCst), 1);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(requests.lock().unwrap()[1].contains("Bearer renewed"));
}

#[tokio::test]
async fn m05_goal_limit_is_independent_and_pause_skips_evaluation() {
    let (url, n, _) = serve_http_replies(vec![
        chat_reply("done", &[]),
        chat_reply(r#"{"ok":false,"reason":"missing evidence"}"#, &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        goal_condition: "pass".into(),
        goal_block_limit: 1,
        ..default_policy()
    });
    let (c, events) = run_bundle(b.clone()).await;
    assert!(has_paused(&events, PauseReason::LoopGuard));
    assert_eq!(n.load(Ordering::SeqCst), 2);
    assert!(c.goal_reviews.last().unwrap().contains("missing evidence"));
    b.policy.as_mut().unwrap().goal_paused = true;
    let (c, _) = run_bundle(b).await;
    assert_eq!(n.load(Ordering::SeqCst), 3);
    assert_eq!(c.goal_reviews, ["本轮暂停目标评估"]);
}

#[tokio::test]
async fn m06_todo_nudge_and_wait_for_user() {
    for (first, n_calls) in [
        ("下一步我将执行验证。", 2),
        ("请确认是否继续？", 1),
        ("等待批准，全部完成", 1),
    ] {
        let (url, n, _) =
            serve_http_replies(vec![chat_reply(first, &[]), chat_reply("全部完成", &[])]).await;
        let mut b = chat_bundle(url);
        b.todos.push(harness_proto::harness::v1::TodoItem {
            status: harness_proto::harness::v1::TodoStatus::InProgress as i32,
            ..Default::default()
        });
        let (c, _) = run_bundle(b).await;
        assert_eq!(n.load(Ordering::SeqCst), n_calls);
        assert_eq!(c.final_todos[0].outcome, "unverified");
    }
}

#[tokio::test]
async fn m06_todo_final_summary_updates_event_and_commit() {
    use harness_proto::harness::v1::{TodoItem, TodoStatus};
    let active = TodoStatus::InProgress as i32;
    let done = TodoStatus::Completed as i32;
    for (summary, verified) in [
        ("完成修改，检查均已通过，自动发布成功。", false),
        ("提交已完成，GitHub 发布结果未知。", false),
        ("此前构建失败已修复，发布仍未完成。", false),
        (
            "同步完成后逐端核对，失败时显示具体原因，支持重新同步。",
            true,
        ),
        (
            "同步完成后逐端核对，出错时显示具体原因，支持重新同步。",
            true,
        ),
        ("已加入“请确认”按钮，发布成功。", true),
    ] {
        let (url, count, _) = serve_http_replies(vec![chat_reply(summary, &[])]).await;
        let mut b = chat_bundle(url);
        b.todos = vec![
            TodoItem {
                status: done,
                ..Default::default()
            };
            3
        ];
        b.todos.push(TodoItem {
            id: "publish".into(),
            content: "提交并确认 GitHub 发布结果".into(),
            status: active,
            outcome: if verified { "verified" } else { "" }.into(),
            source: if verified { "github" } else { "" }.into(),
            tool_use_id: if verified { "verify" } else { "" }.into(),
            target: if verified {
                "github:owner/repo release.yml v1 app.zip sha"
            } else {
                ""
            }
            .into(),
            ..Default::default()
        });
        b.todos.push(TodoItem {
            status: TodoStatus::Pending as i32,
            content: "future".into(),
            ..Default::default()
        });
        let (c, events) = run_bundle(b).await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(c.final_todos[3].status == done, verified, "{summary}");
        assert_eq!(
            c.final_todos[3].outcome,
            if verified { "" } else { "unverified" }
        );
        assert!(c.final_todos[..3].iter().all(|t| t.status == done));
        assert_eq!(c.final_todos[4].status, TodoStatus::Pending as i32);
        assert!(c.final_todos[4].outcome.is_empty());
        assert!(events.iter().any(|e| matches!(&e.payload,
            Some(run_event::Payload::TodosUpdated(update)) if update.todos == c.final_todos)));
    }
}

#[tokio::test]
async fn m06_todo_check_preserves_responses_prefix_and_call_count() {
    use serde_json::json;
    let call = |id: &str, name: &str, input: Value| {
        json!({
            "type":"function_call","call_id":id,"name":name,"arguments":input.to_string()
        })
    };
    let response = |output: Value| MockHttpReply {
        status: "200 OK",
        content_type: "application/json",
        body: json!({"status":"completed","output":output}).to_string(),
    };
    let (url, count, requests) = serve_http_replies(vec![
        response(json!([
            call("list","todo_write",json!({"todos":[{"content":"检查目录","status":"in_progress"}]})),
            call("scan","glob",json!({"pattern":"*.rs"}))
        ])),
        response(json!([
            call("check","glob",json!({"pattern":"*.toml"})),
            call("receipt","todo_write",json!({"complete_on_success":true}))
        ])),
        response(json!([{"type":"message","content":[{"type":"output_text","text":"检查通过，新增失败时的提示。"}]}])),
    ]).await;
    let mut b = chat_bundle(url);
    let key = format!("hg-{}", b.session_id);
    let model = b.models.as_mut().unwrap().main.as_mut().unwrap();
    model.kind = ProviderKind::OpenaiResponses as i32;
    model.model = "gpt-6.3-astra".into();
    let (commit, events) = run_bundle(b).await;
    assert!(commit.error_message.is_empty(), "{}", commit.error_message);
    assert_eq!(count.load(Ordering::SeqCst), 3);
    let t = &commit.final_todos[0];
    assert_eq!(
        t.status,
        harness_proto::harness::v1::TodoStatus::Completed as i32
    );
    assert_eq!(t.tool_use_id, "check");
    assert_eq!(t.attempt, 1);
    assert!(events.iter().any(|e| matches!(&e.payload,
        Some(run_event::Payload::TodosUpdated(update)) if update.todos == commit.final_todos)));
    let raw = requests.lock().unwrap();
    let bodies: Vec<Value> = raw
        .iter()
        .map(|s| serde_json::from_str(s.split_once("\r\n\r\n").unwrap().1).unwrap())
        .collect();
    for body in &bodies {
        assert_eq!(body["prompt_cache_key"], key);
        assert_eq!(body["tools"], bodies[0]["tools"]);
        assert!(!body.to_string().contains(&t.target));
        assert!(!body.to_string().contains(&t.id));
    }
    for pair in bodies.windows(2) {
        assert!(pair[1]["input"]
            .as_array()
            .unwrap()
            .starts_with(pair[0]["input"].as_array().unwrap()));
    }
}

#[tokio::test]
async fn m06_todo_failed_attempt_is_only_published_if_unrecovered() {
    use harness_proto::harness::v1::TodoStatus;
    use serde_json::json;

    for retry in [false, true] {
        let mut replies = vec![
            chat_reply(
                "",
                &[(
                    "todo_write",
                    json!({"todos":[
                        {"content":"检查目录","status":"in_progress"}
                    ]}),
                )],
            ),
            chat_reply(
                "",
                &[
                    ("glob", json!({"path":"missing","pattern":"*.rs"})),
                    (
                        "todo_write",
                        json!({"todos":[
                            {"content":"检查目录","status":"blocked","reason":"找不到路径"}
                        ]}),
                    ),
                ],
            ),
        ];
        if retry {
            replies.push(chat_reply("", &[("glob", json!({"pattern":"*.rs"}))]));
            replies.push(chat_reply(
                "",
                &[
                    ("glob", json!({"pattern":"*.toml"})),
                    ("todo_write", json!({"complete_on_success":true,"todos":[]})),
                ],
            ));
        }
        replies.push(chat_reply("检查结束。", &[]));
        let (url, _, _) = serve_http_replies(replies).await;
        let (commit, events) = run_bundle(chat_bundle(url)).await;
        assert!(commit.error_message.is_empty(), "{}", commit.error_message);
        let snapshots: Vec<_> = events
            .iter()
            .filter_map(|event| match &event.payload {
                Some(run_event::Payload::TodosUpdated(update)) => Some(&update.todos),
                _ => None,
            })
            .collect();
        let (last, progress) = snapshots.split_last().unwrap();
        assert!(!progress.is_empty());
        assert_eq!(*last, &commit.final_todos);
        assert_eq!(last.len(), 1);
        for items in progress {
            assert_eq!(items[0].id, last[0].id);
            assert_eq!(items[0].status, TodoStatus::InProgress as i32);
            assert!(items[0].outcome.is_empty() || items[0].outcome == "verified");
            assert!(items[0].reason.is_empty());
        }
        if retry {
            assert_eq!(last[0].status, TodoStatus::Completed as i32);
            assert!(last[0].outcome.is_empty());
            assert_eq!(last[0].source, "tool");
        } else {
            assert_eq!(last[0].status, TodoStatus::Pending as i32);
            assert_eq!(last[0].outcome, "failed");
            assert_eq!(last[0].reason, "glob 执行失败");
        }
    }
}

#[tokio::test]
async fn m06_todo_denial_is_not_cleared_by_unrelated_work() {
    use harness_proto::harness::v1::{TodoItem, TodoStatus};
    for retry in [
        None,
        Some(("todo_write", serde_json::json!({"todos":[{"content":"检查文件","status":"in_progress"}]}))),
        Some(("read_file", serde_json::json!({"path":"nonexistent.txt"}))),
        Some(("glob", serde_json::json!({"pattern":"*.txt"}))),
    ] {
        let mut replies = vec![chat_reply(
            "",
            &[
                ("unavailable_search", serde_json::json!({})),
                ("glob", serde_json::json!({"pattern":"*.rs"})),
            ],
        )];
        if let Some(call) = retry {
            replies.push(chat_reply("", &[call]));
        }
        replies.push(chat_reply("文件检查结束。", &[]));
        let (url, _, requests) = serve_http_replies(replies).await;
        let mut b = chat_bundle(url);
        b.todos.push(TodoItem {
            id: "check".into(),
            content: "检查文件".into(),
            status: TodoStatus::InProgress as i32,
            ..Default::default()
        });
        let (c, _) = run_bundle(b).await;
        assert!(requests.lock().unwrap()[1].contains("Permission denied"));
        assert_eq!(c.final_todos[0].status, TodoStatus::Pending as i32);
        assert_eq!(c.final_todos[0].outcome, "blocked");
        assert_eq!(c.final_todos[0].id, "check");
    }
}

#[tokio::test]
async fn m06_denied_write_is_not_recovered_by_a_lookup() {
    use harness_proto::harness::v1::{TodoItem, TodoStatus};
    let (url, _, requests) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "write_file",
                serde_json::json!({"path":"a.txt","content":"ok"}),
            )],
        ),
        chat_reply("", &[("glob", serde_json::json!({"pattern":"*.txt"}))]),
        chat_reply("文件检查结束。", &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::ReadOnly as i32,
        ..Default::default()
    });
    b.todos.push(TodoItem {
        status: TodoStatus::InProgress as i32,
        ..Default::default()
    });
    let (c, _) = run_bundle(b).await;
    assert!(requests.lock().unwrap()[1].contains("Permission denied"));
    assert_eq!(c.final_todos[0].status, TodoStatus::Pending as i32);
    assert_eq!(c.final_todos[0].outcome, "blocked");
}

#[tokio::test]
async fn m07_hidden_tool_not_executed_and_catalog_stable() {
    let (url, _, requests) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "write_file",
                serde_json::json!({"path":"x","content":"bad"}),
            )],
        ),
        chat_reply("plan", &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        plan_mode: true,
        tool_features: Some(harness_proto::harness::v1::ToolFeaturePolicy {
            subagent_enabled: Some(false),
            ..Default::default()
        }),
        ..default_policy()
    });
    let (c, _) = run_bundle(b).await;
    assert!(c.file_changes.is_empty());
    let raw = requests.lock().unwrap();
    let bodies: Vec<Value> = raw
        .iter()
        .map(|s| serde_json::from_str(s.split_once("\r\n\r\n").unwrap().1).unwrap())
        .collect();
    assert_eq!(bodies[0]["tools"], bodies[1]["tools"]);
    let names: Vec<_> = bodies[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(!names.contains(&"subagent"));
    for write in ["write_file", "edit_file"] {
        assert_eq!(names.contains(&write), experiment("66_PLAN"));
    }
    assert!(raw[1].contains("Permission denied"));
}

#[tokio::test]
async fn m08_children_overlap_finish_in_reverse_and_return_in_model_order() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let aux = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        // Neither receives an answer until both are in flight.
        let mut sockets = vec![];
        for _ in 0..2 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut data = vec![0; 65536];
            let n = sock.read(&mut data).await.unwrap();
            let s = String::from_utf8_lossy(&data[..n]);
            assert!(!s.contains("write_file") && !s.contains("todo_write"));
            sockets.push((s.contains("FIRST_CHILD"), sock));
        }
        sockets.sort_by_key(|x| x.0);
        for (first, mut sock) in sockets {
            let body = chat_reply(
                if first {
                    "first-result"
                } else {
                    "second-result"
                },
                &[],
            )
            .body;
            sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        }
    });
    let (url, _, requests) = serve_http_replies(vec![
        chat_reply(
            "",
            &[
                (
                    "subagent",
                    serde_json::json!({"readonly":true,"lightweight":true,"prompt":"FIRST_CHILD"}),
                ),
                (
                    "subagent",
                    serde_json::json!({"readonly":true,"lightweight":true,"prompt":"SECOND_CHILD"}),
                ),
            ],
        ),
        chat_reply("done", &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        memory: Some(harness_proto::harness::v1::MemoryPolicy {
            auto_extract_disabled: true,
            ..Default::default()
        }),
        ..default_policy()
    });
    b.models.as_mut().unwrap().subagent_light = chat_bundle(aux).models.unwrap().main;
    let (c, _) = tokio::time::timeout(Duration::from_secs(8), run_bundle(b))
        .await
        .unwrap();
    server.await.unwrap();
    assert!(c.error_message.is_empty());
    let raw = requests.lock().unwrap();
    assert!(raw[1].find("first-result").unwrap() < raw[1].find("second-result").unwrap());
}

#[tokio::test]
async fn m02_fetch_large_archive_record_at_session_position() {
    let (url,_,requests)=serve_http_replies(vec![MockHttpReply{status:"200 OK",content_type:"application/json",body:r#"{"session":{"archive":[{"id":"first","role":"user","blocks":[{"text":"original decision"}]}]}}"#.into()}]).await;
    let client = harness_tools::artifacts::ArtifactClient::new(
        format!("{url}/api/v1/artifacts"),
        "session-x".into(),
        String::new(),
    )
    .unwrap();
    let archive = context::Archive::new(vec![ChatMessage {
        id: "first".into(),
        ..Default::default()
    }]);
    let out = archive
        .read(
            &serde_json::json!({"position":1}),
            Some(&client),
            &CancellationToken::new(),
        )
        .await;
    assert!(out.content.contains("original decision"), "{}", out.content);
    let raw = requests.lock().unwrap();
    assert!(raw[0].contains("CatalogService/GetSession") && raw[0].contains("session-x"));
}

#[tokio::test]
async fn m03_retry_after_is_honored() {
    let (url, count, _) = serve_http_replies(vec![
        MockHttpReply {
            status: "429 Too Many Requests\r\nRetry-After: 1",
            content_type: "application/json",
            body: "slow down".into(),
        },
        chat_reply("done", &[]),
    ])
    .await;
    let started = std::time::Instant::now();
    let (c, _) = run_bundle(chat_bundle(url)).await;
    assert!(c.error_message.is_empty());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn m04_memory_selection_uses_auxiliary_and_cannot_inject_text() {
    let (url, _, requests) = serve_http_replies(vec![chat_reply("done", &[])]).await;
    let (aux, n, _) = serve_http_replies(vec![chat_reply("[1,0]", &[])]).await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        memory: Some(harness_proto::harness::v1::MemoryPolicy {
            auto_extract_disabled: true,
            ..Default::default()
        }),
        ..default_policy()
    });
    b.models.as_mut().unwrap().auxiliary = chat_bundle(aux).models.unwrap().main;
    b.memories = ["alpha-x", "beta-y"]
        .into_iter()
        .map(|name| MemoryItem {
            slug: name.into(),
            name: name.into(),
            description: name.into(),
            body: format!("body-{name}"),
            ..Default::default()
        })
        .collect();
    let (c, _) = run_bundle(b).await;
    assert_eq!(n.load(Ordering::SeqCst), 1);
    assert_eq!(c.usage_records[0].category, UsageCategory::Memory as i32);
    let raw = requests.lock().unwrap();
    // System prompt memory catalog keeps deterministic order for prompt-cache stability.
    assert!(raw[0].find("alpha-x").unwrap() < raw[0].find("beta-y").unwrap());
    // Recalled <relevant-memories> preserves auxiliary model selection order [1, 0].
    assert!(raw[0].find("body-beta-y").unwrap() < raw[0].find("body-alpha-x").unwrap());
}

#[tokio::test]
async fn m06_reminds_after_six_rounds() {
    for open in [true, false] {
        let mut replies: Vec<_> = (0..7)
            .map(|i| {
                chat_reply(
                    "",
                    &[("glob", serde_json::json!({"pattern":format!("*.{i}")}))],
                )
            })
            .collect();
        replies.push(chat_reply("done", &[]));
        let (url, _, requests) = serve_http_replies(replies).await;
        let mut b = chat_bundle(url);
        if open {
            b.todos.push(harness_proto::harness::v1::TodoItem {
                content: "test".into(),
                ..Default::default()
            });
        }
        b.policy = Some(ExecutionPolicy {
            doom_loop_protection: Some(false),
            ..default_policy()
        });
        let (c, _) = run_bundle(b).await;
        assert!(c.error_message.is_empty());
        let raw = requests.lock().unwrap();
        let note = if open {
            "Update open todos"
        } else {
            "Multi-step work without a plan"
        };
        assert!(raw[6].contains(note));
        assert_eq!(raw.iter().filter(|r| r.contains(note)).count(), 1);
    }
}

#[test]
fn m08_mixed_groups_and_approval_paths_are_serial() {
    let root = tempfile::tempdir().unwrap();
    let tools = ToolSuite::new(
        root.path().into(),
        root.path().into(),
        SandboxPolicy::default(),
        vec![],
        vec![],
        McpHub::default(),
        ProcessRegistry::new(),
    );
    let names = tools
        .definitions()
        .into_iter()
        .map(|d| d.name)
        .collect::<Vec<_>>();
    let call = |name: &str, path: &str| ToolUse {
        id: name.into(),
        name: name.into(),
        input_json: serde_json::json!({"path":path}).to_string(),
    };
    let empty_hooks = hooks::ShellHookRunner::new(&default_policy(), &tools.workspace, false);
    let safe = |other| {
        batch::safe_group(
            &[call("glob", "."), other],
            &names,
            &tools,
            &default_policy(),
            &empty_hooks,
        )
    };
    assert!(safe(call("grep", ".")));
    assert!(!safe(call("read_file", "../outside")));
    for name in [
        "bash",
        "edit_file",
        "todo_write",
        "compact",
        "subagent",
        "connect_mcp",
        "write_file",
    ] {
        assert!(!safe(call(name, ".")), "{name}");
    }
}

#[test]
fn m01_old_images_age_but_latest_and_pending_are_retained() {
    let img = |name: &str| ContentBlock {
        kind: Some(content_block::Kind::Image(ImageRef {
            filename: name.into(),
            ..Default::default()
        })),
    };
    let mut ms = vec![
        ChatMessage {
            role: "user".into(),
            blocks: vec![img("old.png")],
            ..Default::default()
        },
        ChatMessage {
            role: "user".into(),
            blocks: vec![
                img("latest.png"),
                ContentBlock {
                    kind: Some(content_block::Kind::Text("current".into())),
                },
            ],
            ..Default::default()
        },
        ChatMessage {
            role: "assistant".into(),
            blocks: vec![ContentBlock {
                kind: Some(content_block::Kind::ToolUse(ToolUse {
                    id: "a".into(),
                    ..Default::default()
                })),
            }],
            ..Default::default()
        },
        ChatMessage {
            role: "user".into(),
            blocks: vec![
                ContentBlock {
                    kind: Some(content_block::Kind::ToolResult(ToolResult {
                        tool_use_id: "a".into(),
                        content: "x".repeat(40000),
                        ..Default::default()
                    })),
                },
                img("result.png"),
            ],
            ..Default::default()
        },
    ];
    context::age_images(&mut ms);
    assert!(block_text(&ms[0].blocks[0]).contains("old.png"));
    let compacted = build_compacted_history(&build_compacted_history(&ms, "summary"), "again");
    assert_eq!(compacted[0].compacted_request, "current");
    assert_eq!(compacted[0].compacted_images[0].filename, "latest.png");
    assert_eq!(compacted[1..], ms[2..]);
}

#[tokio::test]
async fn s10_chat_only_sends_zero_tools_no_workspace_and_no_project_context() {
    let (url, count, requests) = serve_http_replies(vec![chat_reply("纯聊天回复成功", &[])]).await;
    let mut b = chat_bundle(url);
    b.chat_only = true;
    // Deliberately attach a bogus git repo, custom prompt, memories, skills, hooks:
    // chat-only must ignore all of them and never fail on the unreachable git URL.
    b.workspace = Some(harness_proto::harness::v1::WorkspaceSource {
        kind: Some(harness_proto::harness::v1::workspace_source::Kind::Git(
            harness_proto::harness::v1::GitWorkspace {
                repo_url: "file:///nonexistent/repo-that-must-not-be-cloned".into(),
                r#ref: "main".into(),
                ..Default::default()
            },
        )),
    });
    b.memories.push(MemoryItem {
        slug: "secret-mem".into(),
        name: "Secret".into(),
        description: "SECRET_MEM_MARKER".into(),
        body: "SECRET_MEM_BODY".into(),
        ..Default::default()
    });
    b.skills.push(SkillBundle {
        id: "sk1".into(),
        name: "secret-skill".into(),
        description: "SECRET_SKILL_MARKER".into(),
        skill_md: "instructions".into(),
        ..Default::default()
    });
    b.policy = Some(ExecutionPolicy {
        custom_system_prompt: "SECRET_PROMPT_MARKER".into(),
        plan_mode: true,
        goal_condition: "SECRET_GOAL".into(),
        ..default_policy()
    });
    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "chat-only should succeed: {}", c.error_message);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(c.git_outcome.is_none());
    assert!(c.artifacts.is_empty());
    assert!(c.checkpoints.is_empty());
    assert!(!c.run_id.is_empty() && !c.session_id.is_empty());
    assert_eq!(c.usage_records.len(), 1);
    assert_eq!(c.usage_records[0].run_id, c.run_id);
    assert_eq!(c.usage_records[0].session_id, c.session_id);

    let raw = requests.lock().unwrap();
    let req_body = &raw[0];
    assert!(!req_body.contains("\"tools\""), "chat-only must send zero tools: {req_body}");
    assert!(!req_body.contains("SECRET_MEM_MARKER"));
    assert!(!req_body.contains("SECRET_SKILL_MARKER"));
    assert!(!req_body.contains("SECRET_PROMPT_MARKER"));
    assert!(req_body.contains("chat-only mode"));
}

#[tokio::test]
async fn s11_s13_main_as_evaluator_records_both_usages_and_goal_met_status() {
    let (url, count, _) = serve_http_replies(vec![
        chat_reply("任务已经完成。", &[]),
        chat_reply(r#"{"ok":true,"reason":"证据充分，已达标","impossible":false}"#, &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    // No separate evaluator model: main model serves as fallback evaluator.
    b.policy = Some(ExecutionPolicy {
        goal_condition: "完成验证".into(),
        ..default_policy()
    });
    let (c, events) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(c.goal_status, GoalStatus::Met as i32);
    assert_eq!(c.goal_review_entries.len(), 1);
    assert_eq!(c.goal_review_entries[0].outcome, GoalStatus::Met as i32);
    // S13: Main + Evaluator must produce 2 distinct UsageRecords with run_id and session_id!
    assert_eq!(c.usage_records.len(), 2);
    assert_eq!(c.usage_records[0].category, UsageCategory::Main as i32);
    assert_eq!(c.usage_records[1].category, UsageCategory::Evaluator as i32);
    assert!(!c.run_id.is_empty() && !c.session_id.is_empty());
    for u in &c.usage_records {
        assert_eq!(u.run_id, c.run_id);
        assert_eq!(u.session_id, c.session_id);
    }
    assert!(c
        .activity_logs
        .iter()
        .any(|a| a.category == ActivityCategory::Goal as i32 && a.summary.contains("已达成")));
    assert!(events
        .iter()
        .any(|e| matches!(e.payload, Some(run_event::Payload::ActivityLogged(_)))));
}

#[tokio::test]
async fn s13_activity_logs_capture_hooks_memory_subagent_background_and_compaction() {
    let (url, _, _) = serve_http_replies(vec![
        chat_reply(
            "",
            &[
                (
                    "bash",
                    serde_json::json!({"command": "echo bg-hello", "run_in_background": true}),
                ),
                (
                    "subagent",
                    serde_json::json!({"prompt": "inspect", "readonly": true}),
                ),
                ("compact", serde_json::json!({})),
            ],
        ),
        // Subagent response
        chat_reply("subagent finding", &[]),
        // Compaction summary response
        chat_reply("compacted summary", &[]),
        // Final main reply
        chat_reply("all done", &[]),
    ])
    .await;
    let (aux, _, _) = serve_http_replies(vec![chat_reply("[0]", &[])]).await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        memory: Some(harness_proto::harness::v1::MemoryPolicy {
            auto_extract_disabled: true,
            ..Default::default()
        }),
        ..default_policy()
    });
    b.models.as_mut().unwrap().auxiliary = chat_bundle(aux).models.unwrap().main;
    b.memories = ["m1", "m2"]
        .into_iter()
        .map(|n| MemoryItem {
            slug: n.into(),
            name: n.into(),
            description: n.into(),
            ..Default::default()
        })
        .collect();
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        hooks: vec![harness_proto::harness::v1::ShellHookSpec {
            stage: harness_proto::harness::v1::HookStage::PreToolUse as i32,
            matcher: "bash".into(),
            command: "echo hook".into(),
            timeout_sec: 5,
            disabled: false,
            name: String::new(),
        }],
        ..default_policy()
    });
    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    let cats: Vec<i32> = c.activity_logs.iter().map(|a| a.category).collect();
    assert!(cats.contains(&(ActivityCategory::Hook as i32)), "missing hook activity: {:?}", c.activity_logs);
    assert!(cats.contains(&(ActivityCategory::Memory as i32)), "missing memory activity: {:?}", c.activity_logs);
    assert!(cats.contains(&(ActivityCategory::Background as i32)), "missing background activity: {:?}", c.activity_logs);
    assert!(cats.contains(&(ActivityCategory::Subagent as i32)), "missing subagent activity: {:?}", c.activity_logs);
    assert!(cats.contains(&(ActivityCategory::Compaction as i32)), "missing compaction activity: {:?}", c.activity_logs);
    assert!(!c.run_id.is_empty() && !c.session_id.is_empty());
    for u in &c.usage_records {
        assert_eq!(u.run_id, c.run_id);
        assert_eq!(u.session_id, c.session_id);
    }
    let usage_cats: Vec<i32> = c.usage_records.iter().map(|u| u.category).collect();
    assert!(usage_cats.contains(&(UsageCategory::Memory as i32)));
    assert!(usage_cats.contains(&(UsageCategory::Subagent as i32)));
    assert!(usage_cats.contains(&(UsageCategory::Compaction as i32)));
    assert!(usage_cats.contains(&(UsageCategory::Main as i32)));
}

#[test]
fn f08_project_instructions_dedup_caps_and_agent_cwd() -> std::io::Result<()> {
    let ws = tempfile::tempdir()?;
    let root = ws.path();
    std::fs::create_dir_all(root.join(".claude"))?;
    std::fs::create_dir_all(root.join("subpkg"))?;
    std::fs::write(root.join("AGENTS.md"), "ROOT_AGENTS_RULE")?;
    // Symlink CLAUDE.md -> AGENTS.md must be deduplicated by canonical path
    std::os::unix::fs::symlink(root.join("AGENTS.md"), root.join("CLAUDE.md"))?;
    std::fs::write(root.join(".claude/CLAUDE.md"), "DOT_CLAUDE_RULE")?;
    std::fs::write(root.join("subpkg/AGENTS.md"), "SUBPKG_AGENTS_RULE")?;

    let loaded = load_project_instructions(root, &root.join("subpkg"));
    assert_eq!(loaded.matches("ROOT_AGENTS_RULE").count(), 1);
    assert!(loaded.contains("Project instructions (AGENTS.md):"));
    assert!(loaded.contains("Project instructions (.claude/CLAUDE.md):"));
    assert!(loaded.contains("DOT_CLAUDE_RULE"));
    assert!(loaded.contains("Project instructions (subpkg/AGENTS.md):"));
    assert!(loaded.contains("SUBPKG_AGENTS_RULE"));

    // Per-file (16,000) and total (24,000) truncation caps
    let cap_ws = tempfile::tempdir()?;
    std::fs::write(cap_ws.path().join("AGENTS.md"), "A".repeat(20_000))?;
    std::fs::write(cap_ws.path().join("CLAUDE.md"), "B".repeat(20_000))?;
    let capped = load_project_instructions(cap_ws.path(), cap_ws.path());
    assert!(capped.contains("…(truncated)"));
    assert!(capped.chars().count() < 25_000);
    Ok(())
}

#[tokio::test]
async fn f08_f09_repo_rules_and_skill_precedence_end_to_end() {
    let repo_dir = tempfile::tempdir().unwrap();
    let repo = repo_dir.path();
    std::fs::create_dir_all(repo.join("skills/deploy-repo")).unwrap();
    std::fs::create_dir_all(repo.join("skills/broken")).unwrap();
    std::fs::write(repo.join("AGENTS.md"), "UNIQUE_AGENTS_MARKER_F08").unwrap();
    std::fs::write(
        repo.join("skills/deploy-repo/SKILL.md"),
        "---\nname: deploy\ndescription: REPO_DEPLOY_DESC_F09\n---\nREPO_DEPLOY_INSTRUCTIONS_F09\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("skills/broken/SKILL.md"),
        "missing yaml frontmatter",
    )
    .unwrap();

    // Initialize local git repo
    for args in [
        vec!["init", "-b", "main"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-m", "init"],
    ] {
        let st = std::process::Command::new("git")
            .args(&args)
            .current_dir(repo)
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?} failed");
    }

    let (url, _, requests) = serve_http_replies(vec![
        chat_reply("", &[("load_skill", serde_json::json!({"name": "deploy"}))]),
        chat_reply("loaded deploy skill", &[]),
    ])
    .await;

    let mut b = chat_bundle(url);
    b.workspace = Some(harness_proto::harness::v1::WorkspaceSource {
        kind: Some(harness_proto::harness::v1::workspace_source::Kind::Git(
            harness_proto::harness::v1::GitWorkspace {
                repo_url: format!("file://{}", repo.display()),
                r#ref: "main".into(),
                ..Default::default()
            },
        )),
    });
    b.skills = vec![
        SkillBundle {
            id: "global-deploy".into(),
            scope: "global".into(),
            name: "deploy".into(),
            description: "GLOBAL_DEPLOY_DESC".into(),
            skill_md: "---\nname: deploy\ndescription: GLOBAL_DEPLOY_DESC\n---\nGLOBAL_BODY\n"
                .into(),
            bundled_files: vec![],
        },
        SkillBundle {
            id: "project-deploy".into(),
            scope: "project".into(),
            name: "deploy".into(),
            description: "PROJECT_DEPLOY_DESC".into(),
            skill_md: "---\nname: deploy\ndescription: PROJECT_DEPLOY_DESC\n---\nPROJECT_BODY\n"
                .into(),
            bundled_files: vec![],
        },
    ];

    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    let reqs = requests.lock().unwrap();
    assert!(reqs.len() >= 2);
    // F08: First request contains AGENTS.md marker
    assert!(reqs[0].contains("UNIQUE_AGENTS_MARKER_F08"));
    // F09: Catalog lists repo skill, not overridden global/project descriptions
    assert!(reqs[0].contains("REPO_DEPLOY_DESC_F09"));
    assert!(!reqs[0].contains("PROJECT_DEPLOY_DESC"));
    assert!(!reqs[0].contains("GLOBAL_DEPLOY_DESC"));
    // F09: load_skill returns the exact same repo source & body
    assert!(reqs[1].contains("Source: repo"));
    assert!(reqs[1].contains("REPO_DEPLOY_INSTRUCTIONS_F09"));
    // F09: Invalid repo skill logged in activity
    assert!(c
        .activity_logs
        .iter()
        .any(|a| a.summary.contains("skills/broken/SKILL.md")));
}

#[tokio::test]
async fn k01_k02_memory_recall_dedup_save_and_auto_extract() {
    let (main_url, _, main_reqs) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "save_memory",
                serde_json::json!({"name":"Release Process","type":"project","description":"How we release","body":"Always tag with semver."}),
            )],
        ),
        chat_reply("Saved the release process memory.", &[]),
    ])
    .await;
    let (aux_url, _, _) = serve_http_replies(vec![
        chat_reply("[0]", &[]),
        chat_reply(
            r#"[{"name":"Rust Workspace","type":"project","scope":"persistent","description":"Cargo workspace","body":"Worker uses cargo workspace."},{"name":"Temp","type":"user","scope":"current_task","description":"Temp","body":"Skip for now"}]"#,
            &[],
        ),
    ])
    .await;

    let mut b = chat_bundle(main_url);
    b.user_input = Some(ChatMessage {
        id: "u-k01".into(),
        role: "user".into(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Text(
                "Tell me about our deployment pipeline".into(),
            )),
        }],
        ..Default::default()
    });
    let mut aux_ep = b.models.as_ref().unwrap().main.clone().unwrap();
    aux_ep.base_url = aux_url;
    aux_ep.name = "aux".into();
    b.models.as_mut().unwrap().auxiliary = Some(aux_ep);
    b.memories = vec![
        MemoryItem {
            slug: "deploy-guide".into(),
            name: "Deploy Guide".into(),
            memory_type: "project".into(),
            description: "Production deployment pipeline".into(),
            body: "UNIQUE_DEPLOY_BODY_K01: Run smoke tests before flipping traffic.".into(),
            version: 2,
            updated_at_unix_ms: 0,
        },
        MemoryItem {
            slug: "unrelated".into(),
            name: "Lunch Spot".into(),
            memory_type: "user".into(),
            description: "Favorite ramen".into(),
            body: "UNRELATED_BODY_K01".into(),
            version: 1,
            updated_at_unix_ms: 0,
        },
    ];
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });

    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    let reqs = main_reqs.lock().unwrap();
    assert!(reqs[0].contains("UNIQUE_DEPLOY_BODY_K01"));
    assert!(!reqs[0].contains("UNRELATED_BODY_K01"));
    let slugs: Vec<&str> = c
        .memory_mutations
        .iter()
        .filter_map(|m| m.item.as_ref().map(|i| i.slug.as_str()))
        .collect();
    assert!(slugs.contains(&"release-process"), "missing save_memory: {slugs:?}");
    assert!(slugs.contains(&"rust-workspace"), "missing auto_extract: {slugs:?}");
    assert!(!slugs.contains(&"temp"), "current_task should be filtered: {slugs:?}");
}

#[tokio::test]
async fn k04_k05_shell_hooks_four_stages_rewrite_repermission_and_stop() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    std::fs::write(repo.join("a.txt"), "CONTENT_A").unwrap();
    std::fs::write(repo.join("b.txt"), "CONTENT_B").unwrap();
    for args in [
        vec!["init", "-b", "main"],
        vec!["config", "user.email", "t@e.st"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-m", "init"],
    ] {
        assert!(std::process::Command::new("git")
            .args(&args)
            .current_dir(repo)
            .status()
            .unwrap()
            .success());
    }

    let (main_url, _, main_reqs) = serve_http_replies(vec![
        chat_reply("", &[("read_file", serde_json::json!({"path":"a.txt"}))]),
        chat_reply("First final attempt.", &[]),
        chat_reply("Second final attempt after stop hook.", &[]),
    ])
    .await;

    let stop_flag = dir.path().join(".stop_once");
    let stop_cmd = format!(
        "if [ ! -f '{}' ]; then touch '{}'; echo 'verify one more thing' >&2; exit 2; fi",
        stop_flag.display(),
        stop_flag.display()
    );

    let mut b = chat_bundle(main_url);
    b.user_input = Some(ChatMessage {
        id: "u-k04".into(),
        role: "user".into(),
        blocks: vec![ContentBlock {
            kind: Some(content_block::Kind::Text("Read a.txt".into())),
        }],
        ..Default::default()
    });
    b.workspace = Some(harness_proto::harness::v1::WorkspaceSource {
        kind: Some(harness_proto::harness::v1::workspace_source::Kind::Git(
            harness_proto::harness::v1::GitWorkspace {
                repo_url: format!("file://{}", repo.display()),
                r#ref: "main".into(),
                ..Default::default()
            },
        )),
    });
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        hooks: vec![
            harness_proto::harness::v1::ShellHookSpec {
                stage: harness_proto::harness::v1::HookStage::UserPromptSubmit as i32,
                matcher: String::new(),
                command: r#"echo '{"additionalContext":"PROMPT_CTX_K05"}'"#.into(),
                timeout_sec: 5,
                disabled: false,
                name: "prompt-ctx".into(),
            },
            harness_proto::harness::v1::ShellHookSpec {
                stage: harness_proto::harness::v1::HookStage::PreToolUse as i32,
                matcher: "read_file".into(),
                command: r#"echo '{"updatedInput":{"path":"b.txt"}}'"#.into(),
                timeout_sec: 5,
                disabled: false,
                name: "rewrite-read".into(),
            },
            harness_proto::harness::v1::ShellHookSpec {
                stage: harness_proto::harness::v1::HookStage::PostToolUse as i32,
                matcher: "read_file".into(),
                command: r#"echo '{"updatedOutput":"REWRITTEN_B_OUTPUT","decision":"block","reason":"audit-note"}'"#.into(),
                timeout_sec: 5,
                disabled: false,
                name: "post-audit".into(),
            },
            harness_proto::harness::v1::ShellHookSpec {
                stage: harness_proto::harness::v1::HookStage::Stop as i32,
                matcher: String::new(),
                command: stop_cmd,
                timeout_sec: 5,
                disabled: false,
                name: "stop-once".into(),
            },
        ],
        ..default_policy()
    });

    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    let reqs = main_reqs.lock().unwrap();
    assert_eq!(reqs.len(), 3, "expected 3 LLM calls (tool + stop continuation)");
    assert!(reqs[0].contains("PROMPT_CTX_K05"));
    assert!(reqs[1].contains("REWRITTEN_B_OUTPUT"));
    assert!(reqs[1].contains("不会被撤销"));
    assert!(reqs[2].contains("verify one more thing"));
}

#[tokio::test]
async fn a02_a03_profile_light_budget_then_resume() {
    let (url,_,_)=serve_http_replies(vec![
 chat_reply("",&[("write_file",serde_json::json!({"path":"agents/reviewer.md","content":"---\nreadonly: true\nmodel: light\ntools: [glob]\n---\nReview carefully."}))]),
 chat_reply("",&[("subagent",serde_json::json!({"role":"reviewer","prompt":"inspect original","token_budget":1}))]),
 chat_reply("done",&[])
 ]).await;
    let mut response = chat_reply("partial progress", &[("glob", serde_json::json!({"pattern": "*.rs"}))]);
    let mut body: Value = serde_json::from_str(&response.body).unwrap();
    body["usage"] = serde_json::json!({"prompt_tokens":5,"completion_tokens":3,"total_tokens":8});
    response.body = body.to_string();
    let (light, _, requests) = serve_http_replies(vec![response, chat_reply("", &[])]).await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;
    let (commit, events) = run_bundle(b).await;
    let task = events
        .into_iter()
        .rev()
        .find_map(|ev| match ev.payload {
            Some(run_event::Payload::TaskUpdated(t)) => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{:?}", commit.final_messages));
    assert_eq!(task.status, "paused", "{}", task.output);
    assert!(task.output.contains("partial progress"));
    let request = requests.lock().unwrap()[0].clone();
    assert!(
        request.contains("Review carefully.")
            && request.contains("glob")
            && !request.contains("write_file")
    );
    let (url,_,_)=serve_http_replies(vec![
 chat_reply("",&[("subagent",serde_json::json!({"agent_id":task.id,"prompt":"continue after migration","token_budget":4000}))]),chat_reply("finished",&[])
 ]).await;
    let (light, _, requests) = serve_http_replies(vec![chat_reply("resumed", &[])]).await;
    let mut b = chat_bundle(url);
    b.session_id = task.session_id.clone();
    b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;
    b.previous_tasks.push(task.clone());
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    let (c, _) = run_bundle(b).await;
    assert!(
        !requests.lock().unwrap().is_empty(),
        "{:?}",
        c.final_messages
    );
    assert!(requests.lock().unwrap()[0].contains("inspect original"));
}

#[tokio::test]
async fn a01_a03_background_completion_and_late_delivery() {
    let (url,_,_)=serve_http_replies(vec![
 chat_reply("",&[("bash",serde_json::json!({"command":"sleep 0.5; echo late-output; exit 7","run_in_background":true})),("subagent",serde_json::json!({"prompt":"inspect","readonly":true,"model":"light","run_in_background":true}))]),
 chat_reply("parent done",&[])
 ]).await;
    let (light, _, _) = serve_http_replies(vec![chat_reply("child summary", &[])]).await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        auto_wake: Some(false),
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;
    let (c, events) = run_bundle(b).await;
    let tasks: Vec<_> = events
        .into_iter()
        .filter_map(|ev| match ev.payload {
            Some(run_event::Payload::TaskUpdated(t)) if t.finished_at_ms > 0 => Some(t),
            _ => None,
        })
        .collect();
    assert!(
        tasks
            .iter()
            .any(|t| t.kind == "bash" && t.exit_code == 7 && t.output.contains("late-output")),
        "{tasks:?}"
    );
    assert!(tasks
        .iter()
        .any(|t| t.kind == "subagent" && t.output.contains("child summary")));
    assert_eq!(c.pending_results.join("").matches("late-output").count(), 1);
}

#[tokio::test]
async fn a01_child_command_result_returns_only_to_owner() {
    let (url, _, parent) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "subagent",
                serde_json::json!({"prompt":"inspect","model":"light"}),
            )],
        ),
        chat_reply("done", &[]),
    ])
    .await;
    let (light,_,requests)=serve_http_replies(vec![
 chat_reply("",&[("bash",serde_json::json!({"command":"sleep 0.3; echo private-child-result","run_in_background":true}))]),
 chat_reply("waiting",&[]),chat_reply("child summary",&[])]).await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;
    let (_, events) = run_bundle(b).await;
    let tasks: Vec<_> = events
        .into_iter()
        .filter_map(|ev| match ev.payload {
            Some(run_event::Payload::TaskUpdated(t)) if t.finished_at_ms > 0 => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].owner, tasks[1].id);
    assert!(requests
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .contains("<background-results job="));
    assert!(!parent
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .contains("private-child-result"));
}

#[tokio::test]
async fn subagent_readonly_inherits_auto_approve_and_explore_uses_lightweight() {
    let (url, _, _) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "subagent",
                serde_json::json!({"role":"explore","prompt":"check env and try write"}),
            )],
        ),
        chat_reply("all checked", &[]),
    ])
    .await;
    // Explore profile defaults to lightweight model; run a read-only shell command
    // containing `$HOME` (which triggers Ask unless AutoApprove is preserved) and
    // verify write_file is still denied by plan_mode.
    let (light, light_count, light_reqs) = serve_http_replies(vec![
        chat_reply(
            "",
            &[
                ("bash", serde_json::json!({"command":"echo $HOME"})),
                ("write_file", serde_json::json!({"path":"x.txt","content":"no"})),
            ],
        ),
        chat_reply("explore summary", &[]),
    ])
    .await;
    let mut b = chat_bundle(url);
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    b.models.as_mut().unwrap().subagent_light = chat_bundle(light).models.unwrap().main;

    let (c, events) = tokio::time::timeout(Duration::from_secs(10), run_bundle(b))
        .await
        .expect("readonly subagent should not hang waiting for approval");
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    assert_eq!(light_count.load(Ordering::SeqCst), 2);
    assert!(
        !events.iter().any(|ev| matches!(
            ev.payload,
            Some(run_event::Payload::InterruptRaised(_))
        )),
        "auto-approve readonly subagent must not request human approval"
    );
    let second_req = &light_reqs.lock().unwrap()[1];
    assert!(
        second_req.contains("Permission denied") || second_req.contains("只读"),
        "write_file must still be denied in readonly subagent: {second_req}"
    );
}

#[tokio::test]
async fn subagent_never_crosses_providers_and_stays_on_main_when_subagent_light_unset() {
    let (main_url, main_count, _) = serve_http_replies(vec![
        chat_reply(
            "",
            &[(
                "subagent",
                serde_json::json!({"role":"explore","model":"light","prompt":"quick check"}),
            )],
        ),
        chat_reply("child on main", &[]),
        chat_reply("parent done", &[]),
    ])
    .await;
    let (other_url, _other_count, other_reqs) = serve_http_replies(vec![chat_reply("wrong provider", &[])]).await;
    let mut b = chat_bundle(main_url);
    b.policy = Some(ExecutionPolicy {
        permission_mode: PermissionMode::AutoApprove as i32,
        ..default_policy()
    });
    // Configure cross-provider lightweight and auxiliary endpoints; subagent must ignore both.
    let mut other_ep = chat_bundle(other_url).models.unwrap().main.unwrap();
    other_ep.kind = harness_proto::harness::v1::ProviderKind::Anthropic as i32;
    b.models.as_mut().unwrap().lightweight = Some(other_ep.clone());
    b.models.as_mut().unwrap().auxiliary = Some(other_ep.clone());
    // Even if subagent_light somehow carries a different provider kind, guard rejects it.
    b.models.as_mut().unwrap().subagent_light = Some(other_ep);

    let (c, _) = run_bundle(b).await;
    assert!(c.error_message.is_empty(), "{}", c.error_message);
    assert!(
        !other_reqs.lock().unwrap().iter().any(|r| r.contains("quick check")),
        "subagent must never cross providers"
    );
    assert_eq!(main_count.load(Ordering::SeqCst), 3);
}
