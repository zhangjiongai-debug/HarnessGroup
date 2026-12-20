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
        await store.connectToSelectedEndpoint()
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
        try await open("ep-1", second.summary!.id)
        try await open("ep-0", firstID)
        precondition(store.composerText == "keep this draft")
        store.openNotification(RunNotice(endpoint: "removed", session: id, run: "unknown"))
        precondition(store.connectionError != nil && store.selectedSessionID == firstID)
        print("Swift ↔ Go billing, ASR fallback, cancellation and notification routing passed")
    }
}
