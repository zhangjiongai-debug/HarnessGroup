import Foundation

/// Driven by TestDesktopIntegration. All state lives on two isolated loopback servers.
@main
struct DesktopIntegration {
    @MainActor
    static func main() async throws {
        let urls = Array(CommandLine.arguments.dropFirst())
        guard urls.count == 2, urls.allSatisfy({ URL(string: $0)?.host == "127.0.0.1" }) else {
            fatalError("Expected two local test servers")
        }
        let client = HarnessConnectClient(baseURL: urls[1])
        for (host, expected) in [("dashscope.aliyuncs.com", "¥0.00"), ("api.x.ai", "$4.18")] {
            var profile = ModelProfileDTO()
            profile.baseUrl = "https://" + host + "/v1"
            profile.name = host
            profile.model = "test"
            profile = try await client.upsertModelProfile(profile, apiKey: "test-model")
            let missing = try await client.providerBalance(profileID: profile.id)
            precondition(missing == "未配置")
            let configured = try await client.billingSettings(profile, action: "save", account: "team", secret: "test-billing")
            precondition(configured)
            let amount = try await client.providerBalance(profileID: profile.id)
            precondition(amount == expected)
            let cleared = try await client.billingSettings(profile, action: "clear")
            precondition(!cleared)

            if profile.billingVendor == .qwen {
                var wav = Data("RIFF".utf8) + Data([38, 0, 0, 0]) + Data("WAVEfmt ".utf8)
                wav += Data([16,0,0,0,1,0,1,0,128,62,0,0,0,125,0,0,2,0,16,0])
                wav += Data("data".utf8) + Data([2,0,0,0,0,8])
                precondition(!VoiceInputSupport.isSilent(wav))
                let hints = VoiceInputSupport.hints(workspace: "Repo", title: "Go tests", draft: "中文", window: [])
                let text = try await client.transcribe(profileID: profile.id, audio: wav, context: hints)
                precondition(text == "请运行 Go tests")
                let task = Task { try await client.transcribe(profileID: profile.id, audio: wav, context: ["cancel-request"]) }
                try await Task.sleep(for: .milliseconds(150))
                task.cancel()
                do {
                    _ = try await task.value
                    fatalError("Cancelled transcription unexpectedly returned text")
                } catch {
                    precondition(RunStreamSupport.isCancellation(error))
                }
            }
        }
        let target = try await client.upsertProject(ProjectDTO(name: "Target"))
        let detail = try await client.createSession(projectID: target.id, title: "Expected session")
        let id = detail.summary!.id
        let second = try await client.createSession(projectID: target.id, title: "Other session")
        let endpoints = urls.enumerated().map { EndpointConfig(id: "ep-\($0.offset)", name: "test", baseURL: $0.element) }
        let store = EndpointStore(endpoints: endpoints)
        func launch(_ store: EndpointStore, userID: String) async throws {
            store.start(userID: userID)
            for _ in 0..<250 {
                if !store.isConnecting && store.activeSessionDetail != nil { return }
                try await Task.sleep(for: .milliseconds(20))
            }
            fatalError("Failed to start: \(store.connectionError ?? store.selectedSessionID)")
        }
        // The optional directory fixture is isolated by `make test-directory`.
        if let address = ProcessInfo.processInfo.environment["HARNESS_TEST_DIRECTORY"] {
            precondition(URL(string: address)?.host == "127.0.0.1")
            let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: tmp) }
            let file = tmp.appendingPathComponent("server.json")
            let config = ControlDirectory(address: address, token: "integration-test")
            let first = EndpointStore(directoryFile: file)
            await first.refreshDirectory(using: config)
            precondition(first.directoryReady && first.endpoints.isEmpty)
            let attributes = try FileManager.default.attributesOfItem(atPath: file.path)
            precondition(attributes[.posixPermissions] as? Int == 0o600)
            try await first.performDirectoryRequest(.save(id: nil, name: "one", url: urls[0]))
            let discovered = EndpointStore(directoryFile: file)
            precondition(discovered.directory == config && discovered.endpoints.isEmpty)
            discovered.discoverOnLaunch()
            try await launch(discovered, userID: "directory-test")
            precondition(discovered.activeClient?.baseURL == urls[0])
            let epID = discovered.selectedEndpointID
            try await discovered.performDirectoryRequest(.save(id: epID, name: "two", url: urls[1]))
            try await launch(discovered, userID: "directory-test")
            precondition(discovered.selectedEndpointID == epID && discovered.activeClient?.baseURL == urls[1])
            await first.refreshDirectory()
            precondition(first.endpoints == discovered.endpoints)
            try await first.performDirectoryRequest(.remove(id: epID))
            let savedOnServer = try await first.saveModelProfile(
                ModelProfileDTO(id: "server-unified", name: "Server Unified", kind: .openAICompatible, baseUrl: "https://api.deepseek.com/v1", model: "deepseek-chat", stream: true, isDefault: true),
                apiKey: "sk-server-unified-key"
            )
            precondition(savedOnServer.hasApiKey && first.modelProfiles.contains(where: { $0.id == "server-unified" }))
            await discovered.refreshDirectory()
            precondition(discovered.endpoints.isEmpty && !discovered.isConnected && discovered.activeSessionDetail == nil)
            precondition(discovered.modelProfiles.contains(where: { $0.id == "server-unified" }))
            print("harness-server discovery, unified model storage, local settings, edit and delete tests passed")
        }
        store.start(userID: "  ")
        precondition(!store.hasUserID && !store.isConnecting)
        try await launch(store, userID: "  测试用户  ")
        precondition(store.isConnected && store.activeSessionDetail != nil)
        let firstID = store.selectedSessionID
        store.composerText = "keep this draft"

        func open(_ endpoint: String, _ session: String) async throws {
            let notice = RunNotice(endpoint: endpoint, session: session, run: "test-run")
            store.openNotification(RunNotice(payload: notice.payload)!)
            for _ in 0..<250 {
                if !store.isConnecting && store.selectedEndpointID == endpoint &&
                    store.activeSessionDetail?.summary?.id == session { return }
                try await Task.sleep(for: .milliseconds(20))
            }
            fatalError("Notification route failed: \(store.connectionError ?? store.selectedSessionID)")
        }
        try await open("ep-1", id)
        precondition(store.selectedProjectID == target.id && store.composerText.isEmpty)
        let key = ClientPosition.userKey("测试用户")!
        for _ in 0..<100 {
            if try await ClientPosition.read(baseURL: urls[1], userKey: key)?.sessionId == id { break }
            try await Task.sleep(for: .milliseconds(20))
        }
        let before = try await ClientPosition.read(baseURL: urls[0], userKey: key)
        let offline = EndpointConfig(id: "ep-1", name: "unreachable", baseURL: "http://127.0.0.1:0")
        let fallback = EndpointStore(endpoints: [offline, endpoints[0]])
        try await launch(fallback, userID: "测试用户")
        precondition(fallback.selectedEndpointID == "ep-0")
        let after = try await ClientPosition.read(baseURL: urls[0], userKey: key)
        precondition(before != nil && before == after)
        let other = EndpointStore(endpoints: endpoints)
        try await launch(other, userID: "other")
        precondition(other.selectedEndpointID == "ep-0")
        // No turn is sent. A fresh client must see all three choices, including
        // the latest of two rapid changes, without changing the shared profile.
        let chosen = store.modelProfiles.first { $0.id != store.selectedModelProfileID }!
        store.selectModel(chosen.id, level: .high)
        store.permissionMode = .readOnly
        store.permissionMode = .autoApprove
        var synced = false
        for _ in 0..<100 {
            if let value = try await ClientSessionPreferences.read(baseURL: urls[1], userKey: key, sessionId: id),
               value.permissionMode == .autoApprove && value.modelProfileId == chosen.id && value.reasoningEffort == .high {
                synced = true
                break
            }
            try await Task.sleep(for: .milliseconds(30))
        }
        precondition(synced)
        let reopened = EndpointStore(endpoints: endpoints)
        try await launch(reopened, userID: "测试用户")
        precondition(reopened.selectedEndpointID == "ep-1" && reopened.selectedProjectID == target.id)
        precondition(reopened.selectedSessionID == id && reopened.activeSessionDetail?.summary?.id == id)
        precondition(reopened.selectedModelProfileID == chosen.id && reopened.permissionMode == .autoApprove)
        precondition(reopened.reasoningLevel(for: reopened.selectedModelProfile!) == .high)
        precondition(reopened.selectedModelProfile?.reasoningLevel == chosen.reasoningLevel)
        await reopened.selectSession(second.summary!.id, recordSelection: false)
        precondition(reopened.permissionMode != .autoApprove)
        await reopened.selectSession(id, recordSelection: false)
        precondition(reopened.permissionMode == .autoApprove)
        reopened.permissionMode = .ask
        await reopened.selectSession(second.summary!.id, recordSelection: false)
        await reopened.selectSession(id, recordSelection: false)
        precondition(reopened.permissionMode == .ask)
        try await open("ep-1", second.summary!.id)
        try await open("ep-0", firstID)
        precondition(store.composerText == "keep this draft")
        store.openNotification(RunNotice(endpoint: "removed", session: id, run: "unknown"))
        precondition(store.connectionError != nil && store.selectedSessionID == firstID)
        print("Swift ↔ Go billing, ASR fallback, cancellation, restoration and notification routing passed")
    }
}
