import Foundation

struct ConnectErrorPayload: Codable {
    var code: String?
    var message: String?
}

struct ConnectStreamEndPayload: Codable {
    var error: ConnectErrorPayload?
}

enum ConnectClientError: LocalizedError {
    case invalidURL(String)
    case serverError(code: String, message: String, status: Int)
    case malformedFrame

    var errorDescription: String? {
        switch self {
        case .invalidURL(let u): return "无效的服务地址: \(u)"
        case .serverError(let code, let msg, let st): return "[\(code) / HTTP \(st)] \(msg)"
        case .malformedFrame: return "流式协议帧格式错误"
        }
    }
}

/// Incremental decoder for Connect v1 streaming envelopes: `[flags: 1B][big-endian len: 4B][payload]`.
struct ConnectEnvelopeParser {
    private var buffer = Data()

    mutating func append(_ chunk: Data) {
        buffer.append(chunk)
    }

    mutating func appendByte(_ byte: UInt8) {
        buffer.append(byte)
    }

    mutating func nextFrame() -> (flags: UInt8, payload: Data)? {
        guard buffer.count >= 5 else { return nil }
        let start = buffer.startIndex
        let flags = buffer[start]
        let b1 = UInt32(buffer[start + 1]) << 24
        let b2 = UInt32(buffer[start + 2]) << 16
        let b3 = UInt32(buffer[start + 3]) << 8
        let b4 = UInt32(buffer[start + 4])
        let len = Int(b1 | b2 | b3 | b4)
        guard buffer.count >= 5 + len else { return nil }
        let payload = buffer.subdata(in: (start + 5)..<(start + 5 + len))
        buffer.removeSubrange(start..<(start + 5 + len))
        return (flags, payload)
    }

    static func encodeEnvelope(flags: UInt8 = 0x00, payload: Data) -> Data {
        var out = Data(capacity: 5 + payload.count)
        out.append(flags)
        let len = UInt32(payload.count).bigEndian
        withUnsafeBytes(of: len) { out.append(contentsOf: $0) }
        out.append(payload)
        return out
    }
}

/// ConnectRPC v1 client speaking JSON / Connect+JSON wire protocol to Go `harness-control` and `harness-server` endpoints.
final class HarnessConnectClient: Sendable {
    let baseURL: String
    let bearerToken: String
    private let session: URLSession
    /// Dedicated session for server-streaming calls (SubscribeRunEvents). timeoutIntervalForRequest
    /// is the idle timeout between received bytes, so it must be long for streams that stay silent
    /// (e.g. manual context compaction). Keepalives from the control plane reset it periodically.
    private let streamSession: URLSession

    static let unaryRequestTimeout: TimeInterval = 60
    static let streamingRequestTimeout: TimeInterval = 3600
    static let streamingResourceTimeout: TimeInterval = 24 * 3600

    static func makeUnaryConfiguration() -> URLSessionConfiguration {
        let cfg = URLSessionConfiguration.default
        cfg.timeoutIntervalForRequest = unaryRequestTimeout
        cfg.timeoutIntervalForResource = 3600
        return cfg
    }

    static func makeStreamingConfiguration() -> URLSessionConfiguration {
        let cfg = URLSessionConfiguration.default
        cfg.timeoutIntervalForRequest = streamingRequestTimeout
        cfg.timeoutIntervalForResource = streamingResourceTimeout
        return cfg
    }

    var unaryTimeoutIntervalForRequest: TimeInterval { session.configuration.timeoutIntervalForRequest }
    var streamingTimeoutIntervalForRequest: TimeInterval { streamSession.configuration.timeoutIntervalForRequest }

    init(baseURL: String, bearerToken: String = "") {
        self.baseURL = baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "/+$", with: "", options: .regularExpression)
        self.bearerToken = bearerToken.trimmingCharacters(in: .whitespacesAndNewlines)
        self.session = URLSession(configuration: Self.makeUnaryConfiguration())
        self.streamSession = URLSession(configuration: Self.makeStreamingConfiguration())
    }

    private func makeRequest(procedure: String, contentType: String, body: Data) throws -> URLRequest {
        guard let url = URL(string: baseURL + procedure) else {
            throw ConnectClientError.invalidURL(baseURL + procedure)
        }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue(contentType, forHTTPHeaderField: "Content-Type")
        req.setValue("1", forHTTPHeaderField: "Connect-Protocol-Version")
        if !bearerToken.isEmpty {
            req.setValue("Bearer \(bearerToken)", forHTTPHeaderField: "Authorization")
        }
        req.httpBody = body
        return req
    }

    func callUnary<Req: Encodable, Res: Decodable>(
        procedure: String,
        request: Req,
        onHTTPResponse: ((Int, Int) -> Void)? = nil
    ) async throws -> Res {
        let started = Date()
        let host = URL(string: baseURL)?.host ?? baseURL
        func elapsedMs() -> Int { Int(Date().timeIntervalSince(started) * 1000) }
        let body = try JSONEncoder().encode(request)
        let req = try makeRequest(procedure: procedure, contentType: "application/json", body: body)
        let data: Data
        let resp: URLResponse
        do {
            (data, resp) = try await session.data(for: req)
        } catch {
            var f = ClientDiag.errorFields(error)
            f["procedure"] = procedure
            f["host"] = host
            f["duration_ms"] = elapsedMs()
            f["request_bytes"] = body.count
            ClientDiag.log("rpc_transport_error", fields: f)
            throw error
        }
        let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
        onHTTPResponse?(status, data.count)
        guard (200..<300).contains(status) else {
            if let errObj = try? JSONDecoder().decode(ConnectErrorPayload.self, from: data) {
                ClientDiag.log("rpc_error", fields: [
                    "procedure": procedure, "host": host, "http_status": status,
                    "connect_code": errObj.code ?? "error",
                    "message": ClientDiag.sanitize(errObj.message ?? "", maxLength: 600),
                    "duration_ms": elapsedMs(), "response_bytes": data.count,
                ])
                throw ConnectClientError.serverError(
                    code: errObj.code ?? "error",
                    message: errObj.message ?? "请求失败",
                    status: status
                )
            }
            let raw = String(data: data, encoding: .utf8) ?? "请求失败"
            ClientDiag.log("rpc_error", fields: [
                "procedure": procedure, "host": host, "http_status": status,
                "connect_code": "http_\(status)",
                "message": ClientDiag.sanitize(raw, maxLength: 300),
                "duration_ms": elapsedMs(), "response_bytes": data.count,
            ])
            throw ConnectClientError.serverError(code: "http_\(status)", message: raw, status: status)
        }
        let payload = data.isEmpty ? Data("{}".utf8) : data
        do {
            return try JSONDecoder().decode(Res.self, from: payload)
        } catch {
            ClientDiag.log("rpc_decode_error", fields: [
                "procedure": procedure, "host": host, "http_status": status,
                "response_bytes": data.count, "duration_ms": elapsedMs(),
                "error": ClientDiag.sanitize(String(describing: error), maxLength: 600),
            ])
            throw error
        }
    }

    // MARK: - CatalogService

    private struct EmptyReq: Encodable {}

    func getSystemInfo() async throws -> SystemInfoDTO {
        try await callUnary(procedure: "/harness.v1.CatalogService/GetSystemInfo", request: EmptyReq())
    }

    func listProjects() async throws -> [ProjectDTO] {
        struct R: Decodable { var projects: [ProjectDTO]? }
        let res: R = try await callUnary(procedure: "/harness.v1.CatalogService/ListProjects", request: EmptyReq())
        return res.projects ?? []
    }

    func upsertProject(_ project: ProjectDTO, gitSecret: String? = nil, updateFields: [String]? = nil) async throws -> ProjectDTO {
        struct Req: Encodable { var project: ProjectDTO; var gitSecret: String?; var updateFields: [String]? }
        struct Res: Decodable { var project: ProjectDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpsertProject",
            request: Req(project: project, gitSecret: gitSecret, updateFields: updateFields)
        )
        return res.project
    }

    func deleteProject(_ projectID: String) async throws {
        struct Req: Encodable { var projectId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteProject",
            request: Req(projectId: projectID)
        )
    }

    func listSessions(projectID: String = "") async throws -> [SessionSummaryDTO] {
        struct Req: Encodable { var projectId: String }
        struct Res: Decodable { var sessions: [SessionSummaryDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListSessions",
            request: Req(projectId: projectID)
        )
        return res.sessions ?? []
    }

    func createSession(projectID: String, title: String = "新会话", chatOnly: Bool = false) async throws -> SessionDetailDTO {
        struct Req: Encodable { var projectId: String; var title: String; var chatOnly: Bool? }
        struct Res: Decodable { var session: SessionDetailDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/CreateSession",
            request: Req(projectId: projectID, title: title, chatOnly: chatOnly ? true : nil)
        )
        return res.session
    }

    func getSession(sessionID: String) async throws -> SessionDetailDTO {
        struct Req: Encodable { var sessionId: String }
        struct Res: Decodable { var session: SessionDetailDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/GetSession",
            request: Req(sessionId: sessionID)
        )
        return res.session
    }

    func updateSession(_ req: UpdateSessionRequestDTO) async throws -> SessionSummaryDTO {
        struct Res: Decodable { var summary: SessionSummaryDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpdateSession",
            request: req
        )
        return res.summary
    }

    func duplicateSession(sessionID: String, title: String = "") async throws -> SessionDetailDTO {
        struct Req: Encodable { var sessionId: String; var title: String }
        struct Res: Decodable { var session: SessionDetailDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DuplicateSession",
            request: Req(sessionId: sessionID, title: title)
        )
        return res.session
    }

    func generateSessionTitle(
        sessionID: String,
        runID: String = "",
        auxiliaryModelProfileID: String = "",
        mainModelProfileID: String = ""
    ) async throws -> GenerateSessionTitleResponseDTO {
        struct Req: Encodable {
            var sessionId: String
            var runId: String
            var auxiliaryModelProfileId: String
            var mainModelProfileId: String
        }
        return try await callUnary(
            procedure: "/harness.v1.CatalogService/GenerateSessionTitle",
            request: Req(
                sessionId: sessionID,
                runId: runID,
                auxiliaryModelProfileId: auxiliaryModelProfileID,
                mainModelProfileId: mainModelProfileID
            )
        )
    }

    func deleteSession(sessionID: String) async throws {
        struct Req: Encodable { var sessionId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteSession",
            request: Req(sessionId: sessionID)
        )
    }

    func listModelProfiles() async throws -> [ModelProfileDTO] {
        struct Res: Decodable { var profiles: [ModelProfileDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListModelProfiles",
            request: EmptyReq()
        )
        return res.profiles ?? []
    }

    func testModel(_ id: String) async throws {
        struct Request: Encodable { let profileId: String }
        struct Response: Decodable { let ok: Bool }
        let response: Response = try await callUnary(
            procedure: "/harness.v1.CatalogService/TestModel", request: Request(profileId: id))
        guard response.ok else { throw URLError(.badServerResponse) }
    }

    func listProviderModels(_ source: ModelCatalog.Source) async throws -> [CatalogModel] {
        struct Response: Decodable { var models: [CatalogModel]? }
        let result: Response = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListProviderModels",
            request: source
        )
        return (result.models ?? []).sorted { $0.id.localizedStandardCompare($1.id) == .orderedAscending }
    }

    func upsertModelProfile(_ profile: ModelProfileDTO, apiKey: String? = nil) async throws -> ModelProfileDTO {
        struct Req: Encodable { var profile: ModelProfileDTO; var apiKey: String? }
        struct Res: Decodable { var profile: ModelProfileDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpsertModelProfile",
            request: Req(profile: profile, apiKey: apiKey)
        )
        return res.profile
    }

    func deleteModelProfile(_ profileID: String) async throws {
        struct Req: Encodable { var profileId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteModelProfile",
            request: Req(profileId: profileID)
        )
    }

    func startChatGptOAuth(profileID: String, redirectURI: String, forceConsent: Bool) async throws -> (authorizeURL: URL, state: String) {
        struct Req: Encodable { var profileId: String; var redirectUri: String; var forceConsent: Bool }
        struct Res: Decodable { var authorizeUrl: String; var state: String }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/StartChatGptOAuth",
            request: Req(profileId: profileID, redirectUri: redirectURI, forceConsent: forceConsent)
        )
        guard let url = URL(string: res.authorizeUrl) else {
            throw ChatGPTOAuthClientError.oauth("控制层返回了无效的授权链接")
        }
        return (url, res.state)
    }

    func completeChatGptOAuth(
        profileID: String,
        state: String,
        code: String,
        clientID: String?,
        scope: String?
    ) async throws -> ModelProfileDTO {
        struct Req: Encodable {
            var profileId: String
            var state: String
            var code: String
            var clientId: String
            var scope: String
        }
        struct Res: Decodable { var profile: ModelProfileDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/CompleteChatGptOAuth",
            request: Req(
                profileId: profileID,
                state: state,
                code: code,
                clientId: clientID ?? "",
                scope: scope ?? ""
            )
        )
        return res.profile
    }

    // MARK: - Server Model Sync & Control-to-Server Model Migration

    func reloadControlModels(serverURL: String) async throws {
        struct Req: Encodable { var serverUrl: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/api/v1/models/reload",
            request: Req(serverUrl: serverURL)
        )
    }

    func fetchLegacyControlModelsPreview() async throws -> LegacyControlModelsPreviewDTO {
        do {
            return try await callUnary(
                procedure: "/api/v1/models/legacy-preview",
                request: EmptyReq()
            )
        } catch let ConnectClientError.serverError(_, _, status) where status == 404 || status == 405 || status == 501 {
            // Fallback for older un-upgraded control planes: inspect via ListModelProfiles (metadata only).
            let profiles = try await listModelProfiles()
            let items = profiles.map {
                LegacyControlModelPreviewItemDTO(
                    profile: $0,
                    hasApiKey: $0.hasApiKey,
                    hasBilling: false,
                    hasOAuth: $0.oauthConnected
                )
            }
            return LegacyControlModelsPreviewDTO(supported: false, hasLegacyTable: true, profiles: items)
        }
    }

    func exportLegacyControlModelsRaw() async throws -> (rawBundle: Data, includesSecrets: Bool) {
        let req = try makeRequest(procedure: "/api/v1/models/legacy-export", contentType: "application/json", body: Data("{}".utf8))
        let (data, resp) = try await session.data(for: req)
        let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
        if (200..<300).contains(status) {
            return (data, true)
        }
        if status == 404 || status == 405 || status == 501 {
            struct FallbackItem: Encodable { var profile: ModelProfileDTO }
            struct FallbackBundle: Encodable { var models: [FallbackItem] }
            let profiles = try await listModelProfiles()
            let encoded = try JSONEncoder().encode(FallbackBundle(models: profiles.map { FallbackItem(profile: $0) }))
            return (encoded, false)
        }
        if let errObj = try? JSONDecoder().decode(ConnectErrorPayload.self, from: data), let msg = errObj.message, !msg.isEmpty {
            throw ConnectClientError.serverError(code: errObj.code ?? "error", message: msg, status: status)
        }
        let raw = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "导出控制端模型失败"
        throw ConnectClientError.serverError(code: "http_\(status)", message: raw, status: status)
    }

    func importModelsBundleToServer(_ rawBundle: Data) async throws -> ServerImportModelsResultDTO {
        let req = try makeRequest(procedure: "/api/v1/models/import", contentType: "application/json", body: rawBundle)
        let (data, resp) = try await session.data(for: req)
        let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
        guard (200..<300).contains(status) else {
            if let errObj = try? JSONDecoder().decode(ConnectErrorPayload.self, from: data), let msg = errObj.message, !msg.isEmpty {
                throw ConnectClientError.serverError(code: errObj.code ?? "error", message: msg, status: status)
            }
            let raw = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "导入模型到 harness-server 失败"
            throw ConnectClientError.serverError(code: "http_\(status)", message: raw, status: status)
        }
        return try JSONDecoder().decode(ServerImportModelsResultDTO.self, from: data)
    }


    // MARK: - GitHub App Authorization

    func getGitHubAppStatus() async throws -> GitHubAppStatusDTO {
        struct EmptyReq: Encodable {}
        struct Res: Decodable { var status: GitHubAppStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/GetGitHubAppStatus",
            request: EmptyReq()
        )
        return res.status ?? GitHubAppStatusDTO()
    }

    func configureGitHubApp(
        appID: String,
        privateKeyPEM: String?,
        appSlug: String = "",
        installationID: String = ""
    ) async throws -> GitHubAppStatusDTO {
        struct Req: Encodable {
            var appId: String
            var privateKeyPem: String?
            var appSlug: String
            var installationId: String
        }
        struct Res: Decodable { var status: GitHubAppStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ConfigureGitHubApp",
            request: Req(
                appId: appID,
                privateKeyPem: privateKeyPEM?.isEmpty == false ? privateKeyPEM : nil,
                appSlug: appSlug,
                installationId: installationID
            )
        )
        return res.status ?? GitHubAppStatusDTO()
    }

    func startGitHubAppInstall(redirectURI: String = "") async throws -> (installURL: URL, state: String) {
        struct Req: Encodable { var redirectUri: String }
        struct Res: Decodable { var installUrl: String; var state: String }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/StartGitHubAppInstall",
            request: Req(redirectUri: redirectURI)
        )
        guard let url = URL(string: res.installUrl) else {
            throw ConnectClientError.invalidURL(res.installUrl)
        }
        return (url, res.state)
    }

    func completeGitHubAppInstall(
        state: String = "",
        installationID: String = "",
        setupAction: String = "install"
    ) async throws -> GitHubAppStatusDTO {
        struct Req: Encodable {
            var state: String
            var installationId: String
            var setupAction: String
        }
        struct Res: Decodable { var status: GitHubAppStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/CompleteGitHubAppInstall",
            request: Req(state: state, installationId: installationID, setupAction: setupAction)
        )
        return res.status ?? GitHubAppStatusDTO()
    }

    func testGitHubAppConnection() async throws -> GitHubAppStatusDTO {
        struct EmptyReq: Encodable {}
        struct Res: Decodable { var status: GitHubAppStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/TestGitHubAppConnection",
            request: EmptyReq()
        )
        return res.status ?? GitHubAppStatusDTO()
    }

    func disconnectGitHubApp() async throws -> Bool {
        struct EmptyReq: Encodable {}
        struct Res: Decodable { var ok: Bool? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DisconnectGitHubApp",
            request: EmptyReq()
        )
        return res.ok ?? true
    }

    func signOutChatGptOAuth(profileID: String) async throws -> (profile: ModelProfileDTO, remoteRevoked: Bool) {
        struct Req: Encodable { var profileId: String }
        struct Res: Decodable { var profile: ModelProfileDTO; var remoteRevoked: Bool? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/SignOutChatGptOAuth",
            request: Req(profileId: profileID)
        )
        return (res.profile, res.remoteRevoked ?? false)
    }

    func listMemories(projectID: String) async throws -> [MemoryItemDTO] {
        try await listMemoriesWithState(projectID: projectID).memories
    }

    func listMemoriesWithState(projectID: String) async throws -> (memories: [MemoryItemDTO], state: MemoryConsolidationStateDTO) {
        struct Req: Encodable { var projectId: String }
        struct Res: Decodable {
            var memories: [MemoryItemDTO]?
            var consolidationState: MemoryConsolidationStateDTO?
        }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListMemories",
            request: Req(projectId: projectID)
        )
        return (res.memories ?? [], res.consolidationState ?? MemoryConsolidationStateDTO())
    }

    func extractMemoriesFromSession(
        projectID: String,
        sessionID: String,
        modelProfileID: String = ""
    ) async throws -> ExtractMemoriesResponseDTO {
        struct Req: Encodable {
            var projectId: String
            var sessionId: String
            var modelProfileId: String
        }
        return try await callUnary(
            procedure: "/harness.v1.CatalogService/ExtractMemoriesFromSession",
            request: Req(projectId: projectID, sessionId: sessionID, modelProfileId: modelProfileID)
        )
    }

    func consolidateMemories(
        projectID: String,
        modelProfileID: String = "",
        force: Bool = true
    ) async throws -> ConsolidateMemoriesResponseDTO {
        struct Req: Encodable {
            var projectId: String
            var modelProfileId: String
            var force: Bool
        }
        return try await callUnary(
            procedure: "/harness.v1.CatalogService/ConsolidateMemories",
            request: Req(projectId: projectID, modelProfileId: modelProfileID, force: force)
        )
    }

    func rollbackMemoryConsolidation(projectID: String) async throws -> RollbackMemoryConsolidationResponseDTO {
        struct Req: Encodable { var projectId: String }
        return try await callUnary(
            procedure: "/harness.v1.CatalogService/RollbackMemoryConsolidation",
            request: Req(projectId: projectID)
        )
    }

    func upsertMemory(projectID: String, memory: MemoryItemDTO) async throws -> MemoryItemDTO {
        struct Req: Encodable { var projectId: String; var memory: MemoryItemDTO }
        struct Res: Decodable { var memory: MemoryItemDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpsertMemory",
            request: Req(projectId: projectID, memory: memory)
        )
        return res.memory
    }

    func deleteMemory(projectID: String, slug: String) async throws {
        struct Req: Encodable { var projectId: String; var slug: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteMemory",
            request: Req(projectId: projectID, slug: slug)
        )
    }

    func listSkills(projectID: String) async throws -> [SkillBundleDTO] {
        struct Req: Encodable { var projectId: String }
        struct Res: Decodable { var skills: [SkillBundleDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListSkills",
            request: Req(projectId: projectID)
        )
        return res.skills ?? []
    }

    func upsertSkill(projectID: String, skill: SkillBundleDTO, replaceBundledFiles: Bool = true) async throws -> SkillBundleDTO {
        struct Req: Encodable { var projectId: String; var skill: SkillBundleDTO; var replaceBundledFiles: Bool }
        struct Res: Decodable { var skill: SkillBundleDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpsertSkill",
            request: Req(projectId: projectID, skill: skill, replaceBundledFiles: replaceBundledFiles)
        )
        return res.skill
    }

    func deleteSkill(skillID: String) async throws {
        struct Req: Encodable { var skillId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteSkill",
            request: Req(skillId: skillID)
        )
    }

    func listMcpServers() async throws -> [McpServerSpecDTO] {
        struct Res: Decodable { var mcpServers: [McpServerSpecDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/ListMcpServers",
            request: EmptyReq()
        )
        return res.mcpServers ?? []
    }

    func upsertMcpServer(_ spec: McpServerSpecDTO, preserveSecretKeys: [String] = []) async throws -> McpServerSpecDTO {
        struct Req: Encodable {
            var mcpServer: McpServerSpecDTO
            var preserveSecretKeys: [String]?
        }
        struct Res: Decodable { var mcpServer: McpServerSpecDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/UpsertMcpServer",
            request: Req(mcpServer: spec, preserveSecretKeys: preserveSecretKeys.isEmpty ? nil : preserveSecretKeys)
        )
        return res.mcpServer
    }

    func deleteMcpServer(_ mcpID: String) async throws {
        struct Req: Encodable { var mcpId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.CatalogService/DeleteMcpServer",
            request: Req(mcpId: mcpID)
        )
    }

    // MARK: - ClusterAdminService (Control Plane)

    func listWorkers() async throws -> [WorkerNodeInfoDTO] {
        struct Res: Decodable { var workers: [WorkerNodeInfoDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/ListWorkers",
            request: EmptyReq()
        )
        return res.workers ?? []
    }

    func getControlUpdateStatus(checkRemote: Bool) async throws -> UpdateStatusDTO {
        struct Req: Encodable { var checkRemote: Bool }
        struct Res: Decodable { var status: UpdateStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/GetControlUpdateStatus",
            request: Req(checkRemote: checkRemote)
        )
        return res.status ?? UpdateStatusDTO()
    }

    func triggerControlUpdate(targetVersion: String = "") async throws -> UpdateStatusDTO {
        struct Req: Encodable { var targetVersion: String }
        struct Res: Decodable { var status: UpdateStatusDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/TriggerControlUpdate",
            request: Req(targetVersion: targetVersion)
        )
        return res.status ?? UpdateStatusDTO()
    }

    func checkWorkerUpdates(checkRemote: Bool) async throws -> CheckWorkerUpdatesResponseDTO {
        struct Req: Encodable { var checkRemote: Bool }
        return try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/CheckWorkerUpdates",
            request: Req(checkRemote: checkRemote)
        )
    }

    func triggerWorkerUpdate(workerIDs: [String] = [], targetVersion: String = "") async throws -> [WorkerUpdateEntryDTO] {
        struct Req: Encodable {
            var workerIds: [String]
            var targetVersion: String
        }
        struct Res: Decodable { var workers: [WorkerUpdateEntryDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/TriggerWorkerUpdate",
            request: Req(workerIds: workerIDs, targetVersion: targetVersion)
        )
        return res.workers ?? []
    }

    func listEnvTemplates(clusterID: String = "") async throws -> [EnvTemplateDTO] {
        struct Req: Encodable { var clusterId: String }
        struct Res: Decodable { var templates: [EnvTemplateDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ClusterAdminService/ListEnvTemplates",
            request: Req(clusterId: clusterID)
        )
        return res.templates ?? []
    }

    // MARK: - ExecutionService

    func submitTurn(_ req: SubmitTurnRequestDTO) async throws -> SubmitTurnResponseDTO {
        try await callUnary(procedure: "/harness.v1.ExecutionService/SubmitTurn", request: req)
    }

    func resolveInterrupt(_ resolution: InterruptResolutionDTO) async throws {
        struct Req: Encodable { var resolution: InterruptResolutionDTO }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/ResolveInterrupt",
            request: Req(resolution: resolution)
        )
    }

    func listPendingInterrupts(projectID: String = "") async throws -> [InterruptRequestDTO] {
        struct Req: Encodable { var projectId: String }
        struct Res: Decodable { var interrupts: [InterruptRequestDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/ListPendingInterrupts",
            request: Req(projectId: projectID)
        )
        return res.interrupts ?? []
    }

    func revokeSessionGrant(sessionID: String, grantID: String = "", revokeAll: Bool = false) async throws -> [SessionGrantDTO] {
        struct Req: Encodable {
            var sessionId: String
            var grantId: String
            var revokeAll: Bool
        }
        struct Res: Decodable { var grants: [SessionGrantDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/RevokeSessionGrant",
            request: Req(sessionId: sessionID, grantId: grantID, revokeAll: revokeAll)
        )
        return res.grants ?? []
    }

    func retryMcpServer(runID: String, serverID: String) async throws {
        struct Req: Encodable {
            var runId: String
            var serverId: String
        }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/RetryMcpServer",
            request: Req(runId: runID, serverId: serverID)
        )
    }

    // MARK: - Checkpoints & Git Operations (F02–F04)

    func listCheckpoints(sessionID: String) async throws -> ListCheckpointsResponseDTO {
        struct Req: Encodable { var sessionId: String }
        return try await callUnary(
            procedure: "/harness.v1.ExecutionService/ListCheckpoints",
            request: Req(sessionId: sessionID)
        )
    }

    func createManualCheckpoint(
        sessionID: String,
        title: String = "",
        target: ComputeTargetDTO? = nil
    ) async throws -> CheckpointRecordDTO {
        struct Req: Encodable {
            var sessionId: String
            var title: String
            var target: ComputeTargetDTO?
        }
        struct Res: Decodable { var checkpoint: CheckpointRecordDTO }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/CreateManualCheckpoint",
            request: Req(sessionId: sessionID, title: title, target: target)
        )
        return res.checkpoint
    }

    func getCheckpointDiff(
        sessionID: String,
        checkpointID: String = "",
        compareToCheckpointID: String = "",
        relativePath: String = ""
    ) async throws -> [FileUnifiedDiffDTO] {
        struct Req: Encodable {
            var sessionId: String
            var checkpointId: String
            var compareToCheckpointId: String
            var relativePath: String
        }
        struct Res: Decodable { var diffs: [FileUnifiedDiffDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/GetCheckpointDiff",
            request: Req(
                sessionId: sessionID,
                checkpointId: checkpointID,
                compareToCheckpointId: compareToCheckpointID,
                relativePath: relativePath
            )
        )
        return res.diffs ?? []
    }

    func restoreCheckpoint(
        sessionID: String,
        checkpointID: String,
        rewindMessages: Bool = false,
        target: ComputeTargetDTO? = nil
    ) async throws -> RestoreCheckpointResponseDTO {
        struct Req: Encodable {
            var sessionId: String
            var checkpointId: String
            var rewindMessages: Bool
            var target: ComputeTargetDTO?
        }
        return try await callUnary(
            procedure: "/harness.v1.ExecutionService/RestoreCheckpoint",
            request: Req(
                sessionId: sessionID,
                checkpointId: checkpointID,
                rewindMessages: rewindMessages,
                target: target
            )
        )
    }

    func revertSessionFiles(
        sessionID: String,
        relativePaths: [String] = [],
        revertAll: Bool = false,
        target: ComputeTargetDTO? = nil
    ) async throws -> RevertSessionFilesResponseDTO {
        struct Req: Encodable {
            var sessionId: String
            var relativePaths: [String]
            var revertAll: Bool
            var target: ComputeTargetDTO?
        }
        return try await callUnary(
            procedure: "/harness.v1.ExecutionService/RevertSessionFiles",
            request: Req(
                sessionId: sessionID,
                relativePaths: relativePaths,
                revertAll: revertAll,
                target: target
            )
        )
    }

    func runGitAction(
        sessionID: String,
        action: GitActionKindDTO,
        paths: [String] = [],
        all: Bool = false,
        commitMessage: String = "",
        stageAllIfEmpty: Bool = false,
        staged: Bool = false,
        commitHash: String = "",
        targetBranch: String = "",
        target: ComputeTargetDTO? = nil
    ) async throws -> RunGitActionResponseDTO {
        struct Req: Encodable {
            var sessionId: String
            var action: GitActionKindDTO
            var paths: [String]
            var all: Bool
            var commitMessage: String
            var stageAllIfEmpty: Bool
            var staged: Bool
            var commitHash: String
            var targetBranch: String
            var target: ComputeTargetDTO?
        }
        return try await callUnary(
            procedure: "/harness.v1.ExecutionService/RunGitAction",
            request: Req(
                sessionId: sessionID,
                action: action,
                paths: paths,
                all: all,
                commitMessage: commitMessage,
                stageAllIfEmpty: stageAllIfEmpty,
                staged: staged,
                commitHash: commitHash,
                targetBranch: targetBranch,
                target: target
            )
        )
    }

    /// Returns the control-plane run record (status), used to recover after an event-stream disconnect.
    func getRun(runID: String) async throws -> RunRecordDTO {
        struct Req: Encodable { var runId: String }
        struct Res: Decodable { var run: RunRecordDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/GetRun",
            request: Req(runId: runID)
        )
        return res.run ?? RunRecordDTO()
    }

    func listRuns(sessionID: String) async throws -> [RunRecordDTO] {
        struct Req: Encodable { var sessionId: String }
        struct Res: Decodable { var runs: [RunRecordDTO]? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/ListRuns", request: Req(sessionId: sessionID))
        return res.runs ?? []
    }

    func cancelRun(runID: String) async throws {
        struct Req: Encodable { var runId: String }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/CancelRun",
            request: Req(runId: runID)
        )
    }

    /// Streams real-time RunEvents from `afterSeq` using Connect v1 `application/connect+json` framing.
    func subscribeRunEvents(runID: String, afterSeq: UInt64 = 0) -> AsyncThrowingStream<RunEventDTO, Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    let jsonReq = try JSONEncoder().encode(
                        SubscribeRunEventsRequestDTO(runId: runID, afterSeq: String(afterSeq))
                    )
                    let enveloped = ConnectEnvelopeParser.encodeEnvelope(flags: 0x00, payload: jsonReq)
                    let req = try self.makeRequest(
                        procedure: "/harness.v1.ExecutionService/SubscribeRunEvents",
                        contentType: "application/connect+json",
                        body: enveloped
                    )
                    let (bytes, response) = try await self.streamSession.bytes(for: req)
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 500
                    ClientDiag.log("run_stream_open", fields: ["run_id": runID, "after_seq": afterSeq, "http_status": status])
                    guard (200..<300).contains(status) else {
                        throw ConnectClientError.serverError(
                            code: "stream_http_\(status)",
                            message: "订阅事件流失败 (HTTP \(status))",
                            status: status
                        )
                    }

                    var parser = ConnectEnvelopeParser()
                    let decoder = JSONDecoder()
                    for try await byte in bytes {
                        if Task.isCancelled { break }
                        parser.appendByte(byte)
                        while let (flags, payload) = parser.nextFrame() {
                            if (flags & 0x02) != 0 {
                                if let end = try? decoder.decode(ConnectStreamEndPayload.self, from: payload),
                                   let err = end.error {
                                    throw ConnectClientError.serverError(
                                        code: err.code ?? "stream_error",
                                        message: err.message ?? "事件流异常中断",
                                        status: 500
                                    )
                                }
                                continuation.finish()
                                return
                            }
                            let event = try decoder.decode(RunEventDTO.self, from: payload)
                            continuation.yield(event)
                        }
                    }
                    continuation.finish()
                } catch {
                    var f = ClientDiag.errorFields(error)
                    f["run_id"] = runID
                    f["after_seq"] = afterSeq
                    f["task_cancelled"] = Task.isCancelled
                    ClientDiag.log("run_stream_error", fields: f)
                    if !Task.isCancelled {
                        continuation.finish(throwing: error)
                    } else {
                        continuation.finish()
                    }
                }
            }
            continuation.onTermination = { _ in
                task.cancel()
            }
        }
    }

    // MARK: - Remote Browser (X03 / X04)

    func getBrowserState(sessionID: String) async throws -> BrowserPageStateDTO {
        struct Req: Encodable { var sessionId: String }
        struct Res: Decodable { var state: BrowserPageStateDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/GetBrowserState",
            request: Req(sessionId: sessionID)
        )
        return res.state ?? BrowserPageStateDTO()
    }

    func setBrowserController(sessionID: String, controller: BrowserControllerDTO) async throws -> BrowserPageStateDTO {
        struct Req: Encodable { var sessionId: String; var controller: BrowserControllerDTO }
        struct Res: Decodable { var state: BrowserPageStateDTO? }
        let res: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/SetBrowserController",
            request: Req(sessionId: sessionID, controller: controller)
        )
        return res.state ?? BrowserPageStateDTO()
    }

    func sendBrowserInput(sessionID: String, input: BrowserInputEventDTO) async throws {
        struct Req: Encodable { var sessionId: String; var input: BrowserInputEventDTO }
        struct Res: Decodable { var ok: Bool? }
        let _: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/SendBrowserInput",
            request: Req(sessionId: sessionID, input: input)
        )
    }

    /// Streams live JPEG screencast frames and state changes for a session's remote browser page.
    func subscribeBrowser(sessionID: String) -> AsyncThrowingStream<BrowserStreamEventDTO, Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    struct Req: Encodable { var sessionId: String }
                    let jsonReq = try JSONEncoder().encode(Req(sessionId: sessionID))
                    let enveloped = ConnectEnvelopeParser.encodeEnvelope(flags: 0x00, payload: jsonReq)
                    let req = try self.makeRequest(
                        procedure: "/harness.v1.ExecutionService/SubscribeBrowser",
                        contentType: "application/connect+json",
                        body: enveloped
                    )
                    let (bytes, response) = try await self.streamSession.bytes(for: req)
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 500
                    guard (200..<300).contains(status) else {
                        throw ConnectClientError.serverError(
                            code: "browser_stream_http_\(status)",
                            message: "订阅浏览器画面失败 (HTTP \(status))",
                            status: status
                        )
                    }

                    var parser = ConnectEnvelopeParser()
                    let decoder = JSONDecoder()
                    for try await byte in bytes {
                        if Task.isCancelled { break }
                        parser.appendByte(byte)
                        while let (flags, payload) = parser.nextFrame() {
                            if (flags & 0x02) != 0 {
                                if let end = try? decoder.decode(ConnectStreamEndPayload.self, from: payload),
                                   let err = end.error {
                                    throw ConnectClientError.serverError(
                                        code: err.code ?? "browser_stream_error",
                                        message: err.message ?? "浏览器画面流中断",
                                        status: 500
                                    )
                                }
                                continuation.finish()
                                return
                            }
                            let event = try decoder.decode(BrowserStreamEventDTO.self, from: payload)
                            continuation.yield(event)
                        }
                    }
                    continuation.finish()
                } catch {
                    if !Task.isCancelled {
                        continuation.finish(throwing: error)
                    } else {
                        continuation.finish()
                    }
                }
            }
            continuation.onTermination = { _ in
                task.cancel()
            }
        }
    }
}

extension HarnessConnectClient {
    func backgroundTasks(sessionID: String) async throws -> [BackgroundTaskDTO] {
        struct Req: Encodable { let sessionId: String }
        struct Res: Decodable { let tasks: [BackgroundTaskDTO]? }
        let response: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/ListBackgroundTasks",
            request: Req(sessionId: sessionID))
        return response.tasks ?? []
    }

    func cancelTask(_ task: BackgroundTaskDTO) async throws {
        struct Req: Encodable { let sessionId, runId, id: String }
        struct Res: Decodable {}
        let _: Res = try await callUnary(
            procedure: "/harness.v1.ExecutionService/CancelBackgroundTask",
            request: Req(sessionId: task.sessionId, runId: task.runId, id: task.id))
    }
}
