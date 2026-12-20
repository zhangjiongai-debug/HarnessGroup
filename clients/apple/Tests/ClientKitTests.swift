import Foundation

@main
struct ClientKitTestRunner {
    static func main() async throws {
        try await testArtifactDownload()
        try testF01ToF05ModelsAndVision()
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
        try testCodexQuota()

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

        assert(SidebarCatalog.tokenText(0) == "0.0k")
        assert(SidebarCatalog.tokenText(1234) == "1.2k")
        assert(SidebarCatalog.tokenText(12500) == "12.5k")
        print("Sidebar catalog tests passed!")
    }

    static func testCodexQuota() throws {
        let account = ["type": "chatgpt", "email": "a@example.org"]
        assert(CodexQuotaClient.matches(account, email: "A@example.org"))
        assert(!CodexQuotaClient.matches(account, email: "other@example.org"))
        assert(!CodexQuotaClient.matches(["type": "apiKey", "email": "a@example.org"], email: "a@example.org"))
        let now = Date(timeIntervalSince1970: 1000)
        let json = #"""
        {"rateLimitsByLimitId":{"codex":{"primary":{"windowDurationMins":10080,"usedPercent":100,"resetsAt":1200},
          "secondary":{"windowDurationMins":300,"usedPercent":2.5}}}}
        """#
        let result = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! CodexQuotaClient.Object
        let values = CodexQuotaClient.windows(result, now: now)
        assert(values[300]?.used == 2.5 && values[10080]?.used == 100)
        assert(values[300]?.valid(at: now.addingTimeInterval(300)) == false)
        assert(values[10080]?.valid(at: now.addingTimeInterval(200)) == false)
        let invalid: CodexQuotaClient.Object = ["rateLimits": [
            "primary": ["windowDurationMins": 300, "usedPercent": 101],
            "secondary": ["windowDurationMins": 10080, "usedPercent": 0, "resetsAt": 900]]]
        assert(CodexQuotaClient.windows(invalid, now: now).isEmpty)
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
        assert(settings.contextSoftCapTokens == 80_000)
        assert(settings.autoWake == true)

        // Estimated context window & effective auto compaction tokens
        assert(ModelCatalog.estimatedContextWindow(model: "gpt-5.4") == 272_000)
        assert(ModelCatalog.estimatedContextWindow(model: "claude-sonnet-4-5") == 200_000)
        assert(ModelCatalog.estimatedContextWindow(model: "gemini-2.5-pro") == 1_000_000)
        assert(settings.effectiveAutoCompactionTokens(forModel: "gpt-5.4") == 80_000)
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
}
