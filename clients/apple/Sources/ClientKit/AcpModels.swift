import Foundation

struct AcpAgentConfigDTO: Codable, Identifiable, Equatable, Hashable {
    var id: String
    var name: String
    var command: String
    var args: [String]
    var env: [String: String]?
    var secretEnvKeys: [String]?
    var preserveSecretKeys: [String]?
    var defaultMode: String?
    var authMethodID: String?
    var passMcpServers: Bool
    var enabled: Bool
    var updatedAtMs: Int64?

    enum CodingKeys: String, CodingKey {
        case id, name, command, args, env, enabled
        case secretEnvKeys = "secret_env_keys"
        case preserveSecretKeys = "preserve_secret_keys"
        case defaultMode = "default_mode"
        case authMethodID = "auth_method_id"
        case passMcpServers = "pass_mcp_servers"
        case updatedAtMs = "updated_at_ms"
    }

    init(
        id: String = "",
        name: String = "agent",
        command: String = "",
        args: [String] = [],
        env: [String: String]? = [:],
        secretEnvKeys: [String]? = nil,
        preserveSecretKeys: [String]? = nil,
        defaultMode: String? = "",
        authMethodID: String? = "",
        passMcpServers: Bool = true,
        enabled: Bool = true,
        updatedAtMs: Int64? = nil
    ) {
        self.id = id
        self.name = name
        self.command = command
        self.args = args
        self.env = env
        self.secretEnvKeys = secretEnvKeys
        self.preserveSecretKeys = preserveSecretKeys
        self.defaultMode = defaultMode
        self.authMethodID = authMethodID
        self.passMcpServers = passMcpServers
        self.enabled = enabled
        self.updatedAtMs = updatedAtMs
    }

    var commandPreview: String {
        ([command] + args).filter { !$0.isEmpty }.joined(separator: " ")
    }
}

struct AcpAuthMethodDTO: Codable, Equatable, Hashable {
    let id: String
    let name: String
}

struct AcpDetectResponseDTO: Codable, Equatable {
    let agents: [AcpAgentConfigDTO]
    let saved: Int?
    let detail: String?
}

struct AcpTestResponseDTO: Codable, Equatable {
    let ok: Bool
    let message: String
    let agentInfo: String?
    let protocolVersion: Int?
    let supportsLoadSession: Bool?
    let authMethods: [AcpAuthMethodDTO]?
    let stderr: String?

    enum CodingKeys: String, CodingKey {
        case ok, message, stderr
        case agentInfo = "agent_info"
        case protocolVersion = "protocol_version"
        case supportsLoadSession = "supports_load_session"
        case authMethods = "auth_methods"
    }
}

struct AcpAuditRecordDTO: Codable, Identifiable, Equatable {
    let id: String
    let projectID: String
    let sessionID: String
    let runID: String
    let agent: String
    let acpSessionID: String
    let startedAtMs: Int64
    let durationMs: Int64
    let toolCalls: Int
    let filesChanged: [String]
    let stopReason: String
    let error: String?
    let worktree: String?

    enum CodingKeys: String, CodingKey {
        case id, agent, error, worktree
        case projectID = "project_id"
        case sessionID = "session_id"
        case runID = "run_id"
        case acpSessionID = "acp_session_id"
        case startedAtMs = "started_at_ms"
        case durationMs = "duration_ms"
        case toolCalls = "tool_calls"
        case filesChanged = "files_changed"
        case stopReason = "stop_reason"
    }
}

extension HarnessConnectClient {
    private struct AcpOpRequest: Encodable {
        let operation: String
        var id: String? = nil
        var project_id: String? = nil
        var session_id: String? = nil
        var worker_id: String? = nil
        var label_selector: String? = nil
        var save: Bool? = nil
        var limit: Int? = nil
        var agent: AcpAgentConfigDTO? = nil
    }

    private struct AcpListResponse: Decodable {
        let agents: [AcpAgentConfigDTO]
    }

    private struct AcpUpsertResponse: Decodable {
        let agent: AcpAgentConfigDTO
    }

    private struct AcpDeleteResponse: Decodable {
        let deleted: Bool
    }

    private struct AcpAuditListResponse: Decodable {
        let records: [AcpAuditRecordDTO]
    }

    func listAcpAgents() async throws -> [AcpAgentConfigDTO] {
        let resp: AcpListResponse = try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "list_agents")
        )
        return resp.agents
    }

    func upsertAcpAgent(_ agent: AcpAgentConfigDTO) async throws -> AcpAgentConfigDTO {
        let resp: AcpUpsertResponse = try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "upsert_agent", agent: agent)
        )
        return resp.agent
    }

    func deleteAcpAgent(id: String) async throws {
        let _: AcpDeleteResponse = try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "delete_agent", id: id)
        )
    }

    func detectAcpAgents(workerID: String? = nil, save: Bool = true) async throws -> AcpDetectResponseDTO {
        try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "detect_agents", worker_id: workerID, save: save)
        )
    }

    func testAcpAgent(_ agent: AcpAgentConfigDTO, workerID: String? = nil) async throws -> AcpTestResponseDTO {
        try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "test_agent", id: agent.id.isEmpty ? nil : agent.id, worker_id: workerID, agent: agent)
        )
    }

    func listAcpAudit(projectID: String? = nil, sessionID: String? = nil, limit: Int = 50) async throws -> [AcpAuditRecordDTO] {
        let resp: AcpAuditListResponse = try await callUnary(
            procedure: "/api/v1/acp",
            request: AcpOpRequest(operation: "list_audit", project_id: projectID, session_id: sessionID, limit: limit)
        )
        return resp.records
    }
}
