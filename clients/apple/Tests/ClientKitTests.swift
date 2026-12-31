import CoreGraphics
import Foundation
import ImageIO

@main
struct ClientKitTestRunner {
    static func testControlVersions() {
        let local = ClusterVersion(
            status: UpdateStatusDTO(currentVersion: "v0.1.10", latestVersion: "control-v0.1.10"),
            buildVersion: "0.1.9"
        )
        let remote = ClusterVersion(
            status: UpdateStatusDTO(currentVersion: "0.1.9", latestVersion: "v0.1.10"),
            buildVersion: ""
        )
        assert(local.current == "0.1.10" && local.isUpToDate && local.updateTarget == nil)
        assert(!remote.isUpToDate && remote.updateTarget == "0.1.10")
        assert(ClusterVersion.newest(["v0.1.9", "control-v0.1.10", "dev"]) == "0.1.10")
        assert(ClusterVersion.newest(["", "dev"]) == nil)

        let ahead = ClusterVersion(status: UpdateStatusDTO(latestVersion: "0.1.10"), buildVersion: "v0.1.11")
        assert(ahead.isUpToDate && ahead.updateTarget == nil)
        let unknown = ClusterVersion(status: UpdateStatusDTO(latestVersion: "0.1.10"), buildVersion: "dev")
        assert(!unknown.isUpToDate && unknown.updateTarget == nil)
        let unchecked = ClusterVersion(status: nil, buildVersion: "0.1.9")
        assert(!unchecked.isUpToDate && unchecked.updateTarget == nil)
    }

    static func testEndpointWorkerUpdates() throws {
        let decoder = JSONDecoder()
        let localNodes = try decoder.decode([WorkerNodeInfoDTO].self, from: Data(#"""
            [{"workerId":"shared","hostname":"local","online":true},{"workerId":"local-only","online":false}]
            """#.utf8))
        var local = EndpointWorkerUpdates()
        var remote = EndpointWorkerUpdates()
        local.apply(try decoder.decode(CheckWorkerUpdatesResponseDTO.self, from: Data(#"""
            {"latestVersion":"1.2.0","workers":[{"workerId":"shared","currentVersion":"1.0.0"},{"workerId":"updating"}]}
            """#.utf8)))
        remote.apply(try decoder.decode(CheckWorkerUpdatesResponseDTO.self, from: Data(#"""
            {"latestVersion":"2.1.0","workers":[{"workerId":"shared","currentVersion":"2.0.0","online":true}]}
            """#.utf8)))
        let result = try decoder.decode([WorkerUpdateEntryDTO].self, from: Data(#"""
            [{"workerId":"shared","currentVersion":"1.0.0","status":{"phase":"UPDATE_PHASE_DOWNLOADING"}}]
            """#.utf8))
        local.merge(result)
        let rows = local.rows(for: localNodes, targetWorkerID: "offline-target")
        assert(rows.map(\.id) == ["local-only", "offline-target", "shared", "updating"])
        assert(!rows[1].online && rows[2].online && rows[2].worker?.hostname == "local")
        assert(rows[2].entry?.currentVersion == "1.0.0" && local.hasActiveUpdates)
        let other = remote.rows(for: [])
        assert(other.count == 1 && other[0].online && other[0].entry?.currentVersion == "2.0.0")
        assert(!remote.hasActiveUpdates && remote.latestVersion == "2.1.0")
        let worker = ClusterVersion(worker: other[0], latestVersion: remote.latestVersion)
        assert(worker.updateTarget == "2.1.0" && !worker.isUpToDate)
        let installed = ClusterVersion(worker: other[0], latestVersion: "worker-v2.0.0")
        assert(installed.isUpToDate && installed.updateTarget == nil)
        let unchecked = ClusterVersion(worker: other[0], latestVersion: "")
        assert(!unchecked.isUpToDate && unchecked.updateTarget == nil)
        let missing = ClusterVersion(worker: rows[1], latestVersion: local.latestVersion)
        assert(!missing.isUpToDate && missing.updateTarget == nil)

        let node = try decoder.decode(WorkerNodeInfoDTO.self, from: Data(#"""
            {"workerId":"node","version":"v0.1.9","updateStatus":{"latestVersion":"0.1.9"}}
            """#.utf8))
        let row = EndpointWorkerUpdates.Row(id: node.id, worker: node)
        assert(ClusterVersion(worker: row, latestVersion: "worker-v0.1.10").updateTarget == "0.1.10")
        assert(ClusterVersion(worker: row, latestVersion: "").isUpToDate)
        assert(ClusterVersion(worker: row, latestVersion: "0.1.8").isUpToDate)

        remote.failure = (.update(workerID: other[0].id, target: "2.1.0"), "update failed")
        assert(remote.checkError == nil && remote.displayStatus(for: other[0])?.phase == .failed)
        assert(remote.displayStatus(for: row) == row.status)
        remote.failure = (.check, "check failed")
        assert(remote.checkError == "check failed" && remote.displayStatus(for: other[0]) == other[0].status)

        local.apply(try decoder.decode(CheckWorkerUpdatesResponseDTO.self, from: Data(#"{"workers":[]}"#.utf8)))
        assert(!local.hasActiveUpdates && local.latestVersion == "1.2.0" && local.rows(for: []).isEmpty)
    }

    static func testTurnPresentation() throws {
        func event(_ json: String) throws -> RunEventDTO {
            try JSONDecoder().decode(RunEventDTO.self, from: Data(json.utf8))
        }
        let round = try event(#"{"statusChanged":{"status":"RUN_STATUS_RUNNING","detail":"正在思考与执行 (第 13 轮)…","round":13}}"#)
        assert(TurnPhase.change(for: round)?.label(round: 13, maxRounds: 0) == "正在思考 (第 13 轮)…")
        let thinking = try event(#"{"streamDelta":{"messageId":"a","thinking":"..."}}"#)
        let text = try event(#"{"streamDelta":{"messageId":"a","text":"answer"}}"#)
        let tool = try event(#"{"streamDelta":{"messageId":"a","toolStart":{"toolUseId":"t","toolName":"glob"}}}"#)
        let args = try event(#"{"streamDelta":{"messageId":"a","toolInput":{"toolUseId":"t","partialJson":"{}"}}}"#)
        let approval = try event(#"{"statusChanged":{"status":"RUN_STATUS_WAITING_APPROVAL"}}"#)
        let compact = try event(#"{"statusChanged":{"status":"RUN_STATUS_RUNNING","detail":"正在压缩上下文…"}}"#)
        assert([thinking, tool, args, text, approval, compact].map(TurnPhase.change) == [.thinking, .executing, .executing, .thinking, nil, nil])
        assert(TurnPhase.executing.label(round: 2, maxRounds: 5) == "正在执行 (第 2/5 轮)…")

        let record = try JSONDecoder().decode(RunRecordDTO.self, from: Data(#"{"startedAtUnixMs":"10000","finishedAtUnixMs":341000}"#.utf8))
        let start = Date(timeIntervalSince1970: Double(record.startedAtUnixMs) / 1000)
        let end = Date(timeIntervalSince1970: Double(record.finishedAtUnixMs) / 1000)
        assert(TurnTimeline.elapsed(-1) == "00:00:00" && TurnTimeline.elapsed(3601) == "01:00:01")
        var timeline = TurnTimeline()
        var question = ChatMessageDTO(id: "q", blocks: [.textBlock("问题")])
        question.createdAtUnixMs = 10_000
        let use = ChatMessageDTO(id: "use", role: "assistant", blocks: [.init(toolUse: ToolUseDTO())])
        let result = ChatMessageDTO(id: "result", blocks: [.init(toolResult: ToolResultDTO(toolUseId: "t", content: "output"))])
        var appended = try event("{}")
        appended.messageAppended = use
        assert(TurnPhase.change(for: appended) == .executing)
        appended.messageAppended = result
        assert(TurnPhase.change(for: appended) == .thinking)
        var answer = ChatMessageDTO(id: "a", role: "assistant", blocks: [.textBlock("回答")])
        answer.createdAtUnixMs = 338_000
        let original = [question, use, result, answer]
        assert(timeline.rows(for: original, running: true, details: false).map(\.id) == ["q"])
        assert(timeline.rows(for: original, running: true, details: true).last?.totalSeconds == nil)
        assert(timeline.rows(for: original, running: false, details: false).last?.totalSeconds == 328)
        timeline.finish(messageID: answer.id, from: start, to: end)
        let completed = timeline.rows(for: original, running: false, details: false)
        assert(completed.map(\.id) == ["q", "a"] && completed.last?.isReply == true)
        assert(TurnTimeline.elapsed(completed.last!.totalSeconds!) == "00:05:31")
        assert(timeline.rows(for: original, running: false, details: true).map(\.id) == original.map(\.id))

        var summary = ChatMessageDTO(id: "s", blocks: [.textBlock("[Context compacted]\n摘要")], synthetic: true)
        summary.compactedRequest = "问题"
        let receipt = "上下文压缩完成（用时 3 秒）"
        assert(timeline.compact(before: original, after: [summary, answer], receipt: receipt))
        var second = summary
        second.id = "s2"
        let nextQuestion = ChatMessageDTO(id: "q2", blocks: [.textBlock("下一问")])
        let nextAnswer = ChatMessageDTO(id: "a2", role: "assistant", blocks: [.textBlock("下一答")])
        let next = [summary, answer, nextQuestion, nextAnswer]
        for details in [false, true] {
            let rows = timeline.rows(for: next, running: false, details: details)
            assert(rows.map(\.id) == ["q", "a", "q2", "a2"])
            assert(rows[1].totalSeconds == 331 && rows[1].receipts == [receipt] && rows.last?.receipts == [])
        }
        assert(!timeline.compact(before: next, after: next, receipt: receipt))
        assert(timeline.compact(before: next, after: [second], receipt: receipt))
        let repeated = timeline.rows(for: [second], running: false, details: false)
        assert(repeated.map(\.id) == ["q", "a", "q2", "a2"] && repeated[1].receipts == [receipt] && repeated.last?.receipts == [receipt])
        var third = summary
        third.id = "s3"
        assert(timeline.compact(before: [second], after: [third], receipt: "再次压缩完成"))
        let twice = timeline.rows(for: [third], running: false, details: true)
        assert(twice.last?.receipts == [receipt, "再次压缩完成"] && twice.count == 4)
        assert(timeline.rows(for: [nextQuestion], running: true, details: false).map(\.id) == ["q2"])

        // Synthetic messages between turns or trailing a reply must not hide the previous answer.
        let syntheticCtx = ChatMessageDTO(id: "syn1", blocks: [.textBlock("<runtime-context>ctx</runtime-context>")], synthetic: true)
        let syntheticTail = ChatMessageDTO(id: "syn2", blocks: [.textBlock("<runtime-note>note</runtime-note>")], synthetic: true)
        let multiTurnWithSynthetic = [question, use, result, answer, syntheticCtx, nextQuestion, nextAnswer, syntheticTail]
        let freshTimeline = TurnTimeline()
        let runningSecondTurn = freshTimeline.rows(for: [question, use, result, answer, syntheticCtx, nextQuestion], running: true, details: false)
        assert(runningSecondTurn.map(\.id) == ["q", "a", "q2"] && runningSecondTurn[1].isReply == true)
        let finishedMulti = freshTimeline.rows(for: multiTurnWithSynthetic, running: false, details: false)
        assert(finishedMulti.map(\.id) == ["q", "a", "q2", "a2"] && finishedMulti[1].isReply == true && finishedMulti[3].isReply == true)
        assert(TurnTimeline.latestReplyID(in: multiTurnWithSynthetic) == "a2")
        print("Turn phase, total duration and chronological compaction tests passed!")
    }

    @MainActor
    static func testModelAlignment() async throws {
        typealias Snapshot = ModelAlignment.Snapshot
        var a = ModelProfileDTO(id: "shared", name: "主模型", isDefault: true)
        a.hasApiKey = true
        a.maskedApiKey = "sk-***"
        var b = a
        b.name = "改名"
        b.isDefault = false
        b.temperature = 0.4
        b.extraHeaders = ["X-Project": "demo"]
        b.compactionModel = "small"
        b.subagentLightModel = "light"
        var x = ModelProfileDTO(id: "x", name: "独立创建", kind: .chatGPT)
        x.oauthEmail = "local@example.com"
        x.oauthConnected = true
        x.oauthPlanUsageEnabled = true
        x.oauthExpiresAtUnixMs = 123
        var y = x
        y.id = "y"
        y.isDefault = true
        y.model = "other"
        let unique = ModelProfileDTO(id: "extra", name: "第三端独有")
        var db = ["A": [a, x], "B": [b, y], "C": [unique]]
        func snapshots() -> [Snapshot] { db.keys.sorted().map { Snapshot(endpointID: $0, profiles: db[$0]!) } }
        var plan = try ModelAlignment(snapshots())
        assert(plan.groups.count == 3 && plan.groups.filter(\.conflict).count == 2)
        assert(plan.targets == nil && plan.defaults.count == 2)
        plan.choices["shared"] = "B"
        plan.choices["x"] = "A"
        assert(plan.targets == nil)
        plan.defaultID = "x"
        let targets = plan.targets!
        assert(targets[0].changes.first?.isDefault == true)
        assert(targets[1].expected.profiles.contains { $0.id == "y" && $0.model == x.model && $0.isDefault })
        assert(targets[2].changes.contains { $0.id == "shared" && $0.extraHeaders == b.extraHeaders && $0.subagentLightModel == "light" })
        assert(targets.flatMap(\.changes).allSatisfy {
            !$0.hasApiKey && $0.maskedApiKey.isEmpty && !$0.oauthConnected && $0.oauthEmail.isEmpty
                && !$0.oauthPlanUsageEnabled && $0.oauthExpiresAtUnixMs == 0
        })

        // A change on the last endpoint invalidates the whole preview before the first write.
        db["C"]![0].stream.toggle()
        do {
            _ = try await plan.synchronize(read: { db[$0]! }, write: { _, _ in assertionFailure("stale write") })
            assertionFailure("stale preview accepted")
        } catch is ModelAlignment.Issue {}
        db["C"] = [unique]
        let failed = try await plan.synchronize(read: { db[$0]! }) { id, _ in
            if id == "A" { throw URLError(.notConnectedToInternet) }
            // Ignore the other writes to test read-back verification.
        }
        assert(failed.count == 3 && failed.allSatisfy { $0.error != nil })

        let results = try await plan.synchronize(read: { db[$0]! }) { id, profile in
            db[id]!.removeAll { $0.id == profile.id }
            db[id]!.append(profile)
        }
        assert(results.allSatisfy { $0.error == nil })
        assert(db.values.allSatisfy { $0.count == 3 && $0.filter(\.isDefault).count == 1 })
        // Server-local credential metadata and list order must not generate new changes.
        db["C"]![0].oauthReauthRequired = true
        db["C"]![0].maskedApiKey = "different"
        db["C"]!.reverse()
        let repeated = try ModelAlignment(snapshots())
        assert(repeated.targets?.allSatisfy { $0.changes.isEmpty } == true)
        let duplicateNames = try ModelAlignment([Snapshot(endpointID: "A", profiles: [x, y]), Snapshot(endpointID: "B", profiles: [])])
        assert(duplicateNames.groups.count == 2 && duplicateNames.targets?[1].changes.count == 2)

        var moved = x
        moved.baseUrl = "https://other.example.com"
        let auth = ["A": [x], "B": [moved]]
        var redirected = try ModelAlignment(auth.map { Snapshot(endpointID: $0.key, profiles: $0.value) })
        redirected.choices[x.id] = "B"
        do {
            _ = try await redirected.synchronize(read: { auth[$0]! }, write: { _, _ in assertionFailure("OAuth redirect") })
            assertionFailure("redirected an active OAuth session")
        } catch is ModelAlignment.Issue {}
        print("Multi-endpoint model alignment tests passed!")
    }

    static func testTodoOutcomes() throws {
        let decoder = JSONDecoder()
        let legacy = try decoder.decode(TodoItemDTO.self, from: Data(#"{"status":2}"#.utf8))
        assert(legacy.display(running: true, run: .running) == .active)
        assert(legacy.display(running: false, run: .completed) == .unverified)
        assert(legacy.display(running: true, run: .paused) == .paused)
        assert(legacy.display(running: false, run: .cancelled) == .cancelled)
        assert(legacy.display(running: false, run: .failedWorkerLost) == .failed)
        let event = try decoder.decode(RunEventDTO.self, from: Data(#"""
        {"todosUpdated":{"todos":[
          {"status":3,"source":"github","toolUseId":"r","attempt":2,"target":"release"},
          {"status":1,"outcome":"blocked","reason":"denied"},
          {"status":1,"outcome":"waiting"},{"status":1},{"status":1,"outcome":"failed"}
        ]}}
        """#.utf8))
        let todos = event.todosUpdated!.todos!
        assert(todos.map { $0.display(running: false, run: .completed) } == [.done, .blocked, .waiting, .pending, .failed])
        assert(todos[0].toolUseId == "r" && todos[0].source == "github" && todos[0].attempt == 2)
        assert(todos[0].target == "release" && todos[1].reason == "denied")
        print("Todo outcome and legacy display tests passed!")
    }

    static func testQueueNotice() throws {
        let event = try JSONDecoder().decode(RunEventDTO.self, from: Data(#"""
        {"runId":"waiting","statusChanged":{"status":"RUN_STATUS_QUEUED","detail":"指定工作节点离线，节点可用后将自动执行"}}
        """#.utf8))
        assert(!RunStreamSupport.isKeepalive(event) && !RunStreamSupport.isTerminalEvent(event))
        assert(RunStreamSupport.advanceSeq(0, with: event) == 0)
        let change = event.statusChanged!
        assert(change.status.queueNotice(detail: change.detail!) == "指定工作节点离线，节点可用后将自动执行")
        assert(RunStatusDTO.queued.queueNotice(detail: "排队中")!.contains("自动执行"))
        for status in [RunStatusDTO.materializing, .running, .cancelled, .completed] {
            assert(status.queueNotice(detail: change.detail!) == nil)
        }
    }

    static func main() async throws {
        try testQueueNotice()
        try testTodoOutcomes()
        try await testModelAlignment()
        try testTurnPresentation()
        testControlVersions()
        try testEndpointWorkerUpdates()
        let board = try JSONDecoder().decode(ProjectBoard.self, from: Data(#"{"tasks":[{"id":"t","subject":"test","owner":"dev","worktree":"tree","description":"","status":"running","level":1,"blockedBy":["a"]}],"plans":[{"id":"p","name":"dev","task":"t","body":"test","status":"pending","version":2,"feedback":""}]}"#.utf8))
        assert(board.tasks?.first?.blockedBy == ["a"] && board.plans?.first?.version == 2)
        let schedule = try JSONDecoder().decode(ProjectBoard.self, from: Data(#"{"rules":[{"id":"a","prompt":"check","mode":"session","session":"s","model":"","worker":"w","selector":"","template":"","cron":"0 9 * * *","timezone":"UTC","enabled":true,"recurring":false,"durable":true}],"runs":[{"id":"r","rule":"a","prompt":"check","mode":"session","session":"s","status":"COMPLETED","summary":"done","error":"","manual":true,"done":true,"at":12345,"input":12,"output":6}]}"#.utf8))
        assert(schedule.rules?.first?.target == "w" && schedule.runs?.first?.output == 6)
        let cronPayload = try JSONEncoder().encode(BoardInput(id: "a", recurring: false, durable: false))
        let cron = try JSONSerialization.jsonObject(with: cronPayload) as? [String: Any]
        assert(cron?["recurring"] as? Bool == false && cron?["durable"] as? Bool == false)
        let rejection = try JSONEncoder().encode(BoardInput(request_id: "p", approve: false))
        let review = try JSONSerialization.jsonObject(with: rejection) as? [String: Any]
        assert(review?["request_id"] as? String == "p" && review?["approve"] as? Bool == false)
        let update = try JSONDecoder().decode(RunEventDTO.self, from: Data(#"{"taskUpdated":{"sessionId":"s","runId":"r","id":"a","startedAtMs":"120","kind":"subagent","status":"running","steps":["glob"]}}"#.utf8))
        assert(update.taskUpdated?.startedAtMs == 120 && update.taskUpdated?.steps == ["glob"] && update.taskUpdated?.finishedAtMs == 0)
        try await testArtifactDownload()
        try testDesktopFeatures()
        try testS10ToS13SessionAndActivityFeatures()
        try testF10SkillsDocumentBundledFilesAndImport()
        try testK01ToK05MemoryAndHooksDTOsAndValidation()
        var policy = ExecutionPolicyDTO(goalBlockLimit: 3, goalPaused: false)
        policy.toolFeatures = ToolFeaturePolicyDTO(mcpEnabled: false, subagentEnabled: false)
        assert(policy.explicitZeroFields?.contains("goal_paused") == true)
        let submission = SubmitTurnRequestDTO(projectId: "p", sessionId: "s", evaluatorModelProfileId: "judge", auxiliaryModelProfileId: "aux", policyOverride: policy)
        let payload = try JSONEncoder().encode(submission)
        let decodedSubmission = try JSONDecoder().decode(SubmitTurnRequestDTO.self, from: payload)
        assert(decodedSubmission.auxiliaryModelProfileId == "aux" && decodedSubmission.policyOverride == policy)
        let reviewed = try JSONDecoder().decode(SessionDetailDTO.self, from: Data(#"{"goalReviews":["met"]}"#.utf8))
        assert(reviewed.goalReviews == ["met"])
        try testF01ToF05ModelsAndVision()
        try testX03X04BrowserAndToolFeatures()
        testBrowserTakeoverInput()
        try testX01X02AcpModelsRoundtrip()
        try testBatch2UsageReconciliationAndDTOs()
        try testRelayStreamAndQuicDefaultDisabled()
        try testNatPunchStunCodecAndDTO()
        try testBrowserDeltaCodecCompositorAndStats()
        testBrowserPathQuality()
        try testBrowserLocalAuthProxyCodecAndCookies()
        try testDiagnosticsExportAndBundle()
        // 1. Verify Connect v1 5-byte streaming envelope round-trip across arbitrary byte boundaries.
        let eventJSON = """
        {"runId":"run-42","sessionId":"sess-7","seq":"12","timestampUnixMs":"1734500000000","streamDelta":{"messageId":"msg-1","text":"Hello HarnessGroup"}}
        """.data(using: .utf8)!
        let frame1 = ConnectEnvelopeParser.encodeEnvelope(flags: 0x00, payload: eventJSON)
        let endFrame = ConnectEnvelopeParser.encodeEnvelope(flags: 0x02, payload: Data("{}".utf8))

        var combined = Data()
        combined.append(frame1)
        combined.append(endFrame)

        var parser = ConnectEnvelopeParser()
        for b in combined {
            parser.appendByte(b)
        }

        guard let f1 = parser.nextFrame() else {
            fatalError("Expected frame 1")
        }
        assert(f1.flags == 0x00, "Expected data frame flags=0")
        let decoded = try JSONDecoder().decode(RunEventDTO.self, from: f1.payload)
        assert(decoded.runId == "run-42")
        assert(decoded.seq == 12, "Expected string-encoded uint64 seq=12 to decode cleanly")
        assert(decoded.streamDelta?.text == "Hello HarnessGroup")

        guard let f2 = parser.nextFrame() else {
            fatalError("Expected end-of-stream frame 2")
        }
        assert(f2.flags == 0x02, "Expected EndStreamResponse flags=0x02")
        assert(parser.nextFrame() == nil)

        // 2. Verify ProtoJSON enum tolerance (both string name and numeric value).
        let sysJSON = """
        {"apiVersion":"v1.0.0","mode":"ENDPOINT_MODE_CONTROL_PLANE","os":"darwin","arch":"arm64","onlineWorkers":3}
        """.data(using: .utf8)!
        let sys = try JSONDecoder().decode(SystemInfoDTO.self, from: sysJSON)
        assert(sys.mode == .controlPlane)
        assert(sys.onlineWorkers == 3)

        let skill = try JSONDecoder().decode(SkillBundleDTO.self, from: Data(#"{"id":"sk1","name":"review","skillMd":"Review changes"}"#.utf8))
        assert(skill.description.isEmpty && skill.skillMd == "Review changes")

        // Editing a model must preserve advanced options and the proto3 default for stream.
        let modelJSON = """
        {"id":"model","name":"test","maxTokens":2048,"useMaxCompletionTokens":true,
         "temperature":0.3,"extraHeaders":{"X-Test":"abc"},"reasoningEffort":"REASONING_EFFORT_MEDIUM"}
        """
        let model = try JSONDecoder().decode(ModelProfileDTO.self, from: Data(modelJSON.utf8))
        assert(!model.stream && model.useMaxCompletionTokens && model.maxTokens == 2048)
        assert(model.temperature == 0.3 && model.extraHeaders?["X-Test"] == "abc")
        assert(model.reasoningEffort == "REASONING_EFFORT_MEDIUM")
        let roundTrip = try JSONDecoder().decode(ModelProfileDTO.self, from: JSONEncoder().encode(model))
        assert(roundTrip == model)

        try testModelCatalog()
        try testCompactionModelSettings()
        try testRuntimeSettings()
        try testProjectPolicyAndMcp()
        try testCompactDisplayAndGitHubAppDTO()
        let usage = try JSONDecoder().decode([UsageRecordDTO].self, from: Data(#"[{"usage":{"inputTokens":"42"}},{"category":"USAGE_CATEGORY_MAIN"},{"category":"USAGE_CATEGORY_COMPACTION","usage":{"outputTokens":"15"}},{"category":3},{"category":2}]"#.utf8))
        precondition(usage.filter(\.isMain).count == 2 && usage.filter(\.isCompaction).count == 2)
        precondition(usage.filter(\.isCompaction).first?.usage.outputTokens == 15)
        var compactSession = try JSONDecoder().decode(SessionDetailDTO.self, from: Data(#"{"messages":[{"synthetic":true,"role":"user","blocks":[{"text":"[Manual compact]\n摘要"}]}],"usageRecords":[{"usage":{"inputTokens":10000,"outputTokens":900,"cacheReadTokens":500}},{"category":3,"usage":{"inputTokens":9800,"outputTokens":15}}]}"#.utf8))
        let after = ConversationUsage(compactSession)
        precondition(after.estimated && after.input == 7 && after.output == 0 && after.cache == 0)
        precondition(after.auxiliary.count == 1)
        compactSession.usageRecords.append(usage[0])
        let resumed = ConversationUsage(compactSession)
        precondition(!resumed.estimated && resumed.input == 42 && resumed.output == 0)
        compactSession.usageRecords.append(usage[3])
        precondition(ConversationUsage(compactSession).estimated)
        compactSession.usageRecords = [usage[0]]
        precondition(ConversationUsage(compactSession).input == 7)
        compactSession.messages = []
        precondition(ConversationUsage(compactSession).input == 42)
        precondition(ProviderBalanceAmount(currency: "CNY", value: "-3.40").display == "-¥3.40")
        precondition(ProviderBalanceAmount(currency: "USD", value: "0").display == "$0")
        var balanceProfile = ModelProfileDTO()
        precondition(balanceProfile.supportsModelBalance)
        balanceProfile.kind = .chatGPT
        precondition(!balanceProfile.supportsModelBalance)
        balanceProfile.kind = .openAICompatible
        balanceProfile.baseUrl = "https://api.deepseek.com.example.org"
        precondition(!balanceProfile.supportsModelBalance)

        // 3. Verify macOS UI Software Update version comparator & GitHub Release manifest parsing.
        let vLocal = AppBuildVersion(shortVersion: "0.1.2", buildNumber: 2, commitSHA: "e76f7f7")
        let vSame = AppBuildVersion(shortVersion: "macos-v0.1.2", buildNumber: 2, commitSHA: "e76f7f7")
        let vNextCommit = AppBuildVersion(shortVersion: "0.1.3", buildNumber: 3, commitSHA: "a1b2c3d")
        let vNextMinor = AppBuildVersion(shortVersion: "0.2.0", buildNumber: 4, commitSHA: "f00baa1")
        assert(!vSame.isNewer(than: vLocal), "Identical version/build should not report newer")
        assert(vNextCommit.isNewer(than: vLocal), "Incremented commit-count patch version should report newer")
        assert(vNextMinor.isNewer(than: vNextCommit), "Minor bump should report newer")
        assert(!vLocal.isNewer(than: vNextCommit), "Older build should not report newer")

        let mockReleasesJSON = """
        [
          {
            "tag_name": "worker-v0.1.9",
            "name": "Linux Worker Binary",
            "draft": false,
            "assets": [
              {"name": "harnessd-linux-amd64", "size": 12000000, "browser_download_url": "https://example.com/harnessd"}
            ]
          },
          {
            "tag_name": "macos-v0.1.3",
            "name": "HarnessGroup macOS UI v0.1.3",
            "body": "- Added software update menu",
            "draft": false,
            "assets": [
              {"name": "HarnessGroup-macos.zip", "size": 1450000, "browser_download_url": "https://example.com/HarnessGroup-macos.zip"},
              {"name": "HarnessGroup-macos-manifest.json", "size": 220, "browser_download_url": "https://example.com/HarnessGroup-macos-manifest.json"}
            ]
          }
        ]
        """.data(using: .utf8)!

        guard var candidate = try UpdateEngine.selectLatestMacOSRelease(from: mockReleasesJSON) else {
            fatalError("Expected to find macOS release candidate")
        }
        assert(candidate.tagName == "macos-v0.1.3")
        assert(candidate.version.shortVersion == "0.1.3")

        let manifestJSON = """
        {"version":"0.1.3","build":3,"commit":"9f8e7d6","asset_name":"HarnessGroup-macos.zip","sha256":"E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"}
        """.data(using: .utf8)!
        candidate = UpdateEngine.enrichCandidate(candidate, with: manifestJSON)
        assert(candidate.version.buildNumber == 3)
        assert(candidate.version.commitSHA == "9f8e7d6")
        assert(candidate.version.isNewer(than: vLocal))

        let emptyTmp = FileManager.default.temporaryDirectory.appendingPathComponent("hg-sha-test-\(UUID().uuidString)")
        FileManager.default.createFile(atPath: emptyTmp.path, contents: Data())
        defer { try? FileManager.default.removeItem(at: emptyTmp) }
        let emptySHA = try UpdateEngine.computeSHA256Hex(of: emptyTmp)
        assert(emptySHA == candidate.expectedSHA256, "Expected SHA-256 of empty file to match manifest")

        let statusJSON = Data(#"{"phase":"UPDATE_PHASE_DOWNLOADING","currentVersion":"0.1.8","targetVersion":"0.1.9","latestVersion":"0.1.9","platform":"darwin-arm64","downloadedBytes":"524288","totalBytes":"1048576","progressPercent":50.0,"message":"正在下载…"}"#.utf8)
        let decodedStatus = try JSONDecoder().decode(UpdateStatusDTO.self, from: statusJSON)
        assert(decodedStatus.phase == .downloading)
        assert(decodedStatus.downloadedBytes == 524288)
        assert(decodedStatus.totalBytes == 1048576)
        assert(decodedStatus.progressPercent == 50.0)

        let mixedReleasesJSON = Data(#"[{"tag_name":"control-v0.1.99","draft":false,"assets":[{"name":"HarnessGroup-control-darwin-arm64.tar.gz","size":10,"browser_download_url":"https://example.com/c.tar.gz"}]},{"tag_name":"worker-v0.1.99","draft":false,"assets":[{"name":"HarnessGroup-worker-darwin-arm64.tar.gz","size":10,"browser_download_url":"https://example.com/w.tar.gz"}]},{"tag_name":"macos-v0.1.8","draft":false,"assets":[{"name":"HarnessGroup-macos.zip","size":1024,"browser_download_url":"https://example.com/app.zip"}]}]"#.utf8)
        let picked = try UpdateEngine.selectLatestMacOSRelease(from: mixedReleasesJSON)
        assert(picked?.tagName == "macos-v0.1.8")

        // Version ordering across the two-digit patch boundary.
        let v019 = AppBuildVersion(shortVersion: "0.1.9", buildNumber: 9)
        let v0110 = AppBuildVersion(shortVersion: "0.1.10", buildNumber: 10)
        let v0111 = AppBuildVersion(shortVersion: "macos-v0.1.11", buildNumber: 11)
        assert(v0110.isNewer(than: v019), "0.1.10 should be newer than 0.1.9")
        assert(!v019.isNewer(than: v0110), "0.1.9 should not be newer than 0.1.10")
        assert(v0111.isNewer(than: v0110), "0.1.11 should be newer than 0.1.10")
        assert(AppBuildVersion.inferFromTag("macos-v0.1.10").isNewer(than: AppBuildVersion.inferFromTag("macos-v0.1.9")))

        // Real-world ordering observed from GitHub /releases: macos-v0.1.10 appears AFTER macos-v0.1.9.
        func rel(_ tag: String, asset: String = "HarnessGroup-macos.zip", draft: Bool = false, pre: Bool = false) -> String {
            #"{"tag_name":"\#(tag)","draft":\#(draft),"prerelease":\#(pre),"assets":[{"name":"\#(asset)","size":1024,"browser_download_url":"https://example.com/\#(tag)/\#(asset)"}]}"#
        }
        let unordered = "[" + [
            rel("worker-v0.1.9", asset: "HarnessGroup-worker-darwin-arm64.tar.gz"),
            rel("macos-v0.1.9"),
            rel("macos-v0.1.8"),
            rel("macos-v0.1.4"),
            rel("macos-v0.1.10"),
            rel("control-v0.1.9", asset: "HarnessGroup-control-darwin-arm64.tar.gz"),
            rel("macos-v0.1.3"),
        ].joined(separator: ",") + "]"
        let newest = try UpdateEngine.selectLatestMacOSRelease(from: Data(unordered.utf8))
        assert(newest?.tagName == "macos-v0.1.10", "Should pick macos-v0.1.10 regardless of list order, got \(String(describing: newest?.tagName))")
        assert(newest?.version.isNewer(than: v019) == true)

        let withNext = "[" + [rel("macos-v0.1.10"), rel("macos-v0.1.9"), rel("macos-v0.1.11"), rel("worker-v0.2.0", asset: "HarnessGroup-macos.zip")].joined(separator: ",") + "]"
        let pickedNext = try UpdateEngine.selectLatestMacOSRelease(from: Data(withNext.utf8))
        assert(pickedNext?.tagName == "macos-v0.1.11", "Should pick newest macos-v* and skip worker-v* even if it carries a macOS zip")

        let withDraft = "[" + [rel("macos-v0.1.10"), rel("macos-v0.1.12", draft: true), rel("macos-v0.1.13", pre: true)].joined(separator: ",") + "]"
        let pickedStable = try UpdateEngine.selectLatestMacOSRelease(from: Data(withDraft.utf8))
        assert(pickedStable?.tagName == "macos-v0.1.10", "Draft and prerelease releases should be ignored")

        try testBackgroundUpdatePolicy()
        try testVersionComparisonEdgeCases()
        try testReleasePaginationHelpers()
        try testRunStreamKeepaliveAndReconnect()
        try testPauseContinueAndGoalEvaluatorDTOs()
        try testChatGPTOAuthClient()

        print("All macOS ClientKit tests passed!")
        try testSidebarCatalog()
    }

    static func testArtifactDownload() async throws {
        // Resume at EOF without any network. The cached file is still untrusted.
        let json = """
        {"id":"927d1c0f-fccc-4fc6-938e-4f594c712fd6","run_id":"r","filename":"outputs/test",
         "sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
         "size_bytes":3,"expires_at_unix_ms":4102444800000}
        """
        let item = try JSONDecoder().decode(ArtifactDTO.self, from: Data(json.utf8))
        precondition(item.reference == "artifact://" + item.id && item.runId == "r")
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let destination = dir.appendingPathComponent("result")
        let part = item.partialURL(for: destination)
        let client = HarnessConnectClient(baseURL: "http://127.0.0.1:0")
        try Data("old".utf8).write(to: destination)
        try Data("bad".utf8).write(to: part)
        do {
            try await client.downloadArtifact(item, to: destination) { _ in }
            fatalError("Invalid partial file replaced destination")
        } catch ArtifactError.checksum {}
        let previous = try Data(contentsOf: destination)
        precondition(previous == Data("old".utf8))
        try Data("abc".utf8).write(to: part)
        try await client.downloadArtifact(item, to: destination) { precondition($0 == 3) }
        let result = try Data(contentsOf: destination)
        precondition(result == Data("abc".utf8) && !FileManager.default.fileExists(atPath: part.path))
    }

    static func testSidebarCatalog() throws {
        // Default project detection (hidden from the sidebar「项目」list and composer picker).
        assert(SidebarCatalog.isDefaultProject(id: "default"))
        assert(SidebarCatalog.isDefaultProject(id: " Default "))
        assert(!SidebarCatalog.isDefaultProject(id: "proj-a", name: "default"))
        assert(!SidebarCatalog.isDefaultProject(id: "proj-a", name: "Alpha"))

        let projects = [
            ProjectDTO(id: "default", name: "default"),
            ProjectDTO(id: "p1", name: "Alpha"),
            ProjectDTO(id: "p2", name: "Beta"),
        ]
        assert(SidebarCatalog.visibleProjects(projects).map { $0.id } == ["p1", "p2"])

        func sess(_ id: String, project: String, messages: Int32, updated: Int64, title: String = "") -> SessionSummaryDTO {
            let json = #"{"id":"\#(id)","projectId":"\#(project)","title":"\#(title.isEmpty ? id : title)","messageCount":\#(messages),"updatedAtUnixMs":"\#(updated)"}"#
            return try! JSONDecoder().decode(SessionSummaryDTO.self, from: Data(json.utf8))
        }
        let sessions = [
            sess("empty-new", project: "default", messages: 0, updated: 9000),
            sess("d1", project: "default", messages: 3, updated: 1000),
            sess("a1", project: "p1", messages: 2, updated: 3000),
            sess("b1", project: "p2", messages: 5, updated: 2000),
        ]
        // Recent sessions include default-project sessions, skip empty ones, newest first.
        assert(SidebarCatalog.recentSessions(sessions).map { $0.id } == ["a1", "b1", "d1"])
        assert(SidebarCatalog.recentSessions(sessions, query: "B1").map { $0.id } == ["b1"])

        // No project opens until the selected session resolves on the selected endpoint.
        typealias Location = SidebarCatalog.SessionLocation
        let current = sess("current", project: "p2", messages: 1, updated: 10)
        let listed = [sess("other", project: "p1", messages: 2, updated: 20), current]
        assert(Location(endpointID: "a", sessionID: "", sessions: listed) == nil)
        assert(Location(endpointID: "a", sessionID: current.id, sessions: []) == nil)
        assert(Location(endpointID: "a", sessionID: "d1", sessions: sessions) == nil)
        let location = Location(endpointID: "a", sessionID: current.id, sessions: listed)
        assert(location?.scopedProjectID == "a/p2")
        assert(Location(endpointID: "b", sessionID: current.id, sessions: listed)?.scopedProjectID == "b/p2")
        let refreshed = sess(current.id, project: "p2", messages: 2, updated: 30, title: "Renamed")
        assert(location == Location(endpointID: "a", sessionID: current.id, sessions: [refreshed]))

        assert(SidebarCatalog.tokenText(0) == "0.0k")
        assert(SidebarCatalog.tokenText(1234) == "1.2k")
        assert(SidebarCatalog.tokenText(12500) == "12.5k")
        print("Sidebar catalog tests passed!")
    }



    static func testCompactionModelSettings() throws {
        var profile = ModelProfileDTO(id: "openai", name: "OpenAI", kind: .openAIResponses, baseUrl: "https://api.openai.com/v1", model: "gpt-5.4")
        profile.reasoningLevel = .high
        assert(profile.compactionModel.isEmpty)
        assert(profile.compactionReasoningLevel == nil)

        // Round-trip with compactionModel and nil compactionReasoningLevel (follow task model).
        profile.compactionModel = "gpt-5.4-mini"
        var data = try JSONEncoder().encode(profile)
        var json = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        assert(json?["compactionModel"] as? String == "gpt-5.4-mini")
        assert(json?["compactionReasoningEffort"] == nil)
        var decoded = try JSONDecoder().decode(ModelProfileDTO.self, from: data)
        assert(decoded.compactionModel == "gpt-5.4-mini")
        assert(decoded.compactionReasoningLevel == nil)

        // Explicit .automatic encodes REASONING_EFFORT_UNSPECIFIED to override main's .high.
        profile.compactionReasoningLevel = .automatic
        data = try JSONEncoder().encode(profile)
        json = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        assert(json?["compactionReasoningEffort"] as? String == "REASONING_EFFORT_UNSPECIFIED")
        decoded = try JSONDecoder().decode(ModelProfileDTO.self, from: data)
        assert(decoded.compactionReasoningLevel == .automatic)

        // Explicit .low round-trip.
        profile.compactionReasoningLevel = .low
        data = try JSONEncoder().encode(profile)
        decoded = try JSONDecoder().decode(ModelProfileDTO.self, from: data)
        assert(decoded.compactionReasoningLevel == .low)
        assert(decoded.reasoningLevel == .high)
        print("Compaction model settings tests passed!")
    }

    static func testProjectPolicyAndMcp() throws {
        let data = Data("""
        {"id":"one","defaultMcpIds":["legacy"],"defaultSkillIds":["skill"],"defaultPolicy":{
            "deniedCommandPrefixes":["rm"],"maxArtifactBytes":"524288","customSystemPrompt":"marker",
            "sandbox":{"protectedWritePaths":["private"]},"maxRounds":14,"subagentMaxTurns":7,
            "customContextLimit":true,"autoWake":false}}
        """.utf8)
        var project = try JSONDecoder().decode(ProjectDTO.self, from: data)
        assert(project.defaultPolicy?.sandbox?.protectedWritePaths == ["private"])
        assert(project.defaultPolicy?.maxArtifactBytes == "524288")
        let servers = [McpServerSpecDTO(id: "legacy", name: "Legacy"),
                       McpServerSpecDTO(id: "new", name: "New", enabledByDefault: true)]
        assert(project.enabledServers(servers) == [servers[0]])
        project.mcpSelection = []
        let off = try JSONDecoder().decode(ProjectDTO.self, from: JSONEncoder().encode(project))
        assert(off.enabledServers(servers).isEmpty && off.mcpSelection == [])
        project.mcpSelection = nil
        assert(project.enabledServers(servers) == [servers[1]])
        let base = RuntimeSettings().applying(project.defaultPolicy)
        assert(base.limitTurns && base.maxTurns == 14 && base.subagentMaxTurns == 7 && !base.autoWake)
        var runtime = base
        runtime.customContextLimit = false
        runtime.contextSoftCapTokens = 0
        runtime.limitTurns = false
        var patch = runtime.changes(from: base)
        patch.sandbox = SandboxPolicyDTO(enabled: false)
        patch.planMode = false
        patch.goalCondition = ""
        assert(patch.maxRounds == nil && patch.autoWake == nil && patch.subagentMaxTurns == nil)
        assert(patch.contextSoftCapTokens == 0 && patch.limitTurns == false)
        assert(patch.explicitZeroFields == ["sandbox.enabled", "plan_mode", "goal_condition", "custom_context_limit"])
        let ask = try JSONEncoder().encode(ExecutionPolicyDTO(permissionMode: .ask))
        let json = try JSONSerialization.jsonObject(with: ask) as? [String: String]
        assert(json == ["permissionMode": "PERMISSION_MODE_ASK"])
        let event = try JSONDecoder().decode(RunEventDTO.self, from: Data("""
        {"seq":"2","mcpDiscovery":{"servers":[{"serverId":"new","tools":["probe"]},{"serverId":"bad","error":"failed"}]}}
        """.utf8))
        assert(event.mcpDiscovery?.servers?.last?.error == "failed")
        assert(event.mcpDiscovery?.servers?.first?.tools == ["probe"])
        assert(!RunStreamSupport.isKeepalive(event))
        assert(!RunStreamSupport.supportsProjectPolicy(apiVersion: "v1.2.0"))
        assert(RunStreamSupport.supportsProjectPolicy(apiVersion: "v1.3.0"))
        assert(RunStreamSupport.supportsProjectPolicy(apiVersion: "v1.4.0"))
        try testS07ToS09AndK06ToK08()
        print("Project policy and MCP tests passed!")
    }

    static func testS07ToS09AndK06ToK08() throws {
        // S07: Worker SandboxCapabilities & RunEvent SandboxStatus decoding
        let workerJSON = """
        {"workerId":"w-linux","hostname":"h1","os":"linux","arch":"amd64","online":true,
         "sandboxCapabilities":{"backend":"landlock","filesystemIsolation":true,"networkIsolation":false,"inContainer":false,"landlockAbi":3,"detail":"Landlock v3"}}
        """
        let worker = try JSONDecoder().decode(WorkerNodeInfoDTO.self, from: Data(workerJSON.utf8))
        assert(worker.sandboxCapabilities?.backend == "landlock")
        assert(worker.sandboxCapabilities?.filesystemIsolation == true)
        assert(worker.sandboxCapabilities?.networkIsolation == false)
        assert(worker.sandboxCapabilities?.backendDisplayName == "Linux Landlock v3")

        let sbEventJSON = """
        {"runId":"r1","sessionId":"s1","seq":"3","sandboxStatus":{"backend":"bwrap","enabled":true,"filesystemRestricted":true,"networkRestricted":true,"inContainer":false,"detail":"ok"}}
        """
        let sbEvent = try JSONDecoder().decode(RunEventDTO.self, from: Data(sbEventJSON.utf8))
        assert(sbEvent.sandboxStatus?.backend == "bwrap" && sbEvent.sandboxStatus?.networkRestricted == true)

        // S08: SessionGrant & SessionDetail decoding + 4-scope InterruptDecision encoding
        let sessJSON = """
        {"summary":{"id":"s1","pendingInterruptCount":2},
         "sessionGrants":[{"id":"g1","sessionId":"s1","kind":"GRANT_KIND_TOOL","value":"mcp__alpha__probe"},
                          {"id":"g2","sessionId":"s1","kind":2,"value":"cargo test"}]}
        """
        let detail = try JSONDecoder().decode(SessionDetailDTO.self, from: Data(sessJSON.utf8))
        assert(detail.summary?.pendingInterruptCount == 2)
        assert(detail.sessionGrants.count == 2)
        assert(detail.sessionGrants[0].kind == .tool && detail.sessionGrants[0].value == "mcp__alpha__probe")
        assert(detail.sessionGrants[1].kind == .commandPrefix && detail.sessionGrants[1].value == "cargo test")
        assert(InterruptDecisionDTO.allowForSession.rawValue == "INTERRUPT_DECISION_ALLOW_FOR_SESSION")
        assert(InterruptDecisionDTO.allowPrefixRule.rawValue == "INTERRUPT_DECISION_ALLOW_PREFIX_RULE")

        // S09: PermissionRuleValidator normalization & validation
        assert(PermissionRuleValidator.validateAllowedPrefix("  cargo   test ") == .success("cargo test"))
        assert(PermissionRuleValidator.validateAllowedPrefix("git status; rm -rf /") == .failure(.shellMetacharacters("git status; rm -rf /")))
        assert(PermissionRuleValidator.validateExtraWritablePath("/") == .failure(.rootPathDisallowed))
        assert(PermissionRuleValidator.validateExtraWritablePath(" /opt/cache ") == .success("/opt/cache"))
        assert(PermissionRuleValidator.validateProtectedWritePath(" .env ") == .success(".env"))
        let cleared = ExecutionPolicyDTO(
            sandbox: SandboxPolicyDTO(extraWritablePaths: [], protectedWritePaths: []),
            allowedCommandPrefixes: [],
            deniedCommandPrefixes: []
        )
        assert(cleared.explicitZeroFields == [
            "sandbox.extra_writable_paths",
            "sandbox.protected_write_paths",
            "allowed_command_prefixes",
            "denied_command_prefixes",
        ])

        // K06/K07/K08: ToolResult images, McpConnectionState, prefix normalization & collision check
        let trJSON = """
        {"toolUseId":"t1","content":"ok","isError":true,"images":[{"mimeType":"image/png","width":1,"height":1}]}
        """
        let tr = try JSONDecoder().decode(ToolResultDTO.self, from: Data(trJSON.utf8))
        assert(tr.isError && tr.images.count == 1 && tr.images[0].mimeType == "image/png")

        let mcpEvJSON = """
        {"seq":"4","mcpDiscovery":{"servers":[{"serverId":"s1","serverName":"alpha","state":"MCP_CONNECTION_STATE_CONNECTING"}]}}
        """
        let mcpEv = try JSONDecoder().decode(RunEventDTO.self, from: Data(mcpEvJSON.utf8))
        assert(mcpEv.mcpDiscovery?.servers?.first?.state == .connecting)

        assert(McpValidation.normalizePrefix("My Server") == "My_Server")
        assert(McpValidation.isSensitiveKey("Authorization") && McpValidation.isSensitiveKey("API_TOKEN"))
        assert(!McpValidation.isSensitiveKey("NODE_ENV"))
        let existing = [McpServerSpecDTO(id: "id1", name: "My Server")]
        assert(McpValidation.collisionError(name: "my_server", editingID: "id2", existing: existing) != nil)
        assert(McpValidation.collisionError(name: "My Server", editingID: "id1", existing: existing) == nil)
        assert(McpValidation.collisionError(name: "other", editingID: "id2", existing: existing) == nil)
        print("S07-S09 & K06-K08 ClientKit tests passed!")
    }

    static func testRuntimeSettings() throws {
        var settings = RuntimeSettings()
        assert(settings.limitTurns == false)
        assert(settings.maxTurns == 120)
        assert(settings.effectiveInteractiveMaxTurns == 0)
        assert(settings.doomLoopProtection == true)
        assert(settings.backgroundMaxTurns == 80)
        assert(settings.subagentMaxTurns == 30)
        assert(settings.subagentTimeoutSeconds == 900)
        assert(settings.customContextLimit == false)
        assert(settings.contextCharLimit == 100_000)
        assert(settings.contextSoftCapTokens == 160_000)
        assert(settings.autoWake == true)

        // Estimated context window & effective auto compaction tokens
        assert(ModelCatalog.estimatedContextWindow(model: "gpt-5.4") == 272_000)
        assert(ModelCatalog.estimatedContextWindow(model: "claude-sonnet-4-5") == 200_000)
        assert(ModelCatalog.estimatedContextWindow(model: "gemini-2.5-pro") == 1_000_000)
        assert(settings.effectiveAutoCompactionTokens(forModel: "gpt-5.4") == 160_000)
        settings.contextSoftCapTokens = 0
        assert(settings.effectiveAutoCompactionTokens(forModel: "gpt-5.4") == 217_600)

        // Round-trip RuntimeSettings & ExecutionPolicyDTO
        settings.limitTurns = true
        settings.maxTurns = 150
        settings.doomLoopProtection = false
        settings.autoWake = false
        let data = try JSONEncoder().encode(settings)
        let decoded = try JSONDecoder().decode(RuntimeSettings.self, from: data)
        assert(decoded == settings)
        assert(decoded.effectiveInteractiveMaxTurns == 150)

        let policy = ExecutionPolicyDTO(
            permissionMode: .ask,
            maxRounds: Int32(decoded.effectiveInteractiveMaxTurns),
            limitTurns: decoded.limitTurns,
            doomLoopProtection: decoded.doomLoopProtection,
            backgroundMaxTurns: Int32(decoded.backgroundMaxTurns),
            subagentMaxTurns: Int32(decoded.subagentMaxTurns),
            subagentTimeoutSeconds: Int32(decoded.subagentTimeoutSeconds),
            customContextLimit: decoded.customContextLimit,
            contextCharLimit: Int32(decoded.contextCharLimit),
            contextSoftCapTokens: Int32(decoded.contextSoftCapTokens),
            autoWake: decoded.autoWake
        )
        let policyData = try JSONEncoder().encode(policy)
        let policyDecoded = try JSONDecoder().decode(ExecutionPolicyDTO.self, from: policyData)
        assert(policyDecoded == policy)
        print("Runtime settings tests passed!")
    }

    static func testCompactDisplayAndGitHubAppDTO() throws {
        let userMsg = ChatMessageDTO(role: "user", blocks: [ContentBlockDTO(text: "fix bug")])
        assert(userMsg.isTaskAnchor == true)
        assert(userMsg.hasOnlyToolResults == false)

        let toolResMsg = ChatMessageDTO(role: "user", blocks: [ContentBlockDTO(toolResult: ToolResultDTO(toolUseId: "c1", content: "ok", isError: false))])
        assert(toolResMsg.hasOnlyToolResults == true)
        assert(toolResMsg.isTaskAnchor == false)

        let synthMsg = ChatMessageDTO(role: "user", blocks: [ContentBlockDTO(text: "notice")], synthetic: true)
        assert(synthMsg.isTaskAnchor == false)

        let assistantTool = ChatMessageDTO(role: "assistant", blocks: [ContentBlockDTO(toolUse: ToolUseDTO(id: "c1", name: "read_file", inputJson: "{}"))])
        assert(assistantTool.hasToolUse == true)

        let ghJSON = """
        {"configured":true,"appId":"123","appSlug":"hg-bot","installationId":"999","accountLogin":"zhangjiongai-debug","repositorySelection":"selected","repositories":["zhangjiongai-debug/HarnessGroup"],"tokenValid":true,"tokenExpiresAtUnixMs":"1797700000000"}
        """
        let decoded = try JSONDecoder().decode(GitHubAppStatusDTO.self, from: Data(ghJSON.utf8))
        assert(decoded.configured && decoded.appSlug == "hg-bot" && decoded.installationId == "999")
        assert(decoded.tokenValid && decoded.tokenExpiresAtUnixMs == 1797700000000)
        assert(decoded.repositories == ["zhangjiongai-debug/HarnessGroup"])
    }

    static func testModelCatalog() throws {
        var profile = ModelProfileDTO(id: "a", kind: .openAIResponses, baseUrl: "https://api.openai.com/responses/")
        let saved = try JSONEncoder().encode(ModelCatalog.Source.saved(id: profile.id))
        let fields = try JSONSerialization.jsonObject(with: saved) as? [String: String]
        assert(fields == ["profileId": "a"])
        let preview = try JSONEncoder().encode(ModelCatalog.Source.preview(kind: .anthropic, baseUrl: "https://example.org", apiKey: "test"))
        let body = try JSONSerialization.jsonObject(with: preview) as? [String: [String: String]]
        assert(body?.count == 1 && body?["preview"]?["apiKey"] == "test")
        let option = try JSONDecoder().decode(CatalogModel.self, from: Data(#"{"id":"a","displayName":"Alpha"}"#.utf8))
        assert(option.label == "Alpha（a）")
        assert(ModelCatalog.cacheKey(endpointID:"a",profile:profile) != ModelCatalog.cacheKey(endpointID:"b",profile:profile))

        let endpoint = UUID().uuidString
        profile.model = " a "
        ModelCatalog.cache([CatalogModel(id: "a", displayName: "Alpha（a）")], endpointID: endpoint, profile: profile)
        defer { ModelCatalog.cache([], endpointID: endpoint, profile: profile) }
        assert(profile.pickerTitle(endpointID: endpoint) == "Alpha")
        assert(profile.pickerTitle(endpointID: "other") == "a")
        profile.model = "Beta (test)"
        assert(profile.pickerTitle(endpointID: endpoint) == "Beta")

        var chat = profile
        chat.kind = .chatGPT
        chat.model = "a"
        chat.compactionModel = "b"
        let catalog = try JSONDecoder().decode([CatalogModel].self, from: Data(#"[{"id":"a","defaultReasoningLevel":"low","supportedReasoningLevels":[{"effort":"low"},{"effort":"medium"},{"effort":"high"},{"effort":"xhigh"},{"effort":"max"},{"effort":"ultra","description":"Deep"},{"effort":"ultra"},{"effort":"persistent"}]},{"id":"b","supportedReasoningLevels":[{"effort":"max"}]}]"#.utf8))
        let choices = ReasoningOptions(profile: chat, catalog: catalog)
        assert(choices.hasCatalogLevels)
        assert(choices.supportsPriority == nil)
        for supported in [true, false] {
            let model = try JSONDecoder().decode(CatalogModel.self, from: Data("{\"id\":\"a\",\"supportsPriority\":\(supported)}".utf8))
            assert(ReasoningOptions(profile: chat, catalog: [model]).supportsPriority == supported)
            assert(ReasoningOptions(profile: profile, catalog: [model]).supportsPriority == false)
        }
        let old = try JSONDecoder().decode(ClientSessionPreferences.self, from: Data(#"{"modelProfileId":"a","reasoningEffort":"provider:max","updatedAtMs":123}"#.utf8))
        assert(old.priority == nil)
        var enabled = old
        enabled.priority = true
        let restored = try JSONDecoder().decode(ClientSessionPreferences.self, from: JSONEncoder().encode(enabled))
        assert(restored.priority == true && restored.reasoningEffort == .provider("max"))
        var turn = SubmitTurnRequestDTO(projectId: "p", sessionId: "s", mainReasoningLevel: "max")
        let standard = try JSONSerialization.jsonObject(with: JSONEncoder().encode(turn)) as! [String: Any]
        assert(standard["mainPriority"] == nil)
        turn.mainPriority = restored.priority
        let fast = try JSONSerialization.jsonObject(with: JSONEncoder().encode(turn)) as! [String: Any]
        assert(fast["mainPriority"] as? Bool == true && fast["mainReasoningLevel"] as? String == "max")
        assert(choices.levels == [.automatic, .low, .medium, .high, .provider("xhigh"), .provider("max")])
        assert(!choices.levels.contains(.provider("ultra")))
        assert(choices.validated(.provider("ultra")) == .provider("max"))
        assert(choices.validated(.provider("ULTRA")) == .provider("max"))
        assert(choices.validated(.provider("max")) == .provider("max"))
        assert(choices.title(.automatic) == "默认（轻度）")
        assert(choices.title(.low) == "轻度")
        assert(choices.title(.provider("xhigh")) == "极高")
        assert(choices.title(.provider("max")) == "最高")
        assert(choices.validated(.minimal) == .automatic)
        assert(choices.validated(.provider("persistent")) == .automatic)
        assert(ReasoningOptions(profile: chat, catalog: catalog, compaction: true).levels == [.automatic, .provider("max")])

        // Missing or stale ChatGPT catalog (no supportedReasoningLevels) must preserve saved levels.
        var ultraSaved = chat
        ultraSaved.reasoningLevel = .provider("ultra")
        assert(ReasoningOptions(profile: ultraSaved, catalog: []).validated(.provider("ultra")) == .provider("max"))
        let emptyChoices = ReasoningOptions(profile: chat, catalog: [])
        assert(!emptyChoices.hasCatalogLevels)
        assert(emptyChoices.validated(.provider("xhigh")) == .provider("xhigh"))
        assert(emptyChoices.pickerLevels(including: .provider("xhigh")) == [.automatic, .provider("xhigh")])
        let staleCatalog = [CatalogModel(id: "a", displayName: "Alpha")]
        let staleChoices = ReasoningOptions(profile: chat, catalog: staleCatalog)
        assert(!staleChoices.hasCatalogLevels)
        assert(staleChoices.validated(.high) == .high)
        assert(staleChoices.pickerLevels(including: .high) == [.automatic, .high])

        chat.reasoningLevel = .provider("ultra")
        chat.compactionReasoningLevel = .provider("max")
        let roundTrip = try JSONDecoder().decode(ModelProfileDTO.self, from: JSONEncoder().encode(chat))
        assert(roundTrip.reasoningLevel == chat.reasoningLevel && roundTrip.compactionReasoningLevel == chat.compactionReasoningLevel)
        let preference = try JSONEncoder().encode(chat.reasoningLevel)
        assert(String(decoding: preference, as: UTF8.self) == #""provider:ultra""#)
        for effort in ReasoningLevel.allCases {
            profile.reasoningLevel = effort
            let data = try JSONEncoder().encode(profile)
            let decoded = try JSONDecoder().decode(ModelProfileDTO.self, from: data)
            assert(decoded.reasoningLevel == effort)
            if effort == .automatic { assert(decoded.reasoningEffort == nil) }
        }
    }
}

extension ClientKitTestRunner {
    static func testBackgroundUpdatePolicy() throws {
        func v(_ s: String) -> AppBuildVersion { AppBuildVersion.inferFromTag(s) }

        // Cadence: 30 s while active, 30 min while inactive.
        assert(UpdateEngine.backgroundCheckInterval(appIsActive: true) == 30)
        assert(UpdateEngine.backgroundCheckInterval(appIsActive: false) == 1800)
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: true, secondsSinceLastCheck: nil) == 0)
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: true, secondsSinceLastCheck: 10) == 20)
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: true, secondsSinceLastCheck: 30) == 0)
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: false, secondsSinceLastCheck: 60) == 1740)
        // Becoming active again while waiting out the 30 min inactive interval:
        // >= 30 s since last check -> check immediately; otherwise wait the remainder up to 30 s.
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: true, secondsSinceLastCheck: 60) == 0)
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: true, secondsSinceLastCheck: 12) == 18)
        // Resigning active while waiting the 30 s active interval -> next wait extends to 30 min.
        assert(UpdateEngine.backgroundSecondsUntilNextCheck(appIsActive: false, secondsSinceLastCheck: 12) == 1788)

        let current = v("macos-v0.1.12")
        // Nothing staged: download anything newer than current.
        assert(UpdateEngine.shouldDownloadBackgroundCandidate(candidate: v("macos-v0.1.13"), current: current, staged: nil))
        assert(!UpdateEngine.shouldDownloadBackgroundCandidate(candidate: v("macos-v0.1.12"), current: current, staged: nil))
        assert(!UpdateEngine.shouldDownloadBackgroundCandidate(candidate: v("macos-v0.1.11"), current: current, staged: nil))
        // 0.1.13 staged and ready: keep checking; 0.1.14 supersedes it.
        assert(UpdateEngine.shouldDownloadBackgroundCandidate(
            candidate: v("macos-v0.1.14"), current: current, staged: v("macos-v0.1.13")))
        // Same as staged: skip download.
        assert(!UpdateEngine.shouldDownloadBackgroundCandidate(
            candidate: v("macos-v0.1.13"), current: current, staged: v("macos-v0.1.13")))
        // Older than staged: never downgrade.
        assert(!UpdateEngine.shouldDownloadBackgroundCandidate(
            candidate: v("macos-v0.1.13"), current: current, staged: v("macos-v0.1.14")))
        print("Background update policy tests passed!")
    }
}

extension ClientKitTestRunner {
    static func testChatGPTOAuthClient() throws {
        // 1. Callback URL parsing (success + error)
        let okURL = URL(string: "http://127.0.0.1:1455/auth/callback?code=abc123&state=st-9&client_id=app_xyz&scope=openid%20chatgpt.tokens.use.direct")!
        let ok = ChatGPTOAuthClient.parseCallback(okURL)
        assert(ok.code == "abc123")
        assert(ok.state == "st-9")
        assert(ok.clientID == "app_xyz")
        assert(ok.scope == "openid chatgpt.tokens.use.direct")
        assert(ok.error == nil)

        let errURL = URL(string: "http://127.0.0.1:1455/auth/callback?error=access_denied&error_description=User%20cancelled&state=st-9")!
        let err = ChatGPTOAuthClient.parseCallback(errURL)
        assert(err.error == "access_denied")
        assert(err.errorDescription == "User cancelled")
        assert(err.code == nil)

        // 2. ProviderKindDTO.chatGPT decoding (string & int) and ModelProfileDTO safe OAuth readiness
        let jsonStr = """
        {"id":"cg-1","name":"ChatGPT","kind":"PROVIDER_KIND_CHATGPT","baseUrl":"https://api.openai.com/v1","model":"gpt-5","stream":true,"oauthConnected":true,"oauthEmail":"alice@example.com","oauthPlanUsageEnabled":true,"oauthExpiresAtUnixMs":"1760000000000"}
        """
        var prof = try JSONDecoder().decode(ModelProfileDTO.self, from: Data(jsonStr.utf8))
        assert(prof.kind == .chatGPT)
        assert(prof.kind.usesResponsesAPI)
        assert(prof.oauthConnected)
        assert(prof.oauthEmail == "alice@example.com")
        assert(prof.oauthPlanUsageEnabled)
        assert(prof.oauthExpiresAtUnixMs == 1760000000000)
        assert(prof.isCredentialReady)
        assert(prof.credentialStatusHint == nil)

        prof.oauthPlanUsageEnabled = false
        assert(!prof.isCredentialReady)
        assert(prof.credentialStatusHint == "未授权套餐")

        prof.oauthConnected = false
        assert(prof.credentialStatusHint == "未登录")

        prof.oauthReauthRequired = true
        assert(prof.credentialStatusHint == "需重新登录")

        // 3. ProviderKindDTO.gemini decoding (string & int) and reasoning options
        let geminiStr = """
        {"id":"gem-1","name":"Gemini","kind":"PROVIDER_KIND_GEMINI","baseUrl":"https://generativelanguage.googleapis.com/v1beta","model":"gemini-2.5-pro","stream":true,"hasApiKey":true}
        """
        let gemProf = try JSONDecoder().decode(ModelProfileDTO.self, from: Data(geminiStr.utf8))
        assert(gemProf.kind == .gemini)
        assert(!gemProf.kind.usesResponsesAPI)
        assert(gemProf.kind.supportsReasoning)
        assert(gemProf.isCredentialReady)
        let gemInt = try JSONDecoder().decode(ProviderKindDTO.self, from: Data("5".utf8))
        assert(gemInt == .gemini)
        let gemOpts = ReasoningOptions(profile: gemProf, catalog: [])
        assert(gemOpts.levels.contains(.minimal))
        assert(gemOpts.levels.contains(.high))
        assert(gemOpts.levels.contains(.provider("xhigh")))

        let intKind = try JSONDecoder().decode(ProviderKindDTO.self, from: Data("4".utf8))
        assert(intKind == .chatGPT)

        print("ChatGPT OAuth client tests passed!")
    }
}

extension ClientKitTestRunner {
    static func testVersionComparisonEdgeCases() throws {
        let cases: [(String, String, Int)] = [
            ("0.1.9", "0.1.10", -1),
            ("0.1.16", "0.1.9", 1),
            ("macos-v0.1.16", "0.1.9", 1),
            ("control-v0.1.16", "worker-v0.1.9", 1),
            ("v0.2.0", "0.10.0", -1),
            ("0.1", "0.1.0", 0),
            ("1.0.0", "1", 0),
            ("0.1.9+abc123", "0.1.9", 0),
            ("0.1.9+abc", "0.1.10", -1),
            ("0.1.9-rc.1", "0.1.9", -1),
            ("0.1.9", "0.1.9-rc.1", 1),
            ("0.1.9-rc.1", "0.1.9-rc.2", -1),
            ("0.1.9-rc.2", "0.1.9-rc.10", -1),
            ("0.1.9-alpha", "0.1.9-beta", -1),
            ("0.1.9-rc.1", "0.1.9-rc.1.1", -1),
            ("0.1.0-dev", "0.1.0", -1),
            ("0.1.10-dev", "0.1.9", 1),
            ("dev", "0.1.0", -1),
            ("", "0.0.1", -1),
            ("dev", "", 0),
            ("0.1.0", "dev", 1),
            ("0.1.x", "0.1.0", -1),
        ]
        for (a, b, want) in cases {
            let got = AppBuildVersion.compareVersionStrings(a, b)
            assert((got < 0) == (want < 0) && (got > 0) == (want > 0), "compare(\(a), \(b)) = \(got), want sign \(want)")
            let rev = AppBuildVersion.compareVersionStrings(b, a)
            assert((rev < 0) == (got > 0) && (rev > 0) == (got < 0), "compare not antisymmetric for \(a), \(b)")
        }
        for bad in ["", "dev", "0.1.x", "0..1", "abc"] {
            assert(!AppBuildVersion.isValidVersionString(bad), "\(bad) should be invalid")
            assert(!AppBuildVersion.isVersionString(bad, newerThan: "dev"), "invalid candidate \(bad) must never be newer")
        }
        assert(AppBuildVersion.isVersionString("0.1.1", newerThan: "dev"), "dev build should see a release as newer")
        // AppBuildVersion.isNewer: semantic version first, build number only breaks ties.
        let dev = AppBuildVersion(shortVersion: "dev", buildNumber: 99)
        let rel = AppBuildVersion(shortVersion: "0.1.2", buildNumber: 1)
        assert(rel.isNewer(than: dev), "release should be newer than an unparseable dev version")
        assert(!dev.isNewer(than: rel), "dev version should never be newer than a release")
        let rc = AppBuildVersion(shortVersion: "0.1.9-rc.1", buildNumber: 9)
        let stable = AppBuildVersion(shortVersion: "0.1.9", buildNumber: 9)
        assert(stable.isNewer(than: rc), "0.1.9 should be newer than 0.1.9-rc.1")
        assert(!rc.isNewer(than: stable), "0.1.9-rc.1 should not be newer than 0.1.9")
        let meta = AppBuildVersion(shortVersion: "0.1.10+abc", buildNumber: 10)
        assert(meta.isNewer(than: stable), "0.1.10+abc should be newer than 0.1.9")
        print("Version comparison edge-case tests passed!")
    }

    static func testReleasePaginationHelpers() throws {
        let link = "<https://api.github.com/repositories/1/releases?per_page=100&page=2>; rel=\"next\", <https://api.github.com/repositories/1/releases?per_page=100&page=5>; rel=\"last\""
        assert(UpdateEngine.nextPageURL(fromLinkHeader: link) == "https://api.github.com/repositories/1/releases?per_page=100&page=2")
        let last = "<https://api.github.com/repositories/1/releases?per_page=100&page=1>; rel=\"prev\", <https://api.github.com/repositories/1/releases?per_page=100&page=1>; rel=\"first\""
        assert(UpdateEngine.nextPageURL(fromLinkHeader: last) == nil)
        assert(UpdateEngine.nextPageURL(fromLinkHeader: nil) == nil)
        assert(UpdateEngine.releasesListURL(repo: "o/r").hasSuffix("/releases?per_page=100"))

        func rel(_ tag: String) -> String {
            "{\"tag_name\":\"\(tag)\",\"assets\":[{\"name\":\"HarnessGroup-macos.zip\",\"size\":1,\"browser_download_url\":\"https://x/\(tag)\"}]}"
        }
        // Newest macOS release sits on page 2; page 1 only has older ones.
        let page1 = "[" + [rel("worker-v0.1.9"), rel("macos-v0.1.9"), rel("macos-v0.1.8")].joined(separator: ",") + "]"
        let page2 = "[" + [rel("control-v0.1.17"), rel("macos-v0.1.16"), rel("macos-v0.9.0-rc.1"), rel("macos-vfoo"), rel("v9.9.9")].joined(separator: ",") + "]"
        let merged = try UpdateEngine.mergeReleasePages([Data(page1.utf8), Data(page2.utf8)])
        let picked = try UpdateEngine.selectLatestMacOSRelease(from: merged)
        assert(picked?.tagName == "macos-v0.1.16", "Should pick macos-v0.1.16 across pages, got \(picked?.tagName ?? "nil")")
        let onlyPage1 = try UpdateEngine.selectLatestMacOSRelease(from: Data(page1.utf8))
        assert(onlyPage1?.tagName == "macos-v0.1.9")

        // Static latest-channels manifest URL & candidate construction (zero api.github.com calls).
        let channelURL = UpdateEngine.latestChannelManifestURL(repo: "o/r")
        assert(channelURL.hasSuffix("/o/r/releases/download/latest-channels/HarnessGroup-macos-latest.json"))
        let channelJSON = Data(#"{"component":"macos","tag_name":"macos-v0.1.44","version":"0.1.44","build":44,"commit":"abc1234","asset_name":"HarnessGroup-macos.zip","sha256":"DEADBEEF","published_at":"2026-12-21T07:00:00Z"}"#.utf8)
        let chanCand = UpdateEngine.candidate(fromChannelManifest: channelJSON, repo: "o/r")
        assert(chanCand?.tagName == "macos-v0.1.44")
        assert(chanCand?.version.shortVersion == "0.1.44" && chanCand?.version.buildNumber == 44 && chanCand?.version.commitSHA == "abc1234")
        assert(chanCand?.zipDownloadURL.hasSuffix("/o/r/releases/download/macos-v0.1.44/HarnessGroup-macos.zip") == true)
        assert(chanCand?.expectedSHA256 == "deadbeef")

        print("Release pagination helper tests passed!")
    }

    static func testRunStreamKeepaliveAndReconnect() throws {
        func ev(_ json: String) throws -> RunEventDTO {
            try JSONDecoder().decode(RunEventDTO.self, from: Data(json.utf8))
        }
        func summary(_ active: String, _ status: String) -> SessionSummaryDTO {
            try! JSONDecoder().decode(SessionSummaryDTO.self, from: Data("{\"id\":\"s1\",\"activeRunId\":\"\(active)\",\"lastRunStatus\":\"\(status)\"}".utf8))
        }

        // 1. Streaming calls use a dedicated URLSession with a long idle timeout; unary RPCs keep 60s.
        let client = HarnessConnectClient(baseURL: "http://127.0.0.1:8080")
        assert(client.unaryTimeoutIntervalForRequest == 60, "unary timeoutIntervalForRequest should stay 60")
        assert(client.streamingTimeoutIntervalForRequest >= 3600, "streaming timeoutIntervalForRequest should be >= 3600")
        assert(HarnessConnectClient.makeStreamingConfiguration().timeoutIntervalForResource >= 3600)

        // 2. Keepalive frames (seq 0, no payload) decode and never regress lastSeenSeq.
        let ka = try ev("{\"runId\":\"run-1\",\"timestampUnixMs\":\"1734500000000\"}")
        assert(ka.seq == 0)
        assert(RunStreamSupport.isKeepalive(ka), "seq 0 without payload is a keepalive")
        var cursor: UInt64 = 7
        cursor = RunStreamSupport.advanceSeq(cursor, with: ka)
        assert(cursor == 7, "keepalive must not overwrite lastSeenSeq with 0")

        let real = try ev("{\"runId\":\"run-1\",\"seq\":\"9\",\"streamDelta\":{\"messageId\":\"m\",\"text\":\"x\"}}")
        assert(!RunStreamSupport.isKeepalive(real))
        cursor = RunStreamSupport.advanceSeq(cursor, with: real)
        assert(cursor == 9)
        cursor = RunStreamSupport.advanceSeq(cursor, with: ka)
        assert(cursor == 9)

        // A seq-0 event that carries a payload is not treated as a keepalive.
        let zeroPayload = try ev("{\"runId\":\"run-1\",\"runCompleted\":{}}")
        assert(!RunStreamSupport.isKeepalive(zeroPayload))
        assert(RunStreamSupport.isTerminalEvent(zeroPayload))

        let failedStatus = try ev("{\"runId\":\"run-1\",\"seq\":\"3\",\"statusChanged\":{\"status\":\"RUN_STATUS_FAILED\"}}")
        assert(RunStreamSupport.isTerminalEvent(failedStatus))
        assert(!RunStreamSupport.isTerminalEvent(real))

        // 3. Reconnect backoff: 0.5s, 1s, 2s, 4s, 5s, then capped at 5s.
        let expected: [TimeInterval] = [0.5, 1, 2, 4, 5, 5, 5]
        for (i, d) in expected.enumerated() {
            assert(RunStreamSupport.reconnectDelay(consecutiveFailures: i) == d, "backoff \(i)")
        }
        assert(RunStreamSupport.fastRetries == 5)

        // Cancellation is not a transient disconnect.
        assert(RunStreamSupport.isCancellation(CancellationError()))
        assert(RunStreamSupport.isCancellation(URLError(.cancelled)))
        assert(!RunStreamSupport.isCancellation(URLError(.timedOut)))

        // 4. Recovery decisions from the session summary after a dropped stream.
        assert(RunStreamSupport.outcome(runID: "run-1", summary: summary("run-1", "RUN_STATUS_RUNNING")) == .stillActive)
        assert(RunStreamSupport.outcome(runID: "run-1", summary: summary("", "RUN_STATUS_COMPLETED")) == .finished(.completed),
               "completed compaction after disconnect must be reported as finished, not failed")
        assert(RunStreamSupport.outcome(runID: "run-1", summary: summary("", "RUN_STATUS_FAILED")) == .finished(.failed))
        assert(RunStreamSupport.outcome(runID: "run-1", summary: summary("run-2", "RUN_STATUS_RUNNING")) == .unknown)
        assert(!RunStreamSupport.supportsSessionQueue(apiVersion: "v1.0.0"))
        assert(!RunStreamSupport.supportsSessionQueue(apiVersion: ""))
        assert(RunStreamSupport.supportsSessionQueue(apiVersion: "v1.1.0"))
        assert(RunStreamSupport.supportsSessionQueue(apiVersion: "v1.10.0"))
        let image = ComposerAttachment(id: "a", data: Data([1]), mimeType: "image/png", width: 1, height: 1, filename: "a")
        let failedDraft = ComposerDraft(text: "  queued  ", attachments: [image])
        let newerDraft = ComposerDraft(text: "edited", attachments: [image])
        let restored = newerDraft.restoring(failedDraft)
        assert(restored.text == "  queued  \nedited" && restored.attachments == [image])
        assert(!ComposerDraft(attachments: [image]).isEmpty)
        assert(RunStreamSupport.outcome(runID: "run-1", summary: nil) == .unknown)
        print("Run stream keepalive / reconnect tests passed!")
    }

    static func testPauseContinueAndGoalEvaluatorDTOs() throws {
        // 1. RunStatusDTO.paused & PauseReasonDTO string + numeric decoding
        let pausedByName = try JSONDecoder().decode(RunStatusDTO.self, from: Data(#""RUN_STATUS_PAUSED""#.utf8))
        let pausedByNum = try JSONDecoder().decode(RunStatusDTO.self, from: Data("12".utf8))
        assert(pausedByName == .paused && pausedByNum == .paused)
        assert(pausedByName.isTerminal && pausedByName.badgeText == "已暂停")

        for (num, expected) in [
            (0, PauseReasonDTO.unspecified),
            (1, .turnLimit),
            (2, .loopGuard),
            (3, .maxTokens),
            (4, .malformedToolCall),
            (5, .userStopped),
        ] {
            let decodedNum = try JSONDecoder().decode(PauseReasonDTO.self, from: Data("\(num)".utf8))
            let decodedStr = try JSONDecoder().decode(PauseReasonDTO.self, from: Data("\"\(expected.rawValue)\"".utf8))
            assert(decodedNum == expected && decodedStr == expected)
            if expected != .unspecified {
                assert(!expected.defaultDisplayText.isEmpty)
            }
        }

        // 2. RunEventDTO.runPaused terminal event & RunCompletedDTO.goalUnverifiedReason
        let pausedEventJSON = """
        {"runId":"run-9","seq":"4","runPaused":{"reason":"PAUSE_REASON_MAX_TOKENS","detail":"单次输出连续触发 token 上限，已暂停","goalUnverifiedReason":"目标未验证：HTTP 401"}}
        """
        let pausedEvent = try JSONDecoder().decode(RunEventDTO.self, from: Data(pausedEventJSON.utf8))
        assert(!RunStreamSupport.isKeepalive(pausedEvent))
        assert(RunStreamSupport.isTerminalEvent(pausedEvent))
        assert(pausedEvent.runPaused?.reason == .maxTokens)
        assert(pausedEvent.runPaused?.detail == "单次输出连续触发 token 上限，已暂停")
        assert(pausedEvent.runPaused?.goalUnverifiedReason == "目标未验证：HTTP 401")

        let pausedStatusEvent = try JSONDecoder().decode(
            RunEventDTO.self,
            from: Data(#"{"runId":"run-9","seq":"5","statusChanged":{"status":"RUN_STATUS_PAUSED"}}"#.utf8)
        )
        assert(RunStreamSupport.isTerminalEvent(pausedStatusEvent))

        let completedUnverified = try JSONDecoder().decode(
            RunEventDTO.self,
            from: Data(#"{"runId":"run-9","seq":"6","runCompleted":{"goalUnverifiedReason":"目标未验证：评估器认证失败"}}"#.utf8)
        )
        assert(completedUnverified.runCompleted?.goalUnverifiedReason == "目标未验证：评估器认证失败")

        // 3. SessionSummaryDTO & RunRecordDTO pause / goalUnverified fields
        let summaryJSON = """
        {"id":"s-pause","activeRunId":"","lastRunStatus":"RUN_STATUS_PAUSED","lastPauseReason":4,"lastPauseDetail":"模型连续输出未解析的工具标记，已暂停","lastGoalUnverifiedReason":"目标未验证：超时"}
        """
        let summary = try JSONDecoder().decode(SessionSummaryDTO.self, from: Data(summaryJSON.utf8))
        assert(summary.lastRunStatus == .paused)
        assert(summary.lastPauseReason == .malformedToolCall)
        assert(summary.lastPauseDetail == "模型连续输出未解析的工具标记，已暂停")
        assert(summary.lastGoalUnverifiedReason == "目标未验证：超时")
        assert(RunStreamSupport.outcome(runID: "run-9", summary: summary) == .finished(.paused))

        let rec = try JSONDecoder().decode(
            RunRecordDTO.self,
            from: Data(#"{"runId":"run-9","sessionId":"s-pause","status":12,"pauseReason":"PAUSE_REASON_TURN_LIMIT","pauseDetail":"轮数上限","goalUnverifiedReason":"目标未验证"}"#.utf8)
        )
        assert(rec.status == .paused && rec.pauseReason == .turnLimit && rec.pauseDetail == "轮数上限" && rec.goalUnverifiedReason == "目标未验证")

        // 4. supportsContinueRun & SubmitTurnRequestDTO continueRun without userInput
        assert(!RunStreamSupport.supportsContinueRun(apiVersion: "v1.0.0"))
        assert(!RunStreamSupport.supportsContinueRun(apiVersion: "v1.1.0"))
        assert(RunStreamSupport.supportsContinueRun(apiVersion: "v1.2.0"))
        assert(RunStreamSupport.supportsContinueRun(apiVersion: "v1.10.0"))

        var contReq = SubmitTurnRequestDTO(
            projectId: "default",
            sessionId: "s-pause",
            userInput: nil,
            mainModelProfileId: "m-main",
            evaluatorModelProfileId: "m-eval",
            continueRun: true
        )
        contReq.continueRun = true
        let reqData = try JSONEncoder().encode(contReq)
        let reqObj = try JSONSerialization.jsonObject(with: reqData) as? [String: Any]
        assert(reqObj?["continueRun"] as? Bool == true)
        assert(reqObj?["userInput"] == nil)
        assert(reqObj?["evaluatorModelProfileId"] as? String == "m-eval")

        // 5. Reactive / Auto compact summary recognition & Evaluator usage category
        let reactiveCompact = ChatMessageDTO(role: "user", blocks: [.textBlock("[Reactive compact]\n摘要")], synthetic: true)
        let autoCompact = ChatMessageDTO(role: "user", blocks: [.textBlock("[Auto compact]\n摘要")], synthetic: true)
        assert(reactiveCompact.isCompactSummary && autoCompact.isCompactSummary)

        let evalUsage = try JSONDecoder().decode(
            UsageRecordDTO.self,
            from: Data(#"{"category":8,"usage":{"inputTokens":"120","outputTokens":"30"}}"#.utf8)
        )
        assert(!evalUsage.isMain && !evalUsage.isCompaction && evalUsage.category == "USAGE_CATEGORY_EVALUATOR")
        print("Pause / continue & goal evaluator DTO tests passed!")
    }

    static func testF01ToF05ModelsAndVision() throws {
        // F05: Vision model capability inference
        assert(!ModelCatalog.guessVision(model: "deepseek-chat"))
        assert(!ModelCatalog.guessVision(model: "deepseek-reasoner"))
        assert(!ModelCatalog.guessVision(model: "gpt-3.5-turbo"))
        assert(!ModelCatalog.guessVision(model: "o1-mini"))
        assert(!ModelCatalog.guessVision(model: "o3-mini"))
        assert(ModelCatalog.guessVision(model: "gpt-4o"))
        assert(ModelCatalog.guessVision(model: "claude-sonnet-4-5"))
        assert(ModelCatalog.guessVision(model: "deepseek-vl"))
        assert(ModelCatalog.guessVision(model: "qwen-vl-max"))
        assert(ModelCatalog.guessVision(model: "gemini-2.5-pro"))

        // F01–F04: Decode Checkpoint, SessionFileChangeSummary, GitWorkspaceStatus, RunEvent.checkpointCreated
        let listJSON = """
        {
          "checkpoints": [{
            "id": "cp_1234abcd",
            "sessionId": "s1",
            "createdAtUnixMs": "1760000000000",
            "anchorMessageCount": 2,
            "agentName": "main",
            "toolName": "bash",
            "title": "bash: echo hi > a.txt",
            "kind": "CHECKPOINT_KIND_TOOL",
            "changes": [{
              "relativePath": "a.txt",
              "after": {"sha256": "deadbeef", "sizeBytes": "3", "isExecutable": false},
              "addedLines": 1,
              "removedLines": 0
            }]
          }],
          "sessionChanges": [{
            "relativePath": "a.txt",
            "changeKind": "created",
            "addedLines": 1,
            "removedLines": 0,
            "touchCount": 1
          }],
          "maxTrackedFileBytes": "2097152",
          "maxWorkspaceScanFiles": 2500,
          "excludedDirectories": [".git", "node_modules"]
        }
        """
        let list = try JSONDecoder().decode(ListCheckpointsResponseDTO.self, from: Data(listJSON.utf8))
        assert(list.checkpoints.count == 1)
        assert(list.checkpoints[0].kind == .tool)
        assert(list.checkpoints[0].anchorMessageCount == 2)
        assert(list.sessionChanges.count == 1 && list.sessionChanges[0].changeKind == "created")
        assert(list.maxTrackedFileBytes == 2_097_152)

        let gitJSON = """
        {
          "status": {
            "isRepo": true,
            "branch": "main",
            "upstream": "origin/main",
            "ahead": 2,
            "behind": 0,
            "deliveryState": "GIT_DELIVERY_STATE_COMMITTED_UNPUSHED",
            "hasUncommittedChanges": false,
            "staged": [],
            "unstaged": [],
            "recentCommits": [{"hash":"abcdef123456","shortHash":"abcdef1","author":"Alice","relativeDate":"1 minute ago","subject":"feat: add feature","unpushed":true}]
          },
          "commitHash": "abcdef123456"
        }
        """
        let gitRes = try JSONDecoder().decode(RunGitActionResponseDTO.self, from: Data(gitJSON.utf8))
        assert(gitRes.status?.isRepo == true)
        assert(gitRes.status?.deliveryState == .committedUnpushed)
        assert(gitRes.status?.ahead == 2)
        assert(gitRes.status?.recentCommits.first?.unpushed == true)

        let cpEv = try JSONDecoder().decode(
            RunEventDTO.self,
            from: Data(#"{"runId":"r1","seq":"7","checkpointCreated":{"id":"cp_ev1","kind":1,"title":"write_file x.txt"}}"#.utf8)
        )
        assert(cpEv.checkpointCreated?.id == "cp_ev1")
        assert(cpEv.checkpointCreated?.kind == .tool)
        print("F01-F05 ClientKit DTO & vision tests passed!")
    }

    static func testBrowserTakeoverInput() {
        var page = BrowserPageStateDTO()
        func mode(floating: Bool = true, pending: Bool = false, payment: Bool = false) -> BrowserInputMode {
            BrowserInputMode.resolve(page: page, floating: floating, takeoverPending: pending, paymentPending: payment)
        }
        assert(mode(pending: true) == .preview)
        page.active = true
        assert(mode() == .preview)
        assert(mode(pending: true) == .takeOverOnPress)
        page.loginPage = true
        assert(mode() == .takeOverOnPress)
        assert(mode(floating: false) == .preview)
        assert(mode(payment: true) == .preview)
        page.paymentPromptPending = true
        assert(mode() == .preview)
        page.paymentPromptPending = false

        let down = BrowserInputEventDTO(kind: .mousePressed, x: 100, y: 50, button: "left")
        let move = BrowserInputEventDTO(kind: .mouseMoved, x: 140, y: 50, button: "left")
        let end = BrowserInputEventDTO(kind: .mouseMoved, x: 140.5, y: 50, button: "left")
        let up = BrowserInputEventDTO(kind: .mouseReleased, x: 140.5, y: 50, button: "left")
        for direct in [true, false] {
            var queue = BrowserInputQueue()
            queue.enqueue(down, mode: .preview, direct: direct)
            queue.enqueue(move, mode: mode(), direct: direct)
            queue.enqueue(up, mode: mode(), direct: direct)
            queue.enqueue(.init(kind: .mouseMoved, button: ""), mode: mode(), direct: direct)
            queue.enqueue(.init(kind: .mouseWheel), mode: mode(), direct: direct)
            queue.enqueue(.init(kind: .insertText, text: "test"), mode: mode(), direct: direct)
            assert(queue.popFirst() == nil)

            // Press before the worker announces user control. Release before its reply arrives.
            for input in [down, move, end, up] {
                queue.enqueue(input, mode: mode(), direct: direct)
            }
            queue.setController(.ai)
            assert(queue.popFirst() == .controller(.user))
            assert(queue.popFirst() == .input(down))
            assert(queue.popFirst() == .input(end))
            assert(queue.popFirst() == .input(up))
            assert(queue.popFirst() == .controller(.ai))
            assert(queue.popFirst() == nil)
        }
        page.controller = .user
        assert(mode(floating: false) == .user)
        var queue = BrowserInputQueue()
        queue.enqueue(down, mode: mode(), direct: true)
        queue.enqueue(up, mode: mode(), direct: true)
        assert(queue.popFirst() == .input(down))
        assert(queue.popFirst() == .input(up))
        assert(queue.popFirst() == nil)

        queue.enqueue(down, mode: .takeOverOnPress, direct: true)
        assert(queue.popFirst() == .controller(.user))
        assert(queue.popFirst() == .input(down))
        queue.enqueue(move, mode: .user, direct: true)
        queue.enqueue(up, mode: .user, direct: true)
        assert(queue.popFirst() == .input(move))
        assert(queue.popFirst() == .input(up))
        assert(queue.popFirst() == nil)
    }

    static func testX03X04BrowserAndToolFeatures() throws {
        let defaults = ExecutionPolicyDTO()
        let disabled = ExecutionPolicyDTO(toolFeatures: ToolFeaturePolicyDTO(browserEnabled: false))
        let enabled = ExecutionPolicyDTO(toolFeatures: ToolFeaturePolicyDTO(browserEnabled: true))
        assert(defaults.toolOverrides(inheriting: nil) == ToolFeaturePolicyDTO(browserEnabled: true))
        assert(defaults.toolOverrides(inheriting: disabled).browserEnabled == false)
        assert(disabled.toolOverrides(inheriting: enabled).browserEnabled == false)
        assert(enabled.toolOverrides(inheriting: disabled).browserEnabled == true)
        let otherTools = ExecutionPolicyDTO(toolFeatures: ToolFeaturePolicyDTO(teamToolsEnabled: false))
        assert(otherTools.toolOverrides(inheriting: defaults) == ToolFeaturePolicyDTO(browserEnabled: true, teamToolsEnabled: false))

        // 1. M07 explicitZeroFields includes tool_features.* leaf paths.
        let policy = ExecutionPolicyDTO(
            toolFeatures: ToolFeaturePolicyDTO(
                browserEnabled: false,
                teamToolsEnabled: false,
                taskGraphToolsEnabled: true
            )
        )
        let zeroFields = policy.explicitZeroFields ?? []
        assert(zeroFields.contains("tool_features.browser_enabled"))
        assert(zeroFields.contains("tool_features.team_tools_enabled"))
        assert(!zeroFields.contains("tool_features.task_graph_tools_enabled"))

        // 2. BrowserPiP overlay state transitions & centered floating geometry.
        assert(BrowserPiP.state(userControls: false, handoffPending: false, loginPage: false, paymentPrompt: false) == .compact)
        assert(BrowserPiP.state(userControls: true, handoffPending: false, loginPage: false, paymentPrompt: false) == .intervention)
        assert(BrowserPiP.state(userControls: false, handoffPending: true, loginPage: false, paymentPrompt: false) == .intervention)
        assert(BrowserPiP.state(userControls: false, handoffPending: false, loginPage: true, paymentPrompt: false) == .intervention)
        assert(BrowserPiP.state(userControls: false, handoffPending: false, loginPage: false, paymentPrompt: true) == .intervention)
        assert(!BrowserPiP.prefersLocalAuth(takeoverPending: false, handoffPending: false, loginPage: false, paymentPrompt: false))
        assert(BrowserPiP.prefersLocalAuth(takeoverPending: true, handoffPending: false, loginPage: false, paymentPrompt: false))
        assert(BrowserPiP.prefersLocalAuth(takeoverPending: false, handoffPending: true, loginPage: false, paymentPrompt: false))
        assert(BrowserPiP.prefersLocalAuth(takeoverPending: false, handoffPending: false, loginPage: true, paymentPrompt: false))
        assert(!BrowserPiP.prefersLocalAuth(takeoverPending: true, handoffPending: true, loginPage: true, paymentPrompt: true))

        let clampedSmall = BrowserPiP.clampSize(CGSize(width: 100, height: 80))
        assert(clampedSmall == BrowserPiP.minSize)
        let centered = BrowserPiP.centeredFrame(
            size: CGSize(width: 800, height: 520),
            around: CGRect(x: 100, y: 100, width: 1200, height: 800),
            visible: CGRect(x: 0, y: 0, width: 1920, height: 1080)
        )
        assert(centered.midX == 700 && centered.midY == 500)
        assert(!BrowserPiP.shouldHideOnRunEnd(otherRunActive: false, userControls: true, handoffPending: false, openedManually: false))
        assert(BrowserPiP.shouldHideOnRunEnd(otherRunActive: false, userControls: false, handoffPending: false, openedManually: false))

        // 3. BrowserGeometry coordinate mapping (view point -> page CSS pixels).
        let fitted = BrowserGeometry.fit(page: CGSize(width: 1280, height: 860), in: CGSize(width: 640, height: 500))
        assert(abs(fitted.width - 640) < 0.01 && abs(fitted.height - 430) < 0.01 && fitted.minX == 0 && fitted.minY == 0)
        let mapped = BrowserGeometry.pagePoint(CGPoint(x: 320, y: 215), page: CGSize(width: 1280, height: 860), in: CGSize(width: 640, height: 500))
        assert(mapped != nil && abs((mapped?.x ?? 0) - 640) < 0.5 && abs((mapped?.y ?? 0) - 430) < 0.5)
        assert(BrowserGeometry.pagePoint(CGPoint(x: 320, y: 490), page: CGSize(width: 1280, height: 860), in: CGSize(width: 640, height: 500)) == nil)

        // 4. BrowserStreamEventDTO, BrowserPageStateDTO, WorkerNodeInfoDTO.browserCapabilities, InterruptRequestDTO
        let streamJSON = """
        {
          "sessionId": "s-br",
          "state": {
            "sessionId": "s-br",
            "workerId": "w1",
            "active": true,
            "url": "https://passport.example.com/login",
            "title": "欢迎登录",
            "controller": "BROWSER_CONTROLLER_USER",
            "handoffReason": "请完成登录",
            "loginPage": true,
            "paymentPromptPending": false,
            "viewportWidth": 1280,
            "viewportHeight": 860
          },
          "jpegFrame": "/9j/4A==",
          "frameWidth": 1280,
          "frameHeight": 860,
          "frameSeq": "7"
        }
        """
        let streamEv = try JSONDecoder().decode(BrowserStreamEventDTO.self, from: Data(streamJSON.utf8))
        assert(streamEv.sessionId == "s-br")
        assert(streamEv.state?.active == true)
        assert(streamEv.state?.controller == .user)
        assert(streamEv.state?.loginPage == true)
        assert(streamEv.state?.handoffReason == "请完成登录")
        assert(streamEv.frameSeq == 7)
        assert(streamEv.jpegFrame?.count == 4)

        let workerJSON = """
        {"workerId":"w1","online":true,"browserCapabilities":{"available":true,"executableName":"Google Chrome","detail":"/Applications/Google Chrome.app"}}
        """
        let worker = try JSONDecoder().decode(WorkerNodeInfoDTO.self, from: Data(workerJSON.utf8))
        assert(worker.browserCapabilities?.available == true)
        assert(worker.browserCapabilities?.executableName == "Google Chrome")

        let takeoverJSON = """
        {"interruptId":"i1","runId":"r1","sessionId":"s-br","kind":"INTERRUPT_KIND_BROWSER_TAKEOVER","toolName":"browser_handoff","reason":"请登录"}
        """
        let takeover = try JSONDecoder().decode(InterruptRequestDTO.self, from: Data(takeoverJSON.utf8))
        assert(takeover.isBrowserTakeover && !takeover.isBrowserPayment)

        let paymentJSON = """
        {"interruptId":"i2","runId":"r1","sessionId":"s-br","kind":"INTERRUPT_KIND_TOOL_APPROVAL","toolName":"browser_click","reason":"支付确认"}
        """
        let payment = try JSONDecoder().decode(InterruptRequestDTO.self, from: Data(paymentJSON.utf8))
        assert(payment.isBrowserPayment && !payment.isBrowserTakeover)

        print("X03-X04 browser & M07 tool feature ClientKit tests passed!")
    }
}

extension ClientKitTestRunner {
    static func testDesktopFeatures() throws {
        var qwen = ModelProfileDTO()
        qwen.id = "qwen"
        qwen.baseUrl = "https://dashscope.aliyuncs.com/compatible-mode/v1"
        precondition(qwen.supportsModelBalance && qwen.billingVendor == .qwen)
        precondition(VoiceInputSupport.profile(in: [qwen], selectedID: "") == nil)
        qwen.hasApiKey = true
        var other = qwen
        other.id = "other"
        other.baseUrl = "https://workspace.cn-beijing.maas.aliyuncs.com/v1"
        precondition(VoiceInputSupport.profile(in: [qwen, other], selectedID: other.id) == other)
        other.baseUrl = "https://api.x.ai/v1"
        precondition(other.billingVendor == .xai)
        precondition(VoiceInputSupport.profile(in: [other, qwen], selectedID: other.id) == qwen)
        precondition(ProviderBalanceAmount(currency: "USD", value: "0.00").display == "$0.00")
        for host in ["http://api.x.ai", "https://api.x.ai.invalid", "https://dashscope.aliyuncs.com.example", "https://user@dashscope.aliyuncs.com"] {
            other.baseUrl = host
            precondition(!other.supportsModelBalance)
        }

        var wav = Data("RIFF".utf8) + Data([38, 0, 0, 0]) + Data("WAVEfmt ".utf8)
        wav += Data([16,0,0,0,1,0,1,0,128,62,0,0,0,125,0,0,2,0,16,0])
        wav += Data("data".utf8) + Data([2,0,0,0,0,0])
        precondition(VoiceInputSupport.isSilent(wav))
        wav[44] = 31
        precondition(VoiceInputSupport.isSilent(wav))
        wav[45] = 128
        precondition(!VoiceInputSupport.isSilent(wav))
        precondition(VoiceInputSupport.isSilent(Data(wav.prefix(12))))
        let hints = VoiceInputSupport.hints(workspace: "Project A", title: "运行 Go tests", draft: "运行  Go\ntests",
                                            window: ["project a", "AXSecureTextField", "Xcode"])
        precondition(hints.count == 4 && hints.contains("运行 Go tests") && hints.contains("Project A") && hints.contains("Xcode"))
        precondition(hints.last?.contains("HarnessGroup") == true)
        let long = VoiceInputSupport.hints(workspace: "My Repo", title: "语音测试", draft: String(repeating: "好", count: 500),
                                           window: ["one", "two", "three"])
        precondition(long.count == 5 && long.allSatisfy { $0.unicodeScalars.count <= 400 })
        for field in ["AXSecureTextField", "Password", "验证码", "API_Key", "AccessKey Secret", "sk-abcdef123456"] {
            precondition(VoiceInputSupport.sensitive(field))
        }
        let local = VoiceInputSupport.hints(workspace: "Repo", title: "翻译 README", draft: "保持 Markdown", window: [])
        precondition(local.count == 4 && local.contains("保持 Markdown"))

        let a = RunNotice(endpoint: "a", session: "sid", run: "run")
        let b = RunNotice(endpoint: "b", session: "sid", run: "run")
        precondition(RunNotice(payload: a.payload) == a && RunNotice(payload: ["session": "sid"]) == nil)
        let sessions = try JSONDecoder().decode([SessionSummaryDTO].self, from: Data(#"[{"id":"other"},{"id":"sid","projectId":"project"}]"#.utf8))
        precondition(a.target(in: sessions, endpointID: "a")?.projectId == "project")
        precondition(a.target(in: sessions, endpointID: "b") == nil && a.target(in: [], endpointID: "a") == nil)
        var history = RunNoticeHistory()
        precondition(history.consume(a, status: .running, enabled: true, active: false) == nil)
        precondition(history.consume(a, status: .completed, enabled: true, active: false) == "任务已完成")
        precondition(history.consume(a, status: .completed, enabled: true, active: false) == nil)
        precondition(history.consume(b, status: .failedWorkerLost, enabled: true, active: false) == "任务执行失败")
        let stored = try JSONEncoder().encode(history.recent)
        var restored = RunNoticeHistory(recent: try JSONDecoder().decode([RunNotice].self, from: stored))
        precondition(restored.consume(b, status: .failed, enabled: true, active: false) == nil)
        for (status, enabled, active) in [(RunStatusDTO.failed, true, true), (.completed, false, false),
                                           (.paused, true, false), (.cancelled, true, false)] {
            var silent = RunNoticeHistory()
            precondition(silent.consume(a, status: status, enabled: enabled, active: active) == nil)
            precondition(silent.consume(a, status: status, enabled: true, active: false) == nil)
        }
        print("U01–U03 desktop feature tests passed!")
    }

    static func testS10ToS13SessionAndActivityFeatures() throws {
        // S10 & S11: SessionSummaryDTO decodes chatOnly, planMode, planPendingApproval, goalStatus, goalPaused, manualTitle.
        let detailJSON = """
        {
          "summary": {
            "id": "sess-10",
            "projectId": "proj-1",
            "title": "修复鉴权问题",
            "chatOnly": true,
            "planMode": true,
            "planPendingApproval": true,
            "goalCondition": "全部单测通过",
            "goalStatus": "GOAL_STATUS_MET",
            "goalPaused": false,
            "manualTitle": true
          },
          "messages": [
            {"id":"c1","role":"user","synthetic":true,"blocks":[{"text":"[Manual compact]\\n摘要"}]}
          ],
          "goalReviewEntries": [
            {"runId":"r1","outcome":"GOAL_STATUS_MET","reason":"全部通过","blockCount":1,"createdAtUnixMs":"1734500001000"}
          ],
          "activityLogs": [
            {"id":"act-1","sessionId":"sess-10","runId":"r1","category":"ACTIVITY_CATEGORY_COMPACTION","source":"压缩","summary":"上下文压缩完成","createdAtUnixMs":"1734500002000"},
            {"id":"act-2","sessionId":"sess-10","runId":"r1","category":"ACTIVITY_CATEGORY_SUBAGENT","source":"委派","summary":"子智能体完成","createdAtUnixMs":"1734500003000"}
          ],
          "usageRecords": [
            {"id":"u1","category":"USAGE_CATEGORY_MAIN","providerName":"P","model":"m","runId":"r1","sessionId":"sess-10","usage":{"inputTokens":"1000","outputTokens":"200"}},
            {"id":"u2","category":"USAGE_CATEGORY_EVALUATOR","providerName":"P","model":"m","runId":"r1","sessionId":"sess-10","usage":{"inputTokens":"400","outputTokens":"40"}},
            {"id":"u3","category":"USAGE_CATEGORY_TITLE","providerName":"Aux","model":"mini","runId":"r1","sessionId":"sess-10","usage":{"inputTokens":"150","outputTokens":"15"}},
            {"id":"u3","category":"USAGE_CATEGORY_TITLE","providerName":"Aux","model":"mini","runId":"r1","sessionId":"sess-10","usage":{"inputTokens":"150","outputTokens":"15"}},
            {"id":"u4","category":"USAGE_CATEGORY_COMPACTION","providerName":"Aux","model":"mini","runId":"r2","sessionId":"sess-10","usage":{"inputTokens":"900","outputTokens":"100"}}
          ]
        }
        """
        let detail = try JSONDecoder().decode(SessionDetailDTO.self, from: Data(detailJSON.utf8))
        guard let sum = detail.summary else { fatalError("missing summary") }
        precondition(sum.chatOnly && sum.planMode && sum.planPendingApproval && sum.manualTitle)
        precondition(sum.goalCondition == "全部单测通过" && sum.goalStatus == .met && !sum.goalPaused)
        precondition(detail.goalReviewEntries.count == 1 && detail.goalReviewEntries[0].outcome == .met)
        precondition(detail.activityLogs.count == 2 && detail.activityLogs[0].category == .compaction && detail.activityLogs[1].category == .subagent)

        // S13: ConversationUsage deduplicates u3, preserves pre-compaction main + all auxiliary categories!
        let cu = ConversationUsage(detail)
        precondition(cu.allRecords.count == 4, "duplicate usage record u3 must be deduplicated")
        precondition(cu.historyMainInput == 1000 && cu.historyMainOutput == 200)
        precondition(cu.totalHistoryTokens == 1000 + 200 + 400 + 40 + 150 + 15 + 900 + 100)
        precondition(cu.auxiliaryBreakdown.count == 3)
        precondition(cu.auxiliaryBreakdown.contains { $0.category == "USAGE_CATEGORY_EVALUATOR" && $0.label == "目标评估" })
        precondition(cu.auxiliaryBreakdown.contains { $0.category == "USAGE_CATEGORY_TITLE" && $0.label == "自动标题" && $0.callCount == 1 })
        precondition(cu.auxiliaryBreakdown.contains { $0.category == "USAGE_CATEGORY_COMPACTION" && $0.label == "上下文压缩" })

        // Keepalive detection & API version feature gate.
        let actEvent = try JSONDecoder().decode(RunEventDTO.self, from: Data(#"{"runId":"r1","sessionId":"sess-10","seq":"0","activityLogged":{"id":"a1","category":"ACTIVITY_CATEGORY_MEMORY","source":"记忆","summary":"筛选记忆"}}"#.utf8))
        precondition(!RunStreamSupport.isKeepalive(actEvent))
        precondition(actEvent.activityLogged?.category == .memory)
        precondition(RunStreamSupport.supportsSessionState(apiVersion: "v1.5.0"))
        precondition(!RunStreamSupport.supportsSessionState(apiVersion: "v1.4.0"))

        print("S10–S13 ClientKit DTO, usage & activity tests passed!")
    }

    static func testF10SkillsDocumentBundledFilesAndImport() throws {
        // 1. SkillBundleDTO & SkillFileDTO roundtrip preserves bundled files + executable bit.
        let bundle = SkillBundleDTO(
            id: "sk-f10",
            scope: "project",
            name: "deploy-check",
            description: "Run deploy verification",
            skillMd: "---\nname: deploy-check\ndescription: Run deploy verification\n---\n\n# Steps\n",
            bundledFiles: [
                SkillFileDTO(relPath: "scripts/check.sh", content: Data("#!/bin/sh\necho ok\n".utf8), executable: true),
                SkillFileDTO(relPath: "README.txt", content: Data("notes".utf8), executable: false),
            ]
        )
        let encoded = try JSONEncoder().encode(bundle)
        let decoded = try JSONDecoder().decode(SkillBundleDTO.self, from: encoded)
        precondition(decoded == bundle, "SkillBundleDTO must roundtrip bundledFiles & executable bit")
        precondition(decoded.bundledFiles.count == 2 && decoded.bundledFiles[0].executable && !decoded.bundledFiles[1].executable)

        // Legacy ProtoJSON omitting bundledFiles still decodes cleanly.
        let legacy = try JSONDecoder().decode(
            SkillBundleDTO.self,
            from: Data(#"{"id":"sk-old","name":"legacy","skillMd":"body"}"#.utf8)
        )
        precondition(legacy.bundledFiles.isEmpty && legacy.scope == "global")

        // 2. SubmitTurnRequestDTO encodes useSkillIdsOverride and skillIdsOverride (including empty override).
        var req = SubmitTurnRequestDTO(projectId: "p1", sessionId: "s1")
        req.useSkillIdsOverride = true
        req.skillIdsOverride = []
        let reqData = try JSONEncoder().encode(req)
        let reqObj = try JSONSerialization.jsonObject(with: reqData) as? [String: Any]
        precondition(reqObj?["useSkillIdsOverride"] as? Bool == true)
        precondition((reqObj?["skillIdsOverride"] as? [String])?.isEmpty == true)

        // 3. SkillDocument validation rules.
        precondition(SkillDocument.validateMarkdown(SkillDocument.template(name: "valid_skill-1")) == nil)
        precondition(SkillDocument.validateMarkdown("missing frontmatter") != nil)
        precondition(SkillDocument.validateMarkdown("---\nname: 1bad\ndescription: x\n---\n") != nil)
        precondition(SkillDocument.validateMarkdown("---\nname: good\n---\n") != nil)
        if case .success = SkillDocument.normalizeBundledRelPath("../evil.sh") {
            fatalError("Expected path traversal to be rejected")
        }
        if case .success = SkillDocument.normalizeBundledRelPath("SKILL.md") {
            fatalError("Expected SKILL.md collision to be rejected")
        }

        // 4. Import from single SKILL.md, directory, and .zip archive preserving +x bit.
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory.appendingPathComponent("hg-f10-test-\(UUID().uuidString)")
        let skillDir = tmp.appendingPathComponent("pkg-skill")
        let scriptsDir = skillDir.appendingPathComponent("scripts")
        try fm.createDirectory(at: scriptsDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tmp) }

        let mdFile = skillDir.appendingPathComponent("SKILL.md")
        try "---\nname: zip-demo\ndescription: Imported from zip\n---\n\n# Demo\n".write(to: mdFile, atomically: true, encoding: .utf8)
        let scriptFile = scriptsDir.appendingPathComponent("run.sh")
        try "#!/bin/sh\necho hi\n".write(to: scriptFile, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: scriptFile.path)
        let dataFile = skillDir.appendingPathComponent("data.txt")
        try "plain".write(to: dataFile, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o644], ofItemAtPath: dataFile.path)

        let fromMd = try SkillDocument.importPackage(from: mdFile, scope: "global")
        precondition(fromMd.name == "zip-demo" && fromMd.scope == "global" && fromMd.bundledFiles.isEmpty)

        let fromDir = try SkillDocument.importPackage(from: skillDir, scope: "project")
        precondition(fromDir.name == "zip-demo" && fromDir.bundledFiles.count == 2)
        let dirScript = fromDir.bundledFiles.first { $0.relPath == "scripts/run.sh" }
        let dirData = fromDir.bundledFiles.first { $0.relPath == "data.txt" }
        precondition(dirScript?.executable == true && dirData?.executable == false)

        // Create ZIP archive using ditto -c -k --keepParent and import it.
        let zipURL = tmp.appendingPathComponent("pkg-skill.zip")
        let zipProc = Process()
        zipProc.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        zipProc.arguments = ["-c", "-k", "--keepParent", skillDir.path, zipURL.path]
        try zipProc.run()
        zipProc.waitUntilExit()
        precondition(zipProc.terminationStatus == 0, "ditto zip creation failed")

        let fromZip = try SkillDocument.importPackage(from: zipURL, scope: "project")
        precondition(fromZip.name == "zip-demo" && fromZip.description == "Imported from zip")
        precondition(fromZip.bundledFiles.count == 2)
        let zipScript = fromZip.bundledFiles.first { $0.relPath == "scripts/run.sh" }
        let zipData = fromZip.bundledFiles.first { $0.relPath == "data.txt" }
        precondition(zipScript?.executable == true && zipData?.executable == false)

        print("F10 SkillDocument, bundled files & ZIP import tests passed!")
    }

    static func testK01ToK05MemoryAndHooksDTOsAndValidation() throws {
        // 1. MemoryPolicyDTO & MemoryConsolidationStateDTO roundtrip
        let stateJSON = """
        {"lastConsolidatedAtUnixMs":"1734500009000","writesSinceLastConsolidation":7,"hasBackup":true,"lastBackupAtUnixMs":"1734500008000"}
        """
        let state = try JSONDecoder().decode(MemoryConsolidationStateDTO.self, from: Data(stateJSON.utf8))
        precondition(state.lastConsolidatedAtUnixMs == 1734500009000)
        precondition(state.writesSinceLastConsolidation == 7)
        precondition(state.hasBackup && state.lastBackupAtUnixMs == 1734500008000)

        var policy = ExecutionPolicyDTO()
        policy.memory = MemoryPolicyDTO(disabled: false, autoExtractDisabled: true, consolidateThreshold: 12)
        policy.hooksDisabled = false
        policy.hooks = [
            ShellHookSpecDTO(stage: "HOOK_STAGE_PRE_TOOL_USE", matcher: "bash|write_file", command: "echo ok", timeoutSec: 10, disabled: false, name: "check")
        ]
        let encoded = try JSONEncoder().encode(policy)
        let decoded = try JSONDecoder().decode(ExecutionPolicyDTO.self, from: encoded)
        precondition(decoded == policy)

        // 2. ShellHookSpecDTO validation
        precondition(ShellHookSpecDTO.validate(policy.hooks![0]) == nil)
        precondition(ShellHookSpecDTO.validate(ShellHookSpecDTO(stage: "INVALID", matcher: "*", command: "echo")) != nil)
        precondition(ShellHookSpecDTO.validate(ShellHookSpecDTO(stage: "HOOK_STAGE_PRE_TOOL_USE", matcher: "*", command: "   ")) != nil)
        precondition(ShellHookSpecDTO.validate(ShellHookSpecDTO(stage: "HOOK_STAGE_PRE_TOOL_USE", matcher: "[bad", command: "echo")) != nil)

        print("K01–K05 ClientKit memory & shell hooks tests passed!")
    }

    static func testX01X02AcpModelsRoundtrip() throws {
        let cfg = AcpAgentConfigDTO(
            id: "acp_1",
            name: "gemini",
            command: "/opt/homebrew/bin/gemini",
            args: ["--experimental-acp"],
            env: ["FOO": "bar"],
            secretEnvKeys: ["GEMINI_API_KEY"],
            preserveSecretKeys: ["GEMINI_API_KEY"],
            defaultMode: "plan",
            authMethodID: "oauth",
            passMcpServers: true,
            enabled: true,
            updatedAtMs: 1734500000000
        )
        precondition(cfg.commandPreview == "/opt/homebrew/bin/gemini --experimental-acp")
        let encoded = try JSONEncoder().encode(cfg)
        let decoded = try JSONDecoder().decode(AcpAgentConfigDTO.self, from: encoded)
        precondition(decoded == cfg)

        let detectJSON = """
        {"agents":[{"id":"","name":"grok-build","command":"/usr/local/bin/grok","args":["agent","stdio"],"pass_mcp_servers":true,"enabled":true}],"saved":1,"detail":"ok"}
        """
        let detectRes = try JSONDecoder().decode(AcpDetectResponseDTO.self, from: Data(detectJSON.utf8))
        precondition(detectRes.agents.count == 1 && detectRes.saved == 1)
        precondition(detectRes.agents[0].name == "grok-build")
        precondition(detectRes.agents[0].commandPreview == "/usr/local/bin/grok agent stdio")

        let testJSON = """
        {"ok":true,"message":"connected","agent_info":"Gemini CLI 1.0","protocol_version":1,"supports_load_session":true,"auth_methods":[{"id":"oauth","name":"OAuth"}]}
        """
        let testRes = try JSONDecoder().decode(AcpTestResponseDTO.self, from: Data(testJSON.utf8))
        precondition(testRes.ok && testRes.protocolVersion == 1 && testRes.supportsLoadSession == true && testRes.authMethods?.first?.id == "oauth")
        precondition(testRes.sessionWarning == nil)

        let grokJSON = """
        {"ok":true,"message":"ACP v1","session_warning":"请在目标工作节点运行 grok login","available_models":[{"id":"default","name":"Auto"}],"default_model_id":"default"}
        """
        let grok = try JSONDecoder().decode(AcpTestResponseDTO.self, from: Data(grokJSON.utf8))
        precondition(grok.ok && grok.sessionWarning?.contains("grok login") == true)
        precondition(grok.availableModels?.first?.displayLabel == "Auto (default)" && grok.defaultModelID == "default")

        let auditJSON = """
        {"id":"acpaud_1","project_id":"p1","session_id":"s1","run_id":"r1","agent":"gemini","acp_session_id":"ext_1","started_at_ms":1000,"duration_ms":2500,"tool_calls":4,"files_changed":["a.swift"],"stop_reason":"end_turn","worktree":"wt_1"}
        """
        let audit = try JSONDecoder().decode(AcpAuditRecordDTO.self, from: Data(auditJSON.utf8))
        precondition(audit.agent == "gemini" && audit.acpSessionID == "ext_1" && audit.filesChanged == ["a.swift"] && audit.worktree == "wt_1")

        let acpTaskJSON = """
        {"id":"acp_123","runId":"r1","sessionId":"s1","kind":"acp","status":"running","startedAtMs":1000,"finishedAtMs":0,"requestJson":"{\\"agent\\":\\"antigravity\\",\\"prompt\\":\\"check weather\\"}"}
        """
        let acpTask = try JSONDecoder().decode(BackgroundTaskDTO.self, from: Data(acpTaskJSON.utf8))
        precondition(acpTask.isAcp && acpTask.acpAgentName == "antigravity")
        precondition(acpTask.acpDisplayTitle == "外部智能体 antigravity")
        precondition(acpTask.acpRunningText == "外部智能体 antigravity 正在运行…")

        let acpUnnamedJSON = """
        {"id":"acp_124","runId":"r1","sessionId":"s1","kind":"acp","status":"completed","startedAtMs":1000,"finishedAtMs":2000}
        """
        let acpUnnamed = try JSONDecoder().decode(BackgroundTaskDTO.self, from: Data(acpUnnamedJSON.utf8))
        precondition(acpUnnamed.isAcp && acpUnnamed.acpAgentName == nil && acpUnnamed.acpDisplayTitle == "外部智能体")

        let agCfg = AcpAgentConfigDTO(
            id: "acp_ag",
            name: "antigravity",
            command: "agy",
            args: ["acp"],
            mainModel: "gemini-3-pro",
            mainReasoningEffort: "high",
            subagentModel: "gemini-3-flash",
            subagentReasoningEffort: "low",
            compactionModel: "gemini-2.5-flash",
            compactionReasoningEffort: "minimal"
        )
        let agCfgData = try JSONEncoder().encode(agCfg)
        let agCfgDecoded = try JSONDecoder().decode(AcpAgentConfigDTO.self, from: agCfgData)
        precondition(agCfgDecoded == agCfg && agCfgDecoded.hasModelConfig)
        precondition(!AcpAgentConfigDTO(id: "acp_empty", name: "empty", command: "cmd").hasModelConfig)

        let probeJSON = """
        {"ok":true,"message":"ok","available_models":[{"id":"gemini-4-neon","name":"Gemini Neon"}],"available_reasoning_efforts":[{"id":"high","name":"High"}],"default_model_id":"gemini-4-neon"}
        """
        let probeResp = try JSONDecoder().decode(AcpTestResponseDTO.self, from: Data(probeJSON.utf8))
        precondition(probeResp.availableModels?.count == 1 && probeResp.availableModels?.first?.displayLabel == "Gemini Neon (gemini-4-neon)")
        precondition(probeResp.availableReasoningEfforts?.first?.id == "high")
        precondition(probeResp.defaultModelID == "gemini-4-neon")

        print("X01–X02 ClientKit ACP models tests passed!")
    }

    static func testBatch2UsageReconciliationAndDTOs() throws {
        // G1: SubmitTurnRequestDTO clientRequestId roundtrip.
        var req = SubmitTurnRequestDTO(projectId: "p1", sessionId: "s1")
        req.clientRequestId = "req-uuid-123"
        let reqData = try JSONEncoder().encode(req)
        let reqDecoded = try JSONDecoder().decode(SubmitTurnRequestDTO.self, from: reqData)
        precondition(reqDecoded.clientRequestId == "req-uuid-123")

        // 39: SessionSummaryDTO autoTitled decoding.
        let summaryJSON = #"{"id":"s1","projectId":"p1","title":"已生成标题","manualTitle":false,"autoTitled":true}"#
        let summary = try JSONDecoder().decode(SessionSummaryDTO.self, from: Data(summaryJSON.utf8))
        precondition(summary.autoTitled && !summary.manualTitle)

        // G3: UsageRecordDTO new fields & ConversationUsage per-run reconciliation.
        let detailJSON = """
        {
          "summary": {"id":"s1","projectId":"p1","title":"T","autoTitled":true},
          "usageRecords": [
            {
              "id":"u1","category":"USAGE_CATEGORY_MAIN","providerName":"openai","model":"gpt-5",
              "usage":{"inputTokens":"1000","outputTokens":"200","cacheReadTokens":"800","cacheWriteTokens":"0"},
              "recordedAtUnixMs":"1000","runId":"run-1","sessionId":"s1",
              "cacheReported":true,"logicalRound":1,"attemptCount":2,"retryReason":"429 rate limit"
            },
            {
              "id":"u2","category":"USAGE_CATEGORY_TITLE","providerName":"openai","model":"gpt-5-mini",
              "usage":{"inputTokens":"300","outputTokens":"20","cacheReadTokens":"0","cacheWriteTokens":"0"},
              "recordedAtUnixMs":"2000","runId":"run-1","sessionId":"s1",
              "cacheReported":false,"logicalRound":0,"attemptCount":1,"retryReason":""
            }
          ]
        }
        """
        let detail = try JSONDecoder().decode(SessionDetailDTO.self, from: Data(detailJSON.utf8))
        let usage = ConversationUsage(detail)
        precondition(usage.totalPhysicalAttempts == 3)
        precondition(usage.totalCacheReadTokens == 800)
        precondition(usage.totalUncachedInputTokens == 200)
        precondition(usage.totalCacheUnreportedInputTokens == 300)
        precondition(usage.runReconciliations.count == 1)
        let runRec = usage.runReconciliations[0]
        precondition(runRec.runId == "run-1")
        precondition(runRec.logicalRounds == 1)
        precondition(runRec.physicalAttempts == 3)
        precondition(runRec.cacheReadTokens == 800)
        precondition(runRec.uncachedInputTokens == 200)
        precondition(runRec.cacheUnreportedInputTokens == 300)
        precondition(runRec.retryReasons == ["429 rate limit"])
        precondition(runRec.categories == ["主对话", "自动标题"])

        print("Batch 2 G1/G3/39 ClientKit tests passed!")
    }

    static func testRelayStreamAndQuicDefaultDisabled() throws {
        // 1. NAT hole-punched QUIC direct P2P must be enabled by default (with automatic Control relay fallback).
        precondition(QuicDirectConfig.enabled, "QUIC direct / NAT hole punching must default to enabled")

        // 2. RelayWorkersResponseDTO decoding.
        let workersJSON = """
        {"available":true,"default_worker_id":"w-1","workers":[{"worker_id":"w-1","hostname":"mac-worker","os":"darwin","arch":"arm64","online":true,"relay_ready":true}]}
        """
        let decodedWorkers = try JSONDecoder().decode(RelayWorkersResponseDTO.self, from: Data(workersJSON.utf8))
        precondition(decodedWorkers.available && decodedWorkers.defaultWorkerId == "w-1")
        precondition(decodedWorkers.workers?.count == 1 && decodedWorkers.workers?[0].relayReady == true)

        // 3. RelayFrameParser handles split frames, keepalive, control JSON, and binary data.
        func makeFrame(type: UInt8, payload: Data) -> Data {
            var d = Data([type])
            var len = UInt32(payload.count).bigEndian
            d.append(Data(bytes: &len, count: 4))
            d.append(payload)
            return d
        }
        let fKeepalive = makeFrame(type: RelayFrameParser.wireKeepalive, payload: Data())
        let ctrlPayload = Data(#"{"op":"open_ack","ok":true,"stream_id":"rs_1"}"#.utf8)
        let fCtrl = makeFrame(type: RelayFrameParser.wireControlJSON, payload: ctrlPayload)
        let dataPayload = Data("hello relay".utf8)
        let fData = makeFrame(type: RelayFrameParser.wireData, payload: dataPayload)

        var wire = Data()
        wire.append(fKeepalive)
        wire.append(fCtrl)
        wire.append(fData)

        var parser = RelayFrameParser()
        var frames: [(type: UInt8, payload: Data)] = []
        for byte in wire {
            parser.appendByte(byte)
            while let f = try parser.nextFrame() {
                frames.append(f)
            }
        }
        precondition(frames.count == 3)
        precondition(frames[0].type == RelayFrameParser.wireKeepalive && frames[0].payload.isEmpty)
        precondition(frames[1].type == RelayFrameParser.wireControlJSON && frames[1].payload == ctrlPayload)
        precondition(frames[2].type == RelayFrameParser.wireData && frames[2].payload == dataPayload)
        let trailingFrame = try parser.nextFrame()
        precondition(trailingFrame == nil)

        // 4. Oversize frame length must throw protocolViolation.
        var badParser = RelayFrameParser()
        var hugeLen = UInt32(RelayFrameParser.maxFrameBytes + 1).bigEndian
        var badHeader = Data([RelayFrameParser.wireData])
        badHeader.append(Data(bytes: &hugeLen, count: 4))
        badParser.append(badHeader)
        var threwOversize = false
        do {
            _ = try badParser.nextFrame()
        } catch RelayStreamError.protocolViolation {
            threwOversize = true
        }
        precondition(threwOversize, "Oversize relay frame must throw protocolViolation")

        // 5. TransportConfigDTO JSON encode/decode round-trip.
        let cfgOn = try JSONDecoder().decode(TransportConfigDTO.self, from: Data(#"{"quic_direct_enabled":true}"#.utf8))
        precondition(cfgOn.quicDirectEnabled)
        let cfgOffData = try JSONEncoder().encode(TransportConfigDTO(quicDirectEnabled: false))
        let cfgOff = try JSONDecoder().decode(TransportConfigDTO.self, from: cfgOffData)
        precondition(!cfgOff.quicDirectEnabled)

        print("Relay stream & QUIC default-disabled tests passed!")
    }

    static func testDiagnosticsExportAndBundle() throws {
        // 1. Decode DiagnosticsExportResponseDTO from control-plane JSON.
        let json = #"""
        {
          "exported_at_unix_ms": 1767000005000,
          "instance_id": "ctrl-1",
          "control_version": "0.1.99",
          "window_since_unix_ms": 1767000000000,
          "window_until_unix_ms": 1767000005000,
          "session": {
            "session_id": "sess-browser-1",
            "project_id": "shopping",
            "title": "老管家洁厕啫喱购买建议",
            "created_at_unix_ms": 1767000000500,
            "updated_at_unix_ms": 1767000004000,
            "last_run_status": "RUN_STATUS_COMPLETED",
            "runs": [
              {
                "run_id": "run-b1",
                "worker_id": "worker-mac-1",
                "status": "RUN_STATUS_COMPLETED",
                "started_at_unix_ms": 1767000001000,
                "finished_at_unix_ms": 1767000003000
              }
            ]
          },
          "control_plane": {
            "log_path": "/var/log/control-diagnostics.jsonl",
            "line_count": 1,
            "truncated": false,
            "jsonl": "{\"event\":\"run_dispatched\",\"session_id\":\"sess-browser-1\",\"run_id\":\"run-b1\"}\n"
          },
          "workers": [
            {
              "worker_id": "worker-mac-1",
              "hostname": "macbook",
              "os": "darwin",
              "arch": "arm64",
              "status": "ok",
              "diagnostics_line_count": 1,
              "diagnostics_jsonl": "{\"event\":\"turn_start\",\"session_id\":\"sess-browser-1\"}\n",
              "runtime_log_line_count": 1,
              "runtime_log": "2026-12-29T00:00:01Z WARN chrome_stderr: CDP connection closed\n"
            },
            {
              "worker_id": "worker-offline-2",
              "status": "offline",
              "error": "worker is currently offline",
              "diagnostics_line_count": 0,
              "runtime_log_line_count": 0
            }
          ],
          "warnings": ["worker worker-offline-2 is offline; logs unavailable"]
        }
        """#
        let response = try JSONDecoder().decode(DiagnosticsExportResponseDTO.self, from: Data(json.utf8))
        precondition(response.session?.sessionId == "sess-browser-1")
        precondition(response.controlPlane.lineCount == 1)
        precondition(response.workers.count == 2 && response.workers[0].status == "ok" && response.workers[1].status == "offline")

        // 2. Filename suggestion.
        let suggested = DiagnosticsBundleBuilder.suggestedFilename(sessionID: "sess-browser-1")
        precondition(suggested.hasPrefix("harness-diagnostics-sess-browser-") && suggested.hasSuffix(".zip"))
        let latestName = DiagnosticsBundleBuilder.suggestedFilename(sessionID: nil)
        precondition(latestName.hasPrefix("harness-diagnostics-latest-"))

        // 3. Client JSONL filtering + ZIP archive creation & extraction verification.
        let fm = FileManager.default
        let tmpDir = fm.temporaryDirectory.appendingPathComponent("hg-diag-test-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tmpDir) }

        let clientLogURL = tmpDir.appendingPathComponent("client-diagnostics.jsonl")
        let clientLines = [
            #"{"ts_unix_ms":1767000001500,"event":"ui_error_shown","session_id":"sess-browser-1"}"#, // match by session
            #"{"ts_unix_ms":1767000002000,"event":"run_stream_interrupted","run_id":"run-b1"}"#, // match by run
            #"{"ts_unix_ms":1767000002500,"event":"app_launch"}"#, // match by window (unscoped)
            #"{"ts_unix_ms":1767000002600,"event":"ui_error_shown","session_id":"other-sess"}"#, // excluded
            #"{"ts_unix_ms":1766000000000,"event":"app_launch"}"#, // excluded (out of window)
        ].joined(separator: "\n") + "\n"
        try clientLines.write(to: clientLogURL, atomically: true, encoding: .utf8)

        let zipURL = tmpDir.appendingPathComponent("bundle.zip")
        let result = try DiagnosticsBundleBuilder.writeZipArchive(
            response: response,
            to: zipURL,
            clientLogURL: clientLogURL
        )
        precondition(fm.fileExists(atPath: zipURL.path))
        precondition(result.controlLineCount == 1)
        precondition(result.workerCount == 2 && result.okWorkerCount == 1)
        precondition(result.clientLineCount == 3)
        precondition(result.warnings.count == 1)

        // Unzip and verify expected files exist with non-empty contents.
        let unzipDir = tmpDir.appendingPathComponent("unzipped", isDirectory: true)
        try fm.createDirectory(at: unzipDir, withIntermediateDirectories: true)
        let unzip = Process()
        unzip.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        unzip.arguments = ["-x", "-k", zipURL.path, unzipDir.path]
        try unzip.run()
        unzip.waitUntilExit()
        precondition(unzip.terminationStatus == 0, "ditto unzip failed")

        let root = unzipDir.appendingPathComponent("bundle", isDirectory: true)
        for file in [
            "README.txt",
            "summary.json",
            "control-diagnostics.jsonl",
            "worker-worker-mac-1-diagnostics.jsonl",
            "worker-worker-mac-1-runtime.log",
            "client-diagnostics.jsonl",
        ] {
            let path = root.appendingPathComponent(file).path
            precondition(fm.fileExists(atPath: path), "Missing \(file) in diagnostics zip")
        }
        let runtimeLog = try String(contentsOf: root.appendingPathComponent("worker-worker-mac-1-runtime.log"), encoding: .utf8)
        precondition(runtimeLog.contains("chrome_stderr"))
        let filteredClient = try String(contentsOf: root.appendingPathComponent("client-diagnostics.jsonl"), encoding: .utf8)
        precondition(!filteredClient.contains("other-sess") && filteredClient.contains("sess-browser-1") && filteredClient.contains("run-b1"))
        print("Diagnostics export & zip bundle tests passed!")
    }

    static func testNatPunchStunCodecAndDTO() throws {
        // 1. STUN Binding Request wire format (20 bytes: 0x0001, len=0, magic cookie, 12-byte txID).
        let txID = Data([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
        let req = StunCodec.buildBindingRequest(transactionID: txID)
        precondition(req.count == 20)
        precondition(req[0] == 0x00 && req[1] == 0x01)
        precondition(req[4] == 0x21 && req[5] == 0x12 && req[6] == 0xA4 && req[7] == 0x42)
        precondition(req.subdata(in: 8..<20) == txID)

        // 2. Parse XOR-MAPPED-ADDRESS IPv4 response (203.0.113.42:54321).
        let port: UInt16 = 54321
        let xport = port ^ UInt16(StunCodec.magicCookie >> 16)
        let ipBytes: [UInt8] = [203, 0, 113, 42]
        let cookieBytes: [UInt8] = [0x21, 0x12, 0xA4, 0x42]
        var xorResp = Data([
            0x01, 0x01, 0x00, 0x0C,
            0x21, 0x12, 0xA4, 0x42,
        ])
        xorResp.append(txID)
        xorResp.append(contentsOf: [
            0x00, 0x20, 0x00, 0x08,
            0x00, 0x01,
            UInt8(xport >> 8), UInt8(xport & 0xFF),
            ipBytes[0] ^ cookieBytes[0],
            ipBytes[1] ^ cookieBytes[1],
            ipBytes[2] ^ cookieBytes[2],
            ipBytes[3] ^ cookieBytes[3],
        ])
        let parsedXor = StunCodec.parseBindingResponse(xorResp)
        precondition(parsedXor?.transactionID == txID)
        precondition(parsedXor?.host == "203.0.113.42" && parsedXor?.port == 54321)

        // 3. Parse MAPPED-ADDRESS IPv4 fallback (198.51.100.7:41234).
        var mappedResp = Data([
            0x01, 0x01, 0x00, 0x0C,
            0x21, 0x12, 0xA4, 0x42,
        ])
        mappedResp.append(txID)
        mappedResp.append(contentsOf: [
            0x00, 0x01, 0x00, 0x08,
            0x00, 0x01,
            UInt8(41234 >> 8), UInt8(41234 & 0xFF),
            198, 51, 100, 7,
        ])
        let parsedMapped = StunCodec.parseBindingResponse(mappedResp)
        precondition(parsedMapped?.host == "198.51.100.7" && parsedMapped?.port == 41234)

        // 4. Punch packet format & private/loopback host classification.
        let punch = StunCodec.buildPunchPacket()
        precondition(punch.count == 16 && punch.prefix(8) == StunCodec.punchMagic)
        precondition(StunCodec.isPrivateOrLoopbackHost("127.0.0.1"))
        precondition(StunCodec.isPrivateOrLoopbackHost("192.168.1.10"))
        precondition(StunCodec.isPrivateOrLoopbackHost("10.0.0.5"))
        precondition(StunCodec.isPrivateOrLoopbackHost("172.16.0.1"))
        precondition(!StunCodec.isPrivateOrLoopbackHost("203.0.113.42"))

        // 5. DirectInfoResponseDTO decoding with nat_punched = true and default QUIC direct enabled.
        precondition(QuicDirectConfig.enabled == true)
        precondition(StunCodec.defaultServers.contains(where: { $0.0 == "stun.miwifi.com" }))
        precondition(StunCodec.defaultServers.contains(where: { $0.0 == "stun.qq.com" }))
        let respJSON = #"{"available":true,"nat_punched":true,"direct":{"worker_id":"w-1","hostname":"vm","os":"linux","arch":"amd64","addrs":["203.0.113.42:55123"],"cert_sha256":"abc","token":"tok","session_id":"s-1","alpn":"harness-quic/1"}}"#
        let decoded = try JSONDecoder().decode(DirectInfoResponseDTO.self, from: Data(respJSON.utf8))
        precondition(decoded.available && decoded.natPunched == true && decoded.direct?.addrs == ["203.0.113.42:55123"])

        // 6. TransportConfigDTO optional configured field decoding (legacy v0.1.87 vs v0.1.88+).
        let legacyCfg = try JSONDecoder().decode(TransportConfigDTO.self, from: Data(#"{"quic_direct_enabled":false}"#.utf8))
        precondition(!legacyCfg.quicDirectEnabled && legacyCfg.configured == nil)
        let modernCfg = try JSONDecoder().decode(TransportConfigDTO.self, from: Data(#"{"quic_direct_enabled":true,"configured":false}"#.utf8))
        precondition(modernCfg.quicDirectEnabled && modernCfg.configured == false)

        // 7. BrowserGeometry.clampedPagePoint clamps out-of-bounds drag/release coordinates to page edges.
        let page = CGSize(width: 1280, height: 860)
        let bounds = CGSize(width: 640, height: 500) // fitted pageRect is (0, 0, 640, 430)
        precondition(BrowserGeometry.pagePoint(CGPoint(x: 700, y: 460), page: page, in: bounds) == nil)
        let clamped = BrowserGeometry.clampedPagePoint(CGPoint(x: 700, y: 460), page: page, in: bounds)
        precondition(clamped == CGPoint(x: 1280, y: 860), "Expected clamped corner (1280, 860), got \(String(describing: clamped))")
        let clampedNeg = BrowserGeometry.clampedPagePoint(CGPoint(x: -30, y: -10), page: page, in: bounds)
        precondition(clampedNeg == CGPoint(x: 0, y: 0), "Expected clamped origin (0, 0), got \(String(describing: clampedNeg))")
        print("NAT punch STUN codec & DTO tests passed!")
    }

    static func testBrowserPathQuality() {
        var quality = BrowserPathQuality()
        precondition(!quality.direct(seq: 1, age: -2, uptime: 0, busy: false))
        precondition(!quality.direct(seq: 2, age: 1650, uptime: 1, busy: false))
        precondition(!quality.direct(seq: 2, age: 1650, uptime: 2, busy: false))
        precondition(!quality.direct(seq: 3, age: 1500, uptime: 3, busy: false))
        precondition(!quality.direct(seq: 4, age: 1500, uptime: 4, busy: true))
        precondition(quality.direct(seq: 5, age: 1500, uptime: 5, busy: false))
        precondition(!quality.betterRelay(seq: 4, age: 300, busy: false))
        precondition(!quality.betterRelay(seq: 6, age: 300, busy: false))
        precondition(!quality.betterRelay(seq: 7, age: 300, busy: false))
        precondition(!quality.betterRelay(seq: 8, age: 300, busy: true))
        precondition(!quality.betterRelay(seq: 9, age: 300, busy: false))
        precondition(!quality.betterRelay(seq: 10, age: 300, busy: false))
        precondition(quality.betterRelay(seq: 11, age: 300, busy: false))
        precondition(!quality.direct(seq: 12, age: 1700, uptime: 10, busy: false))
        precondition(!quality.direct(seq: 13, age: 180, uptime: 55, busy: false))
        precondition(!quality.betterRelay(seq: 14, age: 75, busy: false))
    }

    static func testBrowserDeltaCodecCompositorAndStats() throws {
        func makeSolidJPEG(width: Int, height: Int, r: UInt8, g: UInt8, b: UInt8) -> Data {
            var rgba = [UInt8](repeating: 0, count: width * height * 4)
            for i in stride(from: 0, to: rgba.count, by: 4) {
                rgba[i] = r
                rgba[i + 1] = g
                rgba[i + 2] = b
                rgba[i + 3] = 255
            }
            let cs = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
            let ctx = CGContext(
                data: &rgba,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: cs,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )!
            let img = ctx.makeImage()!
            let out = NSMutableData()
            let dest = CGImageDestinationCreateWithData(out, "public.jpeg" as CFString, 1, nil)!
            CGImageDestinationAddImage(dest, img, [kCGImageDestinationLossyCompressionQuality: 0.95] as CFDictionary)
            precondition(CGImageDestinationFinalize(dest))
            return out as Data
        }

        func readPixel(_ img: CGImage, x: Int, yTopLeft: Int) -> (UInt8, UInt8, UInt8) {
            let w = img.width
            let h = img.height
            var rgba = [UInt8](repeating: 0, count: w * h * 4)
            let cs = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
            let ctx = CGContext(
                data: &rgba,
                width: w,
                height: h,
                bitsPerComponent: 8,
                bytesPerRow: w * 4,
                space: cs,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )!
            ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
            // CGBitmapContext row 0 is top-left in memory.
            let offset = (yTopLeft * w + x) * 4
            return (rgba[offset], rgba[offset + 1], rgba[offset + 2])
        }

        // 1. Wire codec round-trip (keyframe & patch) + malformed payload rejection.
        let redKey = makeSolidJPEG(width: 64, height: 64, r: 220, g: 30, b: 30)
        let keyPatch = BrowserFramePatchDTO(fullWidth: 64, fullHeight: 64, x: 0, y: 0, width: 64, height: 64, isKeyframe: true)
        let keyWire = BrowserDeltaFrameCodec.encode(seq: 10, timestampUnixMs: 1_767_000_000_100, patch: keyPatch, jpeg: redKey)
        let decodedKey = BrowserDeltaFrameCodec.decode(keyWire, sessionID: "s-delta")
        precondition(decodedKey?.frameSeq == 10)
        precondition(decodedKey?.timestampUnixMs == 1_767_000_000_100)
        precondition(decodedKey?.framePatch == keyPatch)
        precondition(decodedKey?.jpegFrame == redKey)

        let bluePatchJpeg = makeSolidJPEG(width: 16, height: 16, r: 25, g: 60, b: 230)
        let dirtyPatch = BrowserFramePatchDTO(fullWidth: 64, fullHeight: 64, x: 16, y: 8, width: 16, height: 16, isKeyframe: false)
        let deltaWire = BrowserDeltaFrameCodec.encode(seq: 11, timestampUnixMs: 1_767_000_000_150, patch: dirtyPatch, jpeg: bluePatchJpeg)
        let decodedDelta = BrowserDeltaFrameCodec.decode(deltaWire, sessionID: "s-delta")
        precondition(decodedDelta?.frameSeq == 11 && decodedDelta?.framePatch == dirtyPatch)
        precondition(BrowserDeltaFrameCodec.decode(Data(repeating: 0, count: 40), sessionID: "s") == nil)
        let oobPatch = BrowserFramePatchDTO(fullWidth: 64, fullHeight: 64, x: 60, y: 0, width: 16, height: 16, isKeyframe: false)
        let oobWire = BrowserDeltaFrameCodec.encode(seq: 12, timestampUnixMs: 0, patch: oobPatch, jpeg: bluePatchJpeg)
        precondition(BrowserDeltaFrameCodec.decode(oobWire, sessionID: "s") == nil)

        // Loss and reordering must never change the reference used for reliable patches.
        func region(_ seq: UInt64, id: UInt64 = 7, scene: UInt64 = 10, width: Int = 64) -> Data {
            var packet = Data()
            for n in [id, scene] {
                var value = n.bigEndian
                withUnsafeBytes(of: &value) { packet.append(contentsOf: $0) }
            }
            var patch = dirtyPatch
            patch.isRegion = true
            patch.fullWidth = width
            packet.append(BrowserDeltaFrameCodec.encode(seq: seq, timestampUnixMs: 0, patch: patch, jpeg: bluePatchJpeg))
            return packet
        }
        let gate = BrowserRegionGate(subscription: 7)
        var page = BrowserPageStateDTO()
        page.active = true
        gate.observe(state: page)
        precondition(gate.accept(region(11), sessionID: "s") == nil)
        var sceneKey = keyPatch
        sceneKey.startsScene = true
        let sceneWire = BrowserDeltaFrameCodec.encode(seq: 10, timestampUnixMs: 0, patch: sceneKey, jpeg: redKey)
        gate.observe(frame: BrowserDeltaFrameCodec.decode(sceneWire, sessionID: "s")!)
        precondition(gate.accept(region(12, id: 8), sessionID: "s") == nil)
        precondition(gate.accept(region(12, scene: 9), sessionID: "s") == nil)
        precondition(gate.accept(region(12, width: 65), sessionID: "s") == nil)
        precondition(gate.accept(region(12), sessionID: "s")?.framePatch?.isRegion == true)
        gate.observe(frame: decodedDelta!)
        precondition(gate.accept(region(11), sessionID: "s") == nil)
        precondition(gate.accept(region(12), sessionID: "s") == nil)
        page.url = "https://example.invalid/next"
        gate.observe(state: page)
        precondition(gate.accept(region(13), sessionID: "s") == nil)

        // 2. Compositor applies keyframe then flips top-left patch y into CoreGraphics coordinates.
        var compositor = BrowserFrameCompositor()
        precondition(!compositor.apply(jpegData: bluePatchJpeg, patch: dirtyPatch), "delta before keyframe must fail")
        precondition(compositor.apply(jpegData: redKey, patch: keyPatch))
        precondition(compositor.apply(jpegData: bluePatchJpeg, patch: dirtyPatch))
        let composited = compositor.makeCGImage()!
        let bgPixel = readPixel(composited, x: 4, yTopLeft: 4)
        let patchPixel = readPixel(composited, x: 24, yTopLeft: 16)
        precondition(bgPixel.0 > 180 && bgPixel.2 < 80, "Expected red background, got \(bgPixel)")
        precondition(patchPixel.2 > 180 && patchPixel.0 < 80, "Expected blue patch at top-left (24,16), got \(patchPixel)")
        compositor.reset()
        precondition(compositor.makeCGImage() == nil)

        // 3. Stale detection & frame stats tracking.
        precondition(!BrowserFrameStatsTracker.isStale(timestampUnixMs: 0, nowUnixMs: 1_767_000_000_999))
        precondition(!BrowserFrameStatsTracker.isStale(timestampUnixMs: 1_767_000_000_000, nowUnixMs: 1_767_000_000_350))
        precondition(BrowserFrameStatsTracker.isStale(timestampUnixMs: 1_767_000_000_000, nowUnixMs: 1_767_000_000_351))
        var stats = BrowserFrameStatsTracker()
        stats.recordFrame(isDelta: false, byteCount: 40_000, timestampUnixMs: 1_767_000_000_000, nowUnixMs: 1_767_000_000_080)
        stats.recordFrame(isDelta: true, byteCount: 4_000, timestampUnixMs: 1_767_000_000_100, nowUnixMs: 1_767_000_000_140)
        stats.recordStaleDropped(2)
        precondition(!stats.shouldReport(nowUptime: 100.0))
        precondition(!stats.shouldReport(nowUptime: 104.9))
        precondition(stats.shouldReport(nowUptime: 105.0))
        let fields = stats.diagFields(sessionID: "s-delta", workerID: "w-1", deltaEnabled: true)
        precondition(fields["total_frames"] as? UInt64 == 2)
        precondition(fields["delta_frame_count"] as? UInt64 == 1)
        precondition(fields["stale_dropped"] as? UInt64 == 2)
        precondition(fields["avg_frame_age_ms"] as? Int64 == 60)
        precondition(fields["max_frame_age_ms"] as? Int64 == 80)

        // 4. 70% default float size & out-of-band pointer overlay metadata decoding.
        precondition(BrowserPiP.defaultFloatSize == CGSize(width: 880, height: 600))
        let ptrJSON = Data(#"{"sessionId":"s1","active":true,"viewportWidth":1280,"viewportHeight":860,"pointerX":512.5,"pointerY":340.0,"pointerKind":"click","pointerActor":"ai","pointerSeq":9}"#.utf8)
        let decodedPtrState = try JSONDecoder().decode(BrowserPageStateDTO.self, from: ptrJSON)
        precondition(decodedPtrState.pointerX == 512.5 && decodedPtrState.pointerY == 340.0)
        precondition(decodedPtrState.pointerKind == "click" && decodedPtrState.pointerActor == "ai")
        precondition(decodedPtrState.pointerSeq == 9)
        print("Browser delta codec, compositor & stats tests passed!")
    }

    static func testBrowserLocalAuthProxyCodecAndCookies() throws {
        // 1. SOCKS5 greeting & fragmented CONNECT parsing (Domain, IPv4, IPv6).
        precondition(BrowserLocalProxyCodec.parseSocks5Greeting(Data([0x05])) == nil)
        let g1 = BrowserLocalProxyCodec.parseSocks5Greeting(Data([0x05, 0x02, 0x02, 0x00]))
        precondition(g1?.supportsNoAuth == true && g1?.consumed == 4)
        let gDeny = BrowserLocalProxyCodec.parseSocks5Greeting(Data([0x05, 0x01, 0x02]))
        precondition(gDeny?.supportsNoAuth == false && gDeny?.consumed == 3)

        var domainReq = Data([0x05, 0x01, 0x00, 0x03])
        let hostBytes = Array("passport.example.com".utf8)
        domainReq.append(UInt8(hostBytes.count))
        domainReq.append(contentsOf: hostBytes)
        domainReq.append(contentsOf: [0x01, 0xBB]) // 443
        domainReq.append(contentsOf: [0x16, 0x03]) // trailing TLS ClientHello prefix
        precondition(BrowserLocalProxyCodec.parseSocks5Request(domainReq.prefix(6)) == .needMoreData)
        if case .connect(let t, let consumed) = BrowserLocalProxyCodec.parseSocks5Request(domainReq) {
            precondition(t.host == "passport.example.com" && t.port == 443)
            precondition(domainReq.count - consumed == 2)
        } else {
            preconditionFailure("Expected SOCKS5 domain connect")
        }

        let ipv4Req = Data([0x05, 0x01, 0x00, 0x01, 93, 184, 216, 34, 0x1F, 0x90]) // 8080
        precondition(
            BrowserLocalProxyCodec.parseSocks5Request(ipv4Req)
                == .connect(.init(host: "93.184.216.34", port: 8080), consumed: 10)
        )

        var ipv6Req = Data([0x05, 0x01, 0x00, 0x04])
        ipv6Req.append(contentsOf: [0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1])
        ipv6Req.append(contentsOf: [0x01, 0xBB])
        if case .connect(let t6, let consumed6) = BrowserLocalProxyCodec.parseSocks5Request(ipv6Req) {
            precondition(t6.host == "2001:db8::1" && t6.port == 443 && consumed6 == 22)
        } else {
            preconditionFailure("Expected SOCKS5 IPv6 connect")
        }

        let udpAssocReq = Data([0x05, 0x03, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        precondition(BrowserLocalProxyCodec.parseSocks5Request(udpAssocReq) == .unsupportedCommand)

        // 2. HTTP CONNECT parsing with pipelined TLS bytes.
        let partialHttp = Data("CONNECT verify.site.invalid:8443 HTTP/1.1\r\nHost: verify.site.invalid\r\n".utf8)
        precondition(BrowserLocalProxyCodec.parseHttpConnectRequest(partialHttp) == .needMoreData)
        var fullHttp = partialHttp
        fullHttp.append(Data("\r\nTLS_HELLO".utf8))
        if case .connect(let ht, let trailing) = BrowserLocalProxyCodec.parseHttpConnectRequest(fullHttp) {
            precondition(ht.host == "verify.site.invalid" && ht.port == 8443)
            precondition(String(data: trailing, encoding: .utf8) == "TLS_HELLO")
        } else {
            preconditionFailure("Expected HTTP CONNECT parse")
        }

        let plainHttpReq = Data(
            "GET http://login.site.invalid:8080/step?from=tb HTTP/1.1\r\nHost: login.site.invalid:8080\r\nProxy-Connection: keep-alive\r\nAccept: */*\r\n\r\nBODY".utf8
        )
        if case .plainHttp(let pt, let rewritten) = BrowserLocalProxyCodec.parseHttpConnectRequest(plainHttpReq) {
            precondition(pt.host == "login.site.invalid" && pt.port == 8080)
            let text = String(data: rewritten, encoding: .utf8) ?? ""
            precondition(text.hasPrefix("GET /step?from=tb HTTP/1.1\r\n"))
            precondition(!text.lowercased().contains("proxy-connection:"))
            precondition(text.hasSuffix("\r\n\r\nBODY"))
        } else {
            preconditionFailure("Expected plain HTTP proxy request parse")
        }

        // 3. HTTPCookie <-> BrowserCookieParamDTO & Rust camelCase wire compatibility.
        // Note: Foundation caps cookie lifetimes to RFC 6265bis 400 days from now.
        let expDate = Date().addingTimeInterval(30 * 86_400)
        let dto = BrowserCookieParamDTO(
            name: "SESSDATA",
            value: "abc_123",
            domain: ".bilibili.com",
            path: "/",
            secure: true,
            httpOnly: true,
            sameSite: "Lax",
            expires: expDate.timeIntervalSince1970,
            hostOnly: false
        )
        let hc = dto.toHTTPCookie()!
        precondition(hc.name == "SESSDATA" && hc.value == "abc_123" && hc.isSecure && hc.isHTTPOnly)
        let roundtrip = BrowserCookieParamDTO(httpCookie: hc)!
        precondition(roundtrip.name == "SESSDATA" && roundtrip.secure && roundtrip.httpOnly && !roundtrip.hostOnly)
        precondition(roundtrip.sameSite == "Lax")
        precondition(abs((roundtrip.expires ?? 0) - expDate.timeIntervalSince1970) < 2.0)

        let bundle = BrowserAuthBundleDTO(
            url: "https://app.example.com/home",
            origin: "https://app.example.com",
            userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15",
            captchaUrl: "https://h5api.m.taobao.com/_____tmd_____/punish?x5secdata=test",
            cookies: [roundtrip],
            localStorage: ["token": "jwt-1"],
            sessionStorage: ["tab": "ok"]
        )
        let jsonBytes = try JSONEncoder().encode(bundle)
        let jsonObj = try JSONSerialization.jsonObject(with: jsonBytes) as? [String: Any]
        precondition(jsonObj?["localStorage"] != nil && jsonObj?["sessionStorage"] != nil)
        let decoded = try JSONDecoder().decode(BrowserAuthBundleDTO.self, from: jsonBytes)
        precondition(decoded == bundle)
        print("Browser local auth proxy codec & cookie roundtrip tests passed!")
    }
}
