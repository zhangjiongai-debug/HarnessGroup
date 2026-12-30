import Foundation

// MARK: - ProtoJSON 64-bit Integer & Enum Helpers

/// Decodes ProtoJSON int64/uint64 values whether serialized as JSON strings ("123") or numbers (123).
enum ProtoNum {
    static func decodeInt64<K: CodingKey>(_ c: KeyedDecodingContainer<K>, forKey key: K) -> Int64 {
        if let s = try? c.decodeIfPresent(String.self, forKey: key), let v = Int64(s) { return v }
        if let n = try? c.decodeIfPresent(Int64.self, forKey: key) { return n }
        return 0
    }

    static func decodeUInt64<K: CodingKey>(_ c: KeyedDecodingContainer<K>, forKey key: K) -> UInt64 {
        if let s = try? c.decodeIfPresent(String.self, forKey: key), let v = UInt64(s) { return v }
        if let n = try? c.decodeIfPresent(UInt64.self, forKey: key) { return n }
        return 0
    }
}

// MARK: - Core Enums

enum EndpointModeDTO: String, Codable, Sendable {
    case unspecified = "ENDPOINT_MODE_UNSPECIFIED"
    case controlPlane = "ENDPOINT_MODE_CONTROL_PLANE"

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            self = (n == 1) ? .controlPlane : .unspecified
            return
        }
        self = .unspecified
    }
}

enum ProviderKindDTO: String, Codable, CaseIterable, Identifiable, Sendable {
    case openAICompatible = "PROVIDER_KIND_OPENAI_COMPATIBLE"
    case openAIResponses = "PROVIDER_KIND_OPENAI_RESPONSES"
    case anthropic = "PROVIDER_KIND_ANTHROPIC"
    case chatGPT = "PROVIDER_KIND_CHATGPT"
    case gemini = "PROVIDER_KIND_GEMINI"

    var id: String { rawValue }
    var usesResponsesAPI: Bool { self == .openAIResponses || self == .chatGPT }
    var supportsReasoning: Bool { self == .openAIResponses || self == .chatGPT || self == .gemini }
    var displayName: String {
        switch self {
        case .openAICompatible: return "OpenAI 兼容 (Chat Completions)"
        case .openAIResponses: return "OpenAI Responses (/responses)"
        case .anthropic: return "Anthropic Messages (/v1/messages)"
        case .chatGPT: return "ChatGPT 登录（使用 ChatGPT 套餐）"
        case .gemini: return "Gemini Interactions (/v1beta/interactions)"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 2: self = .openAIResponses
            case 3: self = .anthropic
            case 4: self = .chatGPT
            case 5: self = .gemini
            default: self = .openAICompatible
            }
            return
        }
        self = .openAICompatible
    }
}

enum PermissionModeDTO: String, Codable, CaseIterable, Identifiable, Sendable {
    case ask = "PERMISSION_MODE_ASK"
    case autoApprove = "PERMISSION_MODE_AUTO_APPROVE"
    case readOnly = "PERMISSION_MODE_READ_ONLY"

    var id: String { rawValue }
    var displayName: String {
        switch self {
        case .ask: return "危险操作需审批"
        case .autoApprove: return "自动批准"
        case .readOnly: return "只读模式"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 2: self = .autoApprove
            case 3: self = .readOnly
            default: self = .ask
            }
            return
        }
        self = .ask
    }
}

enum RunStatusDTO: String, Codable, Sendable {
    case unspecified = "RUN_STATUS_UNSPECIFIED"
    case queued = "RUN_STATUS_QUEUED"
    case buildingImage = "RUN_STATUS_BUILDING_IMAGE"
    case startingPod = "RUN_STATUS_STARTING_POD"
    case materializing = "RUN_STATUS_MATERIALIZING"
    case running = "RUN_STATUS_RUNNING"
    case waitingApproval = "RUN_STATUS_WAITING_APPROVAL"
    case finalizing = "RUN_STATUS_FINALIZING"
    case completed = "RUN_STATUS_COMPLETED"
    case failed = "RUN_STATUS_FAILED"
    case cancelled = "RUN_STATUS_CANCELLED"
    case failedWorkerLost = "RUN_STATUS_FAILED_WORKER_LOST"
    case paused = "RUN_STATUS_PAUSED"

    var isTerminal: Bool {
        switch self {
        case .completed, .failed, .cancelled, .failedWorkerLost, .paused: return true
        default: return false
        }
    }

    var badgeText: String {
        switch self {
        case .queued: return "排队中"
        case .buildingImage: return "构建镜像"
        case .startingPod: return "拉起容器"
        case .materializing: return "准备工作区"
        case .running: return "运行中"
        case .waitingApproval: return "待人工审批"
        case .finalizing: return "收尾提交"
        case .completed: return "已完成"
        case .failed: return "失败"
        case .cancelled: return "已中止"
        case .failedWorkerLost: return "节点失联"
        case .paused: return "已暂停"
        case .unspecified: return "就绪"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            let table: [Int: Self] = [
                1: .queued, 2: .buildingImage, 3: .startingPod, 4: .materializing,
                5: .running, 6: .waitingApproval, 7: .finalizing, 8: .completed,
                9: .failed, 10: .cancelled, 11: .failedWorkerLost, 12: .paused,
            ]
            self = table[n] ?? .unspecified
            return
        }
        self = .unspecified
    }
}

enum PauseReasonDTO: String, Codable, Sendable {
    case unspecified = "PAUSE_REASON_UNSPECIFIED"
    case turnLimit = "PAUSE_REASON_TURN_LIMIT"
    case loopGuard = "PAUSE_REASON_LOOP_GUARD"
    case maxTokens = "PAUSE_REASON_MAX_TOKENS"
    case malformedToolCall = "PAUSE_REASON_MALFORMED_TOOL_CALL"
    case userStopped = "PAUSE_REASON_USER_STOPPED"

    var defaultDisplayText: String {
        switch self {
        case .turnLimit: return "已达到最大轮数上限，任务已暂停"
        case .loopGuard: return "触发死循环保护，任务已暂停"
        case .maxTokens: return "单次输出连续达到 Token 上限，任务已暂停"
        case .malformedToolCall: return "模型连续返回异常调用或无可见答复，任务已暂停"
        case .userStopped: return "已由用户停止，可继续执行"
        case .unspecified: return ""
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .turnLimit
            case 2: self = .loopGuard
            case 3: self = .maxTokens
            case 4: self = .malformedToolCall
            case 5: self = .userStopped
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

enum TodoStatusDTO: String, Codable, Sendable {
    case pending = "TODO_STATUS_PENDING"
    case inProgress = "TODO_STATUS_IN_PROGRESS"
    case completed = "TODO_STATUS_COMPLETED"

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 2: self = .inProgress
            case 3: self = .completed
            default: self = .pending
            }
            return
        }
        self = .pending
    }
}

enum InterruptDecisionDTO: String, Codable, Sendable {
    case allowOnce = "INTERRUPT_DECISION_ALLOW_ONCE"
    case allowAlways = "INTERRUPT_DECISION_ALLOW_ALWAYS"
    case allowPrefix = "INTERRUPT_DECISION_ALLOW_PREFIX"
    case deny = "INTERRUPT_DECISION_DENY"
    case allowForRun = "INTERRUPT_DECISION_ALLOW_FOR_RUN"
    case allowForSession = "INTERRUPT_DECISION_ALLOW_FOR_SESSION"
    case allowPrefixSession = "INTERRUPT_DECISION_ALLOW_PREFIX_SESSION"
    case allowPrefixRule = "INTERRUPT_DECISION_ALLOW_PREFIX_RULE"
}

enum GrantKindDTO: String, Codable, Sendable {
    case unspecified = "GRANT_KIND_UNSPECIFIED"
    case tool = "GRANT_KIND_TOOL"
    case commandPrefix = "GRANT_KIND_COMMAND_PREFIX"

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .tool
            case 2: self = .commandPrefix
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct SessionGrantDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var sessionId: String = ""
    var kind: GrantKindDTO = .unspecified
    var value: String = ""
    var agentScope: String = ""
    var createdAtUnixMs: Int64 = 0

    enum CodingKeys: String, CodingKey { case id, sessionId, kind, value, agentScope, createdAtUnixMs }
    init(id: String = "", sessionId: String = "", kind: GrantKindDTO = .tool, value: String = "", agentScope: String = "", createdAtUnixMs: Int64 = 0) {
        self.id = id
        self.sessionId = sessionId
        self.kind = kind
        self.value = value
        self.agentScope = agentScope
        self.createdAtUnixMs = createdAtUnixMs
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        kind = (try? c.decodeIfPresent(GrantKindDTO.self, forKey: .kind)) ?? .unspecified
        value = (try? c.decodeIfPresent(String.self, forKey: .value)) ?? ""
        agentScope = (try? c.decodeIfPresent(String.self, forKey: .agentScope)) ?? ""
        createdAtUnixMs = ProtoNum.decodeInt64(c, forKey: .createdAtUnixMs)
    }
}

enum McpConnectionStateDTO: String, Codable, Sendable {
    case unspecified = "MCP_CONNECTION_STATE_UNSPECIFIED"
    case disconnected = "MCP_CONNECTION_STATE_DISCONNECTED"
    case connecting = "MCP_CONNECTION_STATE_CONNECTING"
    case connected = "MCP_CONNECTION_STATE_CONNECTED"
    case failed = "MCP_CONNECTION_STATE_FAILED"

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .disconnected
            case 2: self = .connecting
            case 3: self = .connected
            case 4: self = .failed
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

// MARK: - Core Messages

struct ToolUseDTO: Codable, Equatable, Sendable {
    var id: String = ""
    var name: String = ""
    var inputJson: String = "{}"
}

struct ToolResultDTO: Codable, Equatable, Sendable {
    var toolUseId: String = ""
    var content: String = ""
    var isError: Bool = false
    var images: [ImageRefDTO] = []

    enum CodingKeys: String, CodingKey { case toolUseId, content, isError, images }
    init(toolUseId: String = "", content: String = "", isError: Bool = false, images: [ImageRefDTO] = []) {
        self.toolUseId = toolUseId
        self.content = content
        self.isError = isError
        self.images = images
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        toolUseId = (try? c.decodeIfPresent(String.self, forKey: .toolUseId)) ?? ""
        content = (try? c.decodeIfPresent(String.self, forKey: .content)) ?? ""
        isError = (try? c.decodeIfPresent(Bool.self, forKey: .isError)) ?? false
        images = (try? c.decodeIfPresent([ImageRefDTO].self, forKey: .images)) ?? []
    }
}

struct EncryptedReasoningDTO: Codable, Equatable, Sendable {
    var id: String?
    var summary: [String]?
    var encryptedContent: String?
}

struct ContentBlockDTO: Codable, Equatable, Sendable {
    var text: String?
    var thinking: String?
    var reasoning: EncryptedReasoningDTO?
    var toolUse: ToolUseDTO?
    var toolResult: ToolResultDTO?
    var image: ImageRefDTO?

    static func textBlock(_ s: String) -> ContentBlockDTO {
        ContentBlockDTO(text: s)
    }

    static func imageBlock(_ image: ImageRefDTO) -> ContentBlockDTO {
        ContentBlockDTO(image: image)
    }
}

/// Image attachment reference; `inlineBytes` is base64 in the Connect JSON encoding.
struct ImageRefDTO: Codable, Equatable, Sendable {
    var artifactId: String?
    var mimeType: String?
    var downloadUrl: String?
    var inlineBytes: Data?
    var width: Int32?
    var height: Int32?
    var filename: String?
}

struct ChatMessageDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = UUID().uuidString
    var role: String = "user"
    var blocks: [ContentBlockDTO] = []
    var createdAtUnixMs: Int64 = 0
    var synthetic: Bool = false
    var compactedRequest: String = ""

    enum CodingKeys: String, CodingKey { case id, role, blocks, createdAtUnixMs, synthetic, compactedRequest }

    init(id: String = UUID().uuidString, role: String = "user", blocks: [ContentBlockDTO] = [], synthetic: Bool = false) {
        self.id = id
        self.role = role
        self.blocks = blocks
        self.createdAtUnixMs = Int64(Date().timeIntervalSince1970 * 1000)
        self.synthetic = synthetic
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        role = (try? c.decodeIfPresent(String.self, forKey: .role)) ?? "user"
        blocks = (try? c.decodeIfPresent([ContentBlockDTO].self, forKey: .blocks)) ?? []
        createdAtUnixMs = ProtoNum.decodeInt64(c, forKey: .createdAtUnixMs)
        synthetic = (try? c.decodeIfPresent(Bool.self, forKey: .synthetic)) ?? false
        compactedRequest = (try? c.decodeIfPresent(String.self, forKey: .compactedRequest)) ?? ""
    }

    var plainText: String {
        blocks.compactMap(\.text).joined(separator: "\n")
    }

    var hasToolUse: Bool {
        blocks.contains { $0.toolUse != nil }
    }

    /// Aligns with HarnessStudio ChatMessage.isToolResultMessage.
    var isToolResultMessage: Bool {
        role == "user" && blocks.contains { $0.toolResult != nil }
    }

    var hasOnlyToolResults: Bool {
        role == "user" && !blocks.isEmpty && blocks.allSatisfy { $0.toolResult != nil }
    }

    /// Aligns with HarnessStudio ChatMessage.isTaskAnchor for compact progressView.
    var isTaskAnchor: Bool {
        role == "user" && !isToolResultMessage && (!synthetic || !compactedRequest.isEmpty)
    }

    var taskRequestText: String {
        !compactedRequest.isEmpty ? compactedRequest : plainText
    }
}

struct TodoItemDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = UUID().uuidString
    var content: String = ""
    var status: TodoStatusDTO = .pending
    var activeForm: String = ""

    var outcome = ""
    var reason = ""
    var source = ""
    var toolUseId = ""
    var attempt = 0
    var target = ""

    enum CodingKeys: String, CodingKey {
        case id, content, status, activeForm, outcome, reason, source, toolUseId, attempt, target
    }
    init(id: String = UUID().uuidString, content: String, status: TodoStatusDTO = .pending, activeForm: String = "") {
        self.id = id
        self.content = content
        self.status = status
        self.activeForm = activeForm
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        content = (try? c.decodeIfPresent(String.self, forKey: .content)) ?? ""
        status = (try? c.decodeIfPresent(TodoStatusDTO.self, forKey: .status)) ?? .pending
        activeForm = (try? c.decodeIfPresent(String.self, forKey: .activeForm)) ?? ""
        outcome = (try? c.decode(String.self, forKey: .outcome)) ?? ""
        reason = (try? c.decode(String.self, forKey: .reason)) ?? ""
        source = (try? c.decode(String.self, forKey: .source)) ?? ""
        toolUseId = (try? c.decode(String.self, forKey: .toolUseId)) ?? ""
        attempt = (try? c.decode(Int.self, forKey: .attempt)) ?? 0
        target = (try? c.decode(String.self, forKey: .target)) ?? ""
    }

    enum Display: String {
        case done = "已完成", active = "进行中", pending = "待处理", unverified = "未确认"
        case blocked = "受阻", failed = "失败", waiting = "待确认", paused = "已暂停", cancelled = "已中止"
    }

    func display(running: Bool, run: RunStatusDTO) -> Display {
        if status == .completed { return .done }
        if status == .inProgress && running && !run.isTerminal { return .active }
        switch outcome {
        case "blocked": return .blocked
        case "failed": return .failed
        case "waiting": return .waiting
        case "paused": return .paused
        case "cancelled": return .cancelled
        case "unverified": return .unverified
        default: break
        }
        guard status == .inProgress else { return .pending }
        // Old workers may leave a live item behind when a run stops.
        switch run {
        case .paused: return .paused
        case .cancelled: return .cancelled
        case .failed, .failedWorkerLost: return .failed
        default: return .unverified
        }
    }
}

struct TokenUsageDTO: Codable, Equatable, Sendable {
    var inputTokens: Int64 = 0
    var outputTokens: Int64 = 0
    var cacheReadTokens: Int64 = 0
    var cacheWriteTokens: Int64 = 0

    enum CodingKeys: String, CodingKey { case inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens }
    init(inputTokens: Int64 = 0, outputTokens: Int64 = 0) {
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        inputTokens = ProtoNum.decodeInt64(c, forKey: .inputTokens)
        outputTokens = ProtoNum.decodeInt64(c, forKey: .outputTokens)
        cacheReadTokens = ProtoNum.decodeInt64(c, forKey: .cacheReadTokens)
        cacheWriteTokens = ProtoNum.decodeInt64(c, forKey: .cacheWriteTokens)
    }
}

struct UsageRecordDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = UUID().uuidString
    var providerName: String = ""
    var model: String = ""
    var usage: TokenUsageDTO = TokenUsageDTO()
    var recordedAtUnixMs: Int64 = 0
    var runId: String = ""
    var sessionId: String = ""
    var cacheReported: Bool? = nil
    var logicalRound: UInt32 = 0
    var attemptCount: UInt32 = 0
    var retryReason: String = ""

    var category: String
    static let categories = ["UNSPECIFIED", "MAIN", "MEMORY", "COMPACTION", "TITLE", "WORKFLOW", "SUBAGENT", "TEAMMATE", "EVALUATOR"].map { "USAGE_CATEGORY_" + $0 }
    var isMain: Bool { category == Self.categories[0] || category == Self.categories[1] }
    var isCompaction: Bool { category == "USAGE_CATEGORY_COMPACTION" }
    var effectiveAttemptCount: Int { max(1, Int(attemptCount)) }
    var isCacheReported: Bool { cacheReported ?? (usage.cacheReadTokens > 0 || usage.cacheWriteTokens > 0) }

    var categoryDisplayName: String {
        Self.displayName(for: category)
    }

    static func displayName(for category: String) -> String {
        switch category {
        case "USAGE_CATEGORY_MAIN", "USAGE_CATEGORY_UNSPECIFIED", "": return "主对话"
        case "USAGE_CATEGORY_EVALUATOR": return "目标评估"
        case "USAGE_CATEGORY_TITLE": return "自动标题"
        case "USAGE_CATEGORY_COMPACTION": return "上下文压缩"
        case "USAGE_CATEGORY_MEMORY": return "记忆筛选"
        case "USAGE_CATEGORY_SUBAGENT": return "子智能体"
        case "USAGE_CATEGORY_WORKFLOW": return "工作流"
        case "USAGE_CATEGORY_TEAMMATE": return "队友"
        default: return category
        }
    }

    enum CodingKeys: String, CodingKey {
        case id, providerName, model, usage, category, recordedAtUnixMs, runId, sessionId
        case cacheReported, logicalRound, attemptCount, retryReason
    }
    init(
        id: String = UUID().uuidString,
        category: String = "USAGE_CATEGORY_MAIN",
        providerName: String = "",
        model: String = "",
        usage: TokenUsageDTO = TokenUsageDTO(),
        recordedAtUnixMs: Int64 = 0,
        runId: String = "",
        sessionId: String = "",
        cacheReported: Bool? = nil,
        logicalRound: UInt32 = 0,
        attemptCount: UInt32 = 0,
        retryReason: String = ""
    ) {
        self.id = id
        self.category = category
        self.providerName = providerName
        self.model = model
        self.usage = usage
        self.recordedAtUnixMs = recordedAtUnixMs
        self.runId = runId
        self.sessionId = sessionId
        self.cacheReported = cacheReported
        self.logicalRound = logicalRound
        self.attemptCount = attemptCount
        self.retryReason = retryReason
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        if let index = try? c.decode(Int.self, forKey: .category), Self.categories.indices.contains(index) {
            category = Self.categories[index]
        } else {
            category = (try? c.decode(String.self, forKey: .category)) ?? Self.categories[0]
        }
        providerName = (try? c.decodeIfPresent(String.self, forKey: .providerName)) ?? ""
        model = (try? c.decodeIfPresent(String.self, forKey: .model)) ?? ""
        usage = (try? c.decodeIfPresent(TokenUsageDTO.self, forKey: .usage)) ?? TokenUsageDTO()
        recordedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .recordedAtUnixMs)
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        cacheReported = try? c.decodeIfPresent(Bool.self, forKey: .cacheReported)
        logicalRound = (try? c.decodeIfPresent(UInt32.self, forKey: .logicalRound)) ?? 0
        attemptCount = (try? c.decodeIfPresent(UInt32.self, forKey: .attemptCount)) ?? 0
        retryReason = (try? c.decodeIfPresent(String.self, forKey: .retryReason)) ?? ""
    }
}

enum GoalStatusDTO: String, Codable, Equatable, Sendable {
    case unspecified = "GOAL_STATUS_UNSPECIFIED"
    case active = "GOAL_STATUS_ACTIVE"
    case paused = "GOAL_STATUS_PAUSED"
    case met = "GOAL_STATUS_MET"
    case impossible = "GOAL_STATUS_IMPOSSIBLE"
    case unverified = "GOAL_STATUS_UNVERIFIED"

    var displayName: String {
        switch self {
        case .unspecified: return ""
        case .active: return "评估中"
        case .paused: return "已暂停"
        case .met: return "已达成"
        case .impossible: return "无法完成"
        case .unverified: return "未验证"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .active
            case 2: self = .paused
            case 3: self = .met
            case 4: self = .impossible
            case 5: self = .unverified
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct GoalReviewEntryDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { "\(runId)-\(createdAtUnixMs)-\(blockCount)" }
    var runId: String = ""
    var outcome: GoalStatusDTO = .unspecified
    var reason: String = ""
    var blockCount: Int32 = 0
    var createdAtUnixMs: Int64 = 0

    enum CodingKeys: String, CodingKey { case runId, outcome, reason, blockCount, createdAtUnixMs }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        outcome = (try? c.decodeIfPresent(GoalStatusDTO.self, forKey: .outcome)) ?? .unspecified
        reason = (try? c.decodeIfPresent(String.self, forKey: .reason)) ?? ""
        blockCount = (try? c.decodeIfPresent(Int32.self, forKey: .blockCount)) ?? 0
        createdAtUnixMs = ProtoNum.decodeInt64(c, forKey: .createdAtUnixMs)
    }
}

enum ActivityCategoryDTO: String, Codable, CaseIterable, Equatable, Identifiable, Sendable {
    case unspecified = "ACTIVITY_CATEGORY_UNSPECIFIED"
    case hook = "ACTIVITY_CATEGORY_HOOK"
    case compaction = "ACTIVITY_CATEGORY_COMPACTION"
    case background = "ACTIVITY_CATEGORY_BACKGROUND"
    case memory = "ACTIVITY_CATEGORY_MEMORY"
    case subagent = "ACTIVITY_CATEGORY_SUBAGENT"
    case goal = "ACTIVITY_CATEGORY_GOAL"
    case title = "ACTIVITY_CATEGORY_TITLE"
    case mcp = "ACTIVITY_CATEGORY_MCP"
    case session = "ACTIVITY_CATEGORY_SESSION"
    case workflow = "ACTIVITY_CATEGORY_WORKFLOW"
    case team = "ACTIVITY_CATEGORY_TEAM"

    var id: String { rawValue }
    var displayName: String {
        switch self {
        case .hook: return "钩子"
        case .compaction: return "压缩"
        case .background: return "后台"
        case .memory: return "记忆"
        case .subagent: return "委派"
        case .goal: return "目标"
        case .title: return "标题"
        case .mcp: return "MCP"
        case .session: return "会话"
        case .workflow: return "工作流"
        case .team: return "队友"
        case .unspecified: return "其他"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            let table: [Int: Self] = [
                1: .hook, 2: .compaction, 3: .background, 4: .memory, 5: .subagent,
                6: .goal, 7: .title, 8: .mcp, 9: .session, 10: .workflow, 11: .team,
            ]
            self = table[n] ?? .unspecified
            return
        }
        self = .unspecified
    }
}

struct ActivityEntryDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = UUID().uuidString
    var sessionId: String = ""
    var runId: String = ""
    var category: ActivityCategoryDTO = .unspecified
    var source: String = ""
    var summary: String = ""
    var detail: String = ""
    var createdAtUnixMs: Int64 = 0

    var createdDate: Date { Date(timeIntervalSince1970: Double(createdAtUnixMs) / 1000.0) }

    enum CodingKeys: String, CodingKey {
        case id, sessionId, runId, category, source, summary, detail, createdAtUnixMs
    }
    init(
        id: String = UUID().uuidString,
        sessionId: String = "",
        runId: String = "",
        category: ActivityCategoryDTO = .unspecified,
        source: String = "",
        summary: String = "",
        detail: String = "",
        createdAtUnixMs: Int64 = 0
    ) {
        self.id = id
        self.sessionId = sessionId
        self.runId = runId
        self.category = category
        self.source = source
        self.summary = summary
        self.detail = detail
        self.createdAtUnixMs = createdAtUnixMs
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        category = (try? c.decodeIfPresent(ActivityCategoryDTO.self, forKey: .category)) ?? .unspecified
        source = (try? c.decodeIfPresent(String.self, forKey: .source)) ?? ""
        summary = (try? c.decodeIfPresent(String.self, forKey: .summary)) ?? ""
        detail = (try? c.decodeIfPresent(String.self, forKey: .detail)) ?? ""
        createdAtUnixMs = ProtoNum.decodeInt64(c, forKey: .createdAtUnixMs)
    }
}

struct FileChangeDiffDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { "\(path)-\(timestampUnixMs)-\(toolName)" }
    var path: String = ""
    var unifiedDiff: String = ""
    var changeKind: String = ""
    var toolName: String = ""
    var timestampUnixMs: Int64 = 0
    var sessionId: String = ""
    var agentName: String = ""
    var anchorMessageCount: Int32?
    var addedLines: Int32 = 0
    var removedLines: Int32 = 0
    var isBinary: Bool = false
    var checkpointId: String = ""

    enum CodingKeys: String, CodingKey {
        case path, unifiedDiff, changeKind, toolName, timestampUnixMs
        case sessionId, agentName, anchorMessageCount, addedLines, removedLines, isBinary, checkpointId
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        path = (try? c.decodeIfPresent(String.self, forKey: .path)) ?? ""
        unifiedDiff = (try? c.decodeIfPresent(String.self, forKey: .unifiedDiff)) ?? ""
        changeKind = (try? c.decodeIfPresent(String.self, forKey: .changeKind)) ?? ""
        toolName = (try? c.decodeIfPresent(String.self, forKey: .toolName)) ?? ""
        timestampUnixMs = ProtoNum.decodeInt64(c, forKey: .timestampUnixMs)
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        agentName = (try? c.decodeIfPresent(String.self, forKey: .agentName)) ?? ""
        anchorMessageCount = try? c.decodeIfPresent(Int32.self, forKey: .anchorMessageCount)
        addedLines = (try? c.decodeIfPresent(Int32.self, forKey: .addedLines)) ?? 0
        removedLines = (try? c.decodeIfPresent(Int32.self, forKey: .removedLines)) ?? 0
        isBinary = (try? c.decodeIfPresent(Bool.self, forKey: .isBinary)) ?? false
        checkpointId = (try? c.decodeIfPresent(String.self, forKey: .checkpointId)) ?? ""
    }
}

enum CheckpointKindDTO: String, Codable, Equatable, Sendable {
    case unspecified = "CHECKPOINT_KIND_UNSPECIFIED"
    case tool = "CHECKPOINT_KIND_TOOL"
    case manual = "CHECKPOINT_KIND_MANUAL"
    case autoBackup = "CHECKPOINT_KIND_AUTO_BACKUP"

    var label: String {
        switch self {
        case .tool: return "工具改动"
        case .manual: return "手动快照"
        case .autoBackup: return "回滚前备份"
        case .unspecified: return "检查点"
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .tool
            case 2: self = .manual
            case 3: self = .autoBackup
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct FileSnapshotDTO: Codable, Equatable, Sendable {
    var sha256: String = ""
    var sizeBytes: Int64 = 0
    var isExecutable: Bool = false

    enum CodingKeys: String, CodingKey { case sha256, sizeBytes, isExecutable, state }
    var state: String = ""
    init(sha256: String = "", sizeBytes: Int64 = 0, isExecutable: Bool = false) {
        self.sha256 = sha256
        self.sizeBytes = sizeBytes
        self.isExecutable = isExecutable
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sha256 = (try? c.decodeIfPresent(String.self, forKey: .sha256)) ?? ""
        state = (try? c.decodeIfPresent(String.self, forKey: .state)) ?? ""
        sizeBytes = ProtoNum.decodeInt64(c, forKey: .sizeBytes)
        isExecutable = (try? c.decodeIfPresent(Bool.self, forKey: .isExecutable)) ?? false
    }
}

struct CheckpointFileChangeDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { relativePath }
    var relativePath: String = ""
    var before: FileSnapshotDTO?
    var after: FileSnapshotDTO?
    var addedLines: Int32 = 0
    var removedLines: Int32 = 0
    var isBinary: Bool = false

    var changeKind: String {
        if before?.state == "SNAPSHOT_STATE_ABSENT" || (before == nil && after != nil) { return "created" }
        if after?.state == "SNAPSHOT_STATE_ABSENT" || (before != nil && after == nil) { return "deleted" }
        return "modified"
    }

    enum CodingKeys: String, CodingKey { case relativePath, before, after, addedLines, removedLines, isBinary }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        relativePath = (try? c.decodeIfPresent(String.self, forKey: .relativePath)) ?? ""
        before = try? c.decodeIfPresent(FileSnapshotDTO.self, forKey: .before)
        after = try? c.decodeIfPresent(FileSnapshotDTO.self, forKey: .after)
        addedLines = (try? c.decodeIfPresent(Int32.self, forKey: .addedLines)) ?? 0
        removedLines = (try? c.decodeIfPresent(Int32.self, forKey: .removedLines)) ?? 0
        isBinary = (try? c.decodeIfPresent(Bool.self, forKey: .isBinary)) ?? false
    }
}

struct CheckpointRecordDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var sessionId: String = ""
    var runId: String = ""
    var createdAtUnixMs: Int64 = 0
    var anchorMessageCount: Int32?
    var agentName: String = ""
    var toolName: String = ""
    var title: String = ""
    var kind: CheckpointKindDTO = .tool
    var changes: [CheckpointFileChangeDTO] = []
    var workspaceSnapshot: [String: FileSnapshotDTO] = [:]
    var skippedFilesCount: Int32 = 0
    var readOnly = false

    var totalAddedLines: Int32 { changes.reduce(0) { $0 + $1.addedLines } }
    var totalRemovedLines: Int32 { changes.reduce(0) { $0 + $1.removedLines } }
    var createdDate: Date { Date(timeIntervalSince1970: Double(createdAtUnixMs) / 1000.0) }

    enum CodingKeys: String, CodingKey {
        case id, sessionId, runId, createdAtUnixMs, anchorMessageCount
        case agentName, toolName, title, kind, changes, workspaceSnapshot, skippedFilesCount, readOnly
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? UUID().uuidString
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        createdAtUnixMs = ProtoNum.decodeInt64(c, forKey: .createdAtUnixMs)
        anchorMessageCount = try? c.decodeIfPresent(Int32.self, forKey: .anchorMessageCount)
        agentName = (try? c.decodeIfPresent(String.self, forKey: .agentName)) ?? ""
        toolName = (try? c.decodeIfPresent(String.self, forKey: .toolName)) ?? ""
        title = (try? c.decodeIfPresent(String.self, forKey: .title)) ?? ""
        kind = (try? c.decodeIfPresent(CheckpointKindDTO.self, forKey: .kind)) ?? .tool
        changes = (try? c.decodeIfPresent([CheckpointFileChangeDTO].self, forKey: .changes)) ?? []
        workspaceSnapshot = (try? c.decodeIfPresent([String: FileSnapshotDTO].self, forKey: .workspaceSnapshot)) ?? [:]
        readOnly = (try? c.decodeIfPresent(Bool.self, forKey: .readOnly)) ?? false
        skippedFilesCount = (try? c.decodeIfPresent(Int32.self, forKey: .skippedFilesCount)) ?? 0
    }
}

struct SessionFileChangeSummaryDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { relativePath }
    var relativePath: String = ""
    var changeKind: String = "modified"
    var baseline: FileSnapshotDTO?
    var current: FileSnapshotDTO?
    var addedLines: Int32 = 0
    var removedLines: Int32 = 0
    var touchCount: Int32 = 1
    var lastUpdatedAtUnixMs: Int64 = 0
    var isBinary: Bool = false

    enum CodingKeys: String, CodingKey {
        case relativePath, changeKind, baseline, current, addedLines, removedLines
        case touchCount, lastUpdatedAtUnixMs, isBinary
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        relativePath = (try? c.decodeIfPresent(String.self, forKey: .relativePath)) ?? ""
        changeKind = (try? c.decodeIfPresent(String.self, forKey: .changeKind)) ?? "modified"
        baseline = try? c.decodeIfPresent(FileSnapshotDTO.self, forKey: .baseline)
        current = try? c.decodeIfPresent(FileSnapshotDTO.self, forKey: .current)
        addedLines = (try? c.decodeIfPresent(Int32.self, forKey: .addedLines)) ?? 0
        removedLines = (try? c.decodeIfPresent(Int32.self, forKey: .removedLines)) ?? 0
        touchCount = (try? c.decodeIfPresent(Int32.self, forKey: .touchCount)) ?? 1
        lastUpdatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .lastUpdatedAtUnixMs)
        isBinary = (try? c.decodeIfPresent(Bool.self, forKey: .isBinary)) ?? false
    }
}

struct FileUnifiedDiffDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { "\(path):\(changeKind)" }
    var path: String = ""
    var oldPath: String = ""
    var changeKind: String = "modified"
    var isBinary: Bool = false
    var addedLines: Int32 = 0
    var removedLines: Int32 = 0
    var unifiedDiff: String = ""
    var truncated: Bool = false

    enum CodingKeys: String, CodingKey {
        case path, oldPath, changeKind, isBinary, addedLines, removedLines, unifiedDiff, truncated
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        path = (try? c.decodeIfPresent(String.self, forKey: .path)) ?? ""
        oldPath = (try? c.decodeIfPresent(String.self, forKey: .oldPath)) ?? ""
        changeKind = (try? c.decodeIfPresent(String.self, forKey: .changeKind)) ?? "modified"
        isBinary = (try? c.decodeIfPresent(Bool.self, forKey: .isBinary)) ?? false
        addedLines = (try? c.decodeIfPresent(Int32.self, forKey: .addedLines)) ?? 0
        removedLines = (try? c.decodeIfPresent(Int32.self, forKey: .removedLines)) ?? 0
        unifiedDiff = (try? c.decodeIfPresent(String.self, forKey: .unifiedDiff)) ?? ""
        truncated = (try? c.decodeIfPresent(Bool.self, forKey: .truncated)) ?? false
    }
}

enum GitDeliveryStateDTO: String, Codable, Equatable, Sendable {
    case unspecified = "GIT_DELIVERY_STATE_UNSPECIFIED"
    case notARepo = "GIT_DELIVERY_STATE_NOT_A_REPO"
    case clean = "GIT_DELIVERY_STATE_CLEAN"
    case uncommitted = "GIT_DELIVERY_STATE_UNCOMMITTED"
    case committedUnpushed = "GIT_DELIVERY_STATE_COMMITTED_UNPUSHED"
    case pushed = "GIT_DELIVERY_STATE_PUSHED"

    var badgeText: String {
        switch self {
        case .notARepo: return "未初始化"
        case .clean: return "工作树干净"
        case .uncommitted: return "未提交更改"
        case .committedUnpushed: return "已提交未推送"
        case .pushed: return "已推送"
        case .unspecified: return ""
        }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) { self = v; return }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .notARepo
            case 2: self = .clean
            case 3: self = .uncommitted
            case 4: self = .committedUnpushed
            case 5: self = .pushed
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct GitFileItemDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { "\(staged ? "S" : "U"):\(path)" }
    var path: String = ""
    var origPath: String = ""
    var statusCode: String = "M"
    var staged: Bool = false
    var addedLines: Int32 = 0
    var removedLines: Int32 = 0

    var badgeLabel: String {
        switch statusCode {
        case "?": return "未跟踪"
        case "A": return "新增"
        case "D": return "删除"
        case "R": return "重命名"
        default: return "修改"
        }
    }

    enum CodingKeys: String, CodingKey { case path, origPath, statusCode, staged, addedLines, removedLines }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        path = (try? c.decodeIfPresent(String.self, forKey: .path)) ?? ""
        origPath = (try? c.decodeIfPresent(String.self, forKey: .origPath)) ?? ""
        statusCode = (try? c.decodeIfPresent(String.self, forKey: .statusCode)) ?? "M"
        staged = (try? c.decodeIfPresent(Bool.self, forKey: .staged)) ?? false
        addedLines = (try? c.decodeIfPresent(Int32.self, forKey: .addedLines)) ?? 0
        removedLines = (try? c.decodeIfPresent(Int32.self, forKey: .removedLines)) ?? 0
    }
}

struct GitCommitItemDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { hash }
    var hash: String = ""
    var shortHash: String = ""
    var author: String = ""
    var relativeDate: String = ""
    var subject: String = ""
    var unpushed: Bool = false

    enum CodingKeys: String, CodingKey { case hash, shortHash, author, relativeDate, subject, unpushed }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        hash = (try? c.decodeIfPresent(String.self, forKey: .hash)) ?? ""
        shortHash = (try? c.decodeIfPresent(String.self, forKey: .shortHash)) ?? ""
        author = (try? c.decodeIfPresent(String.self, forKey: .author)) ?? ""
        relativeDate = (try? c.decodeIfPresent(String.self, forKey: .relativeDate)) ?? ""
        subject = (try? c.decodeIfPresent(String.self, forKey: .subject)) ?? ""
        unpushed = (try? c.decodeIfPresent(Bool.self, forKey: .unpushed)) ?? false
    }
}

struct GitWorkspaceStatusDTO: Codable, Equatable, Sendable {
    var isRepo: Bool = false
    var branch: String = ""
    var upstream: String = ""
    var headSha: String = ""
    var baseSha: String = ""
    var ahead: Int32 = 0
    var behind: Int32 = 0
    var deliveryState: GitDeliveryStateDTO = .unspecified
    var hasUncommittedChanges: Bool = false
    var lastPushError: String = ""
    var staged: [GitFileItemDTO] = []
    var unstaged: [GitFileItemDTO] = []
    var recentCommits: [GitCommitItemDTO] = []

    enum CodingKeys: String, CodingKey {
        case isRepo, branch, upstream, headSha, baseSha, ahead, behind
        case deliveryState, hasUncommittedChanges, lastPushError, staged, unstaged, recentCommits
    }
    init() {}
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        isRepo = (try? c.decodeIfPresent(Bool.self, forKey: .isRepo)) ?? false
        branch = (try? c.decodeIfPresent(String.self, forKey: .branch)) ?? ""
        upstream = (try? c.decodeIfPresent(String.self, forKey: .upstream)) ?? ""
        headSha = (try? c.decodeIfPresent(String.self, forKey: .headSha)) ?? ""
        baseSha = (try? c.decodeIfPresent(String.self, forKey: .baseSha)) ?? ""
        ahead = (try? c.decodeIfPresent(Int32.self, forKey: .ahead)) ?? 0
        behind = (try? c.decodeIfPresent(Int32.self, forKey: .behind)) ?? 0
        deliveryState = (try? c.decodeIfPresent(GitDeliveryStateDTO.self, forKey: .deliveryState)) ?? .unspecified
        hasUncommittedChanges = (try? c.decodeIfPresent(Bool.self, forKey: .hasUncommittedChanges)) ?? false
        lastPushError = (try? c.decodeIfPresent(String.self, forKey: .lastPushError)) ?? ""
        staged = (try? c.decodeIfPresent([GitFileItemDTO].self, forKey: .staged)) ?? []
        unstaged = (try? c.decodeIfPresent([GitFileItemDTO].self, forKey: .unstaged)) ?? []
        recentCommits = (try? c.decodeIfPresent([GitCommitItemDTO].self, forKey: .recentCommits)) ?? []
    }
}

struct ListCheckpointsResponseDTO: Decodable, Sendable {
    var checkpoints: [CheckpointRecordDTO] = []
    var sessionChanges: [SessionFileChangeSummaryDTO] = []
    var maxTrackedFileBytes: Int64 = 2_097_152
    var maxWorkspaceScanFiles: Int32 = 2500
    var excludedDirectories: [String] = []

    enum CodingKeys: String, CodingKey {
        case checkpoints, sessionChanges, maxTrackedFileBytes, maxWorkspaceScanFiles, excludedDirectories
    }
    init() {}
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        checkpoints = (try? c.decodeIfPresent([CheckpointRecordDTO].self, forKey: .checkpoints)) ?? []
        sessionChanges = (try? c.decodeIfPresent([SessionFileChangeSummaryDTO].self, forKey: .sessionChanges)) ?? []
        maxTrackedFileBytes = ProtoNum.decodeInt64(c, forKey: .maxTrackedFileBytes)
        maxWorkspaceScanFiles = (try? c.decodeIfPresent(Int32.self, forKey: .maxWorkspaceScanFiles)) ?? 2500
        excludedDirectories = (try? c.decodeIfPresent([String].self, forKey: .excludedDirectories)) ?? []
    }
}

struct RestoreCheckpointResponseDTO: Decodable, Sendable {
    var restoredFiles: [String] = []
    var deletedFiles: [String] = []
    var backupCheckpointId: String = ""
    var messagesRewound: Bool = false
    var messageCount: Int32 = 0

    enum CodingKeys: String, CodingKey {
        case restoredFiles, deletedFiles, backupCheckpointId, messagesRewound, messageCount
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        restoredFiles = (try? c.decodeIfPresent([String].self, forKey: .restoredFiles)) ?? []
        deletedFiles = (try? c.decodeIfPresent([String].self, forKey: .deletedFiles)) ?? []
        backupCheckpointId = (try? c.decodeIfPresent(String.self, forKey: .backupCheckpointId)) ?? ""
        messagesRewound = (try? c.decodeIfPresent(Bool.self, forKey: .messagesRewound)) ?? false
        messageCount = (try? c.decodeIfPresent(Int32.self, forKey: .messageCount)) ?? 0
    }
}

struct RevertSessionFilesResponseDTO: Decodable, Sendable {
    var restoredFiles: [String] = []
    var deletedFiles: [String] = []
    var backupCheckpointId: String = ""

    enum CodingKeys: String, CodingKey { case restoredFiles, deletedFiles, backupCheckpointId }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        restoredFiles = (try? c.decodeIfPresent([String].self, forKey: .restoredFiles)) ?? []
        deletedFiles = (try? c.decodeIfPresent([String].self, forKey: .deletedFiles)) ?? []
        backupCheckpointId = (try? c.decodeIfPresent(String.self, forKey: .backupCheckpointId)) ?? ""
    }
}

enum GitActionKindDTO: String, Encodable, Sendable {
    case status = "GIT_ACTION_KIND_STATUS"
    case initRepo = "GIT_ACTION_KIND_INIT"
    case stage = "GIT_ACTION_KIND_STAGE"
    case unstage = "GIT_ACTION_KIND_UNSTAGE"
    case discard = "GIT_ACTION_KIND_DISCARD"
    case commit = "GIT_ACTION_KIND_COMMIT"
    case diff = "GIT_ACTION_KIND_DIFF"
    case commitDiff = "GIT_ACTION_KIND_COMMIT_DIFF"
    case pull = "GIT_ACTION_KIND_PULL"
    case push = "GIT_ACTION_KIND_PUSH"
}

struct RunGitActionResponseDTO: Decodable, Sendable {
    var status: GitWorkspaceStatusDTO?
    var message: String = ""
    var backupCheckpointId: String = ""
    var diffs: [FileUnifiedDiffDTO] = []
    var commitHash: String = ""

    enum CodingKeys: String, CodingKey { case status, message, backupCheckpointId, diffs, commitHash }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        status = try? c.decodeIfPresent(GitWorkspaceStatusDTO.self, forKey: .status)
        message = (try? c.decodeIfPresent(String.self, forKey: .message)) ?? ""
        backupCheckpointId = (try? c.decodeIfPresent(String.self, forKey: .backupCheckpointId)) ?? ""
        diffs = (try? c.decodeIfPresent([FileUnifiedDiffDTO].self, forKey: .diffs)) ?? []
        commitHash = (try? c.decodeIfPresent(String.self, forKey: .commitHash)) ?? ""
    }
}

struct MemoryItemDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { slug }
    var slug: String = ""
    var name: String = ""
    var memoryType: String = "project"
    var description: String = ""
    var body: String = ""
    var version: UInt64 = 1

    enum CodingKeys: String, CodingKey { case slug, name, memoryType, description, body, version }
    init(slug: String, name: String, memoryType: String = "project", description: String = "", body: String) {
        self.slug = slug
        self.name = name
        self.memoryType = memoryType
        self.description = description
        self.body = body
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        slug = (try? c.decodeIfPresent(String.self, forKey: .slug)) ?? UUID().uuidString
        name = (try? c.decodeIfPresent(String.self, forKey: .name)) ?? slug
        memoryType = (try? c.decodeIfPresent(String.self, forKey: .memoryType)) ?? "project"
        description = (try? c.decodeIfPresent(String.self, forKey: .description)) ?? ""
        body = (try? c.decodeIfPresent(String.self, forKey: .body)) ?? ""
        version = ProtoNum.decodeUInt64(c, forKey: .version)
    }
}

struct SkillFileDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { relPath }
    var relPath: String = ""
    var content: Data = Data()
    var executable: Bool = false

    enum CodingKeys: String, CodingKey {
        case relPath, content, executable
    }

    init(relPath: String = "", content: Data = Data(), executable: Bool = false) {
        self.relPath = relPath
        self.content = content
        self.executable = executable
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        relPath = try c.decodeIfPresent(String.self, forKey: .relPath) ?? ""
        content = try c.decodeIfPresent(Data.self, forKey: .content) ?? Data()
        executable = try c.decodeIfPresent(Bool.self, forKey: .executable) ?? false
    }
}

struct SkillBundleDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var scope: String = "global"
    var name: String = ""
    var description: String = ""
    var skillMd: String = ""
    var bundledFiles: [SkillFileDTO] = []
}

// ProtoJSON omits empty strings and empty repeated fields.
extension SkillBundleDTO {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        scope = try c.decodeIfPresent(String.self, forKey: .scope) ?? "global"
        name = try c.decode(String.self, forKey: .name)
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        skillMd = try c.decodeIfPresent(String.self, forKey: .skillMd) ?? ""
        bundledFiles = try c.decodeIfPresent([SkillFileDTO].self, forKey: .bundledFiles) ?? []
    }
}

struct StdioMcpDTO: Codable, Equatable, Sendable {
    var command: String = ""
    var args: [String]? = []
    var env: [String: String]? = [:]
    var secretEnvKeys: [String]? = nil
}

struct HttpMcpDTO: Codable, Equatable, Sendable {
    var url: String = ""
    var headers: [String: String]? = [:]
    var secretHeaderKeys: [String]? = nil
}

struct McpServerSpecDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var name: String = ""
    var stdio: StdioMcpDTO?
    var http: HttpMcpDTO?
    var enabledByDefault: Bool?
}

struct SandboxPolicyDTO: Codable, Equatable, Sendable {
    var enabled: Bool?
    var allowNetwork: Bool?
    var extraWritablePaths: [String]?
    var protectedWritePaths: [String]?
}

struct SandboxCapabilitiesDTO: Codable, Equatable, Sendable {
    var backend: String = ""
    var filesystemIsolation: Bool = false
    var networkIsolation: Bool = false
    var inContainer: Bool = false
    var detail: String = ""
    var landlockAbi: Int32 = 0
    var bwrapAvailable: Bool = false

    enum CodingKeys: String, CodingKey {
        case backend, filesystemIsolation, networkIsolation, inContainer, detail, landlockAbi, bwrapAvailable
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        backend = (try? c.decodeIfPresent(String.self, forKey: .backend)) ?? ""
        filesystemIsolation = (try? c.decodeIfPresent(Bool.self, forKey: .filesystemIsolation)) ?? false
        networkIsolation = (try? c.decodeIfPresent(Bool.self, forKey: .networkIsolation)) ?? false
        inContainer = (try? c.decodeIfPresent(Bool.self, forKey: .inContainer)) ?? false
        detail = (try? c.decodeIfPresent(String.self, forKey: .detail)) ?? ""
        landlockAbi = (try? c.decodeIfPresent(Int32.self, forKey: .landlockAbi)) ?? 0
        bwrapAvailable = (try? c.decodeIfPresent(Bool.self, forKey: .bwrapAvailable)) ?? false
    }

    var backendDisplayName: String {
        switch backend {
        case "seatbelt": "macOS Seatbelt"
        case "bwrap": "Linux bwrap"
        case "landlock": landlockAbi > 0 ? "Linux Landlock v\(landlockAbi)" : "Linux Landlock"
        case "container_passthrough": "容器直通"
        case "outer_seatbelt": "外层 Seatbelt"
        case "none", "": "无隔离后端"
        default: backend
        }
    }
}

struct SandboxStatusDTO: Codable, Equatable, Sendable {
    var backend: String = ""
    var enabled: Bool = false
    var filesystemRestricted: Bool = false
    var networkRestricted: Bool = false
    var inContainer: Bool = false
    var detail: String = ""

    enum CodingKeys: String, CodingKey {
        case backend, enabled, filesystemRestricted, networkRestricted, inContainer, detail
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        backend = (try? c.decodeIfPresent(String.self, forKey: .backend)) ?? ""
        enabled = (try? c.decodeIfPresent(Bool.self, forKey: .enabled)) ?? false
        filesystemRestricted = (try? c.decodeIfPresent(Bool.self, forKey: .filesystemRestricted)) ?? false
        networkRestricted = (try? c.decodeIfPresent(Bool.self, forKey: .networkRestricted)) ?? false
        inContainer = (try? c.decodeIfPresent(Bool.self, forKey: .inContainer)) ?? false
        detail = (try? c.decodeIfPresent(String.self, forKey: .detail)) ?? ""
    }

    var backendDisplayName: String {
        switch backend {
        case "seatbelt": "macOS Seatbelt"
        case "bwrap": "Linux Bubblewrap (bwrap)"
        case "landlock": "Linux Landlock"
        case "container_passthrough": "容器直通（外层未核验）"
        case "outer_seatbelt": "外层 macOS Seatbelt"
        case "none", "": "无可用隔离后端"
        default: backend
        }
    }
}

struct MemoryConsolidationStateDTO: Codable, Equatable, Sendable {
    var lastConsolidatedAtUnixMs: Int64 = 0
    var writesSinceLastConsolidation: UInt32 = 0
    var hasBackup: Bool = false
    var lastBackupAtUnixMs: Int64 = 0

    enum CodingKeys: String, CodingKey {
        case lastConsolidatedAtUnixMs, writesSinceLastConsolidation, hasBackup, lastBackupAtUnixMs
    }

    init(
        lastConsolidatedAtUnixMs: Int64 = 0,
        writesSinceLastConsolidation: UInt32 = 0,
        hasBackup: Bool = false,
        lastBackupAtUnixMs: Int64 = 0
    ) {
        self.lastConsolidatedAtUnixMs = lastConsolidatedAtUnixMs
        self.writesSinceLastConsolidation = writesSinceLastConsolidation
        self.hasBackup = hasBackup
        self.lastBackupAtUnixMs = lastBackupAtUnixMs
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        lastConsolidatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .lastConsolidatedAtUnixMs)
        writesSinceLastConsolidation = UInt32(ProtoNum.decodeUInt64(c, forKey: .writesSinceLastConsolidation))
        hasBackup = (try? c.decodeIfPresent(Bool.self, forKey: .hasBackup)) ?? false
        lastBackupAtUnixMs = ProtoNum.decodeInt64(c, forKey: .lastBackupAtUnixMs)
    }
}

struct MemoryPolicyDTO: Codable, Equatable, Sendable {
    var disabled: Bool?
    var autoExtractDisabled: Bool?
    var autoConsolidateDisabled: Bool?
    var consolidateThreshold: Int32?
    var consolidateMinNewWrites: Int32?
    var consolidateCooldownSec: Int32?
}

struct ExtractMemoriesResponseDTO: Decodable, Sendable {
    var added: [MemoryItemDTO]?
    var skipped: Int32?
    var note: String?
    var consolidationState: MemoryConsolidationStateDTO?
}

struct ConsolidateMemoriesResponseDTO: Decodable, Sendable {
    var beforeCount: Int32?
    var afterCount: Int32?
    var memories: [MemoryItemDTO]?
    var consolidationState: MemoryConsolidationStateDTO?
    var note: String?
}

struct RollbackMemoryConsolidationResponseDTO: Decodable, Sendable {
    var memories: [MemoryItemDTO]?
    var consolidationState: MemoryConsolidationStateDTO?
    var note: String?
}

struct ShellHookSpecDTO: Codable, Equatable, Sendable {
    var stage: String?
    var matcher: String?
    var command: String?
    var timeoutSec: Int32?
    var disabled: Bool?
    var name: String?

    static let validStages: [String] = [
        "HOOK_STAGE_USER_PROMPT_SUBMIT",
        "HOOK_STAGE_PRE_TOOL_USE",
        "HOOK_STAGE_POST_TOOL_USE",
        "HOOK_STAGE_STOP",
    ]

    static func stageDisplayName(_ stage: String?) -> String {
        switch stage {
        case "HOOK_STAGE_USER_PROMPT_SUBMIT": return "UserPromptSubmit"
        case "HOOK_STAGE_PRE_TOOL_USE": return "PreToolUse"
        case "HOOK_STAGE_POST_TOOL_USE": return "PostToolUse"
        case "HOOK_STAGE_STOP": return "Stop"
        default: return stage ?? "未选择"
        }
    }

    static func validate(_ spec: ShellHookSpecDTO) -> String? {
        guard let stage = spec.stage, validStages.contains(stage) else {
            return "请选择有效的钩子阶段"
        }
        let cmd = (spec.command ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if cmd.isEmpty {
            return "命令不能为空"
        }
        let matcher = (spec.matcher ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !matcher.isEmpty && matcher != "*" {
            do {
                _ = try NSRegularExpression(pattern: "^(?:\(matcher))$")
            } catch {
                return "工具匹配正则无效：\(error.localizedDescription)"
            }
        }
        return nil
    }
}

struct ToolFeaturePolicyDTO: Codable, Equatable, Sendable {
    var browserEnabled: Bool?
    var teamToolsEnabled: Bool?
    var taskGraphToolsEnabled: Bool?
    var scheduleToolsEnabled: Bool?
    var workflowToolsEnabled: Bool?
    var mcpEnabled: Bool?
    var subagentEnabled: Bool?
}

struct BrowserCapabilitiesDTO: Codable, Equatable, Sendable {
    var available: Bool = false
    var executableName: String = ""
    var detail: String = ""

    enum CodingKeys: String, CodingKey { case available, executableName, detail }
    init() {}
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        available = (try? c.decodeIfPresent(Bool.self, forKey: .available)) ?? false
        executableName = (try? c.decodeIfPresent(String.self, forKey: .executableName)) ?? ""
        detail = (try? c.decodeIfPresent(String.self, forKey: .detail)) ?? ""
    }
}

enum BrowserControllerDTO: String, Codable, Equatable, Sendable {
    case unspecified = "BROWSER_CONTROLLER_UNSPECIFIED"
    case ai = "BROWSER_CONTROLLER_AI"
    case user = "BROWSER_CONTROLLER_USER"

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let raw = try? c.decode(String.self), let parsed = BrowserControllerDTO(rawValue: raw) {
            self = parsed
            return
        }
        if let num = try? c.decode(Int.self) {
            switch num {
            case 1: self = .ai
            case 2: self = .user
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct BrowserPageStateDTO: Codable, Equatable, Sendable {
    var sessionId: String = ""
    var workerId: String = ""
    var active: Bool = false
    var url: String = ""
    var title: String = ""
    var controller: BrowserControllerDTO = .ai
    var handoffReason: String = ""
    var loginPage: Bool = false
    var paymentPromptPending: Bool = false
    var canGoBack: Bool = false
    var canGoForward: Bool = false
    var viewportWidth: Double = 1280
    var viewportHeight: Double = 860
    var updatedAtUnixMs: Int64 = 0
    var errorMessage: String = ""
    var pointerX: Double?
    var pointerY: Double?
    var pointerKind: String?
    var pointerActor: String?
    var pointerSeq: UInt64?

    enum CodingKeys: String, CodingKey {
        case sessionId, workerId, active, url, title, controller, handoffReason
        case loginPage, paymentPromptPending, canGoBack, canGoForward
        case viewportWidth, viewportHeight, updatedAtUnixMs, errorMessage
        case pointerX, pointerY, pointerKind, pointerActor, pointerSeq
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        workerId = (try? c.decodeIfPresent(String.self, forKey: .workerId)) ?? ""
        active = (try? c.decodeIfPresent(Bool.self, forKey: .active)) ?? false
        url = (try? c.decodeIfPresent(String.self, forKey: .url)) ?? ""
        title = (try? c.decodeIfPresent(String.self, forKey: .title)) ?? ""
        controller = (try? c.decodeIfPresent(BrowserControllerDTO.self, forKey: .controller)) ?? .ai
        handoffReason = (try? c.decodeIfPresent(String.self, forKey: .handoffReason)) ?? ""
        loginPage = (try? c.decodeIfPresent(Bool.self, forKey: .loginPage)) ?? false
        paymentPromptPending = (try? c.decodeIfPresent(Bool.self, forKey: .paymentPromptPending)) ?? false
        canGoBack = (try? c.decodeIfPresent(Bool.self, forKey: .canGoBack)) ?? false
        canGoForward = (try? c.decodeIfPresent(Bool.self, forKey: .canGoForward)) ?? false
        viewportWidth = (try? c.decodeIfPresent(Double.self, forKey: .viewportWidth)) ?? 1280
        viewportHeight = (try? c.decodeIfPresent(Double.self, forKey: .viewportHeight)) ?? 860
        updatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .updatedAtUnixMs)
        errorMessage = (try? c.decodeIfPresent(String.self, forKey: .errorMessage)) ?? ""
        pointerX = try? c.decodeIfPresent(Double.self, forKey: .pointerX)
        pointerY = try? c.decodeIfPresent(Double.self, forKey: .pointerY)
        pointerKind = try? c.decodeIfPresent(String.self, forKey: .pointerKind)
        pointerActor = try? c.decodeIfPresent(String.self, forKey: .pointerActor)
        let pSeq = ProtoNum.decodeUInt64(c, forKey: .pointerSeq)
        pointerSeq = pSeq > 0 ? pSeq : nil
    }
}

enum BrowserInputKindDTO: String, Codable, Equatable, Sendable {
    case unspecified = "BROWSER_INPUT_KIND_UNSPECIFIED"
    case mousePressed = "BROWSER_INPUT_KIND_MOUSE_PRESSED"
    case mouseReleased = "BROWSER_INPUT_KIND_MOUSE_RELEASED"
    case mouseMoved = "BROWSER_INPUT_KIND_MOUSE_MOVED"
    case mouseWheel = "BROWSER_INPUT_KIND_MOUSE_WHEEL"
    case key = "BROWSER_INPUT_KIND_KEY"
    case insertText = "BROWSER_INPUT_KIND_INSERT_TEXT"
    case editCommand = "BROWSER_INPUT_KIND_EDIT_COMMAND"
    case navigate = "BROWSER_INPUT_KIND_NAVIGATE"
    case back = "BROWSER_INPUT_KIND_BACK"
    case forward = "BROWSER_INPUT_KIND_FORWARD"
    case reload = "BROWSER_INPUT_KIND_RELOAD"
    case close = "BROWSER_INPUT_KIND_CLOSE"
}

struct BrowserInputEventDTO: Codable, Equatable, Sendable {
    var kind: BrowserInputKindDTO
    var x: Double?
    var y: Double?
    var button: String?
    var clickCount: Int32?
    var modifiers: Int32?
    var deltaX: Double?
    var deltaY: Double?
    var key: String?
    var text: String?
    var command: String?
}

struct BrowserStreamEventDTO: Codable, Equatable, Sendable {
    var sessionId: String = ""
    var state: BrowserPageStateDTO?
    var jpegFrame: Data?
    var frameWidth: Double = 0
    var frameHeight: Double = 0
    var frameSeq: UInt64 = 0
    var timestampUnixMs: Int64 = 0
    /// Non-nil for QUIC direct delta-encoded frames (type 4); omitted from Relay JSON Codable.
    var framePatch: BrowserFramePatchDTO?

    enum CodingKeys: String, CodingKey {
        case sessionId, state, jpegFrame, frameWidth, frameHeight, frameSeq, timestampUnixMs
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        state = try? c.decodeIfPresent(BrowserPageStateDTO.self, forKey: .state)
        if let b64 = try? c.decodeIfPresent(String.self, forKey: .jpegFrame), !b64.isEmpty {
            jpegFrame = Data(base64Encoded: b64)
        }
        frameWidth = (try? c.decodeIfPresent(Double.self, forKey: .frameWidth)) ?? 0
        frameHeight = (try? c.decodeIfPresent(Double.self, forKey: .frameHeight)) ?? 0
        frameSeq = ProtoNum.decodeUInt64(c, forKey: .frameSeq)
        timestampUnixMs = ProtoNum.decodeInt64(c, forKey: .timestampUnixMs)
    }
}

struct ExecutionPolicyDTO: Codable, Equatable, Sendable {
    var permissionMode: PermissionModeDTO?
    var sandbox: SandboxPolicyDTO?
    var allowedCommandPrefixes: [String]?
    var deniedCommandPrefixes: [String]?
    var maxRounds: Int32?
    var interruptTimeoutSec: Int32?
    var maxArtifactBytes: String?
    var customSystemPrompt: String?
    var goalCondition: String?
    var goalBlockLimit: Int32?
    var goalPaused: Bool?
    var checkpointsEnabled: Bool?
    var hooks: [ShellHookSpecDTO]?
    var planMode: Bool?
    var limitTurns: Bool?
    var doomLoopProtection: Bool?
    var backgroundMaxTurns: Int32?
    var subagentMaxTurns: Int32?
    var subagentTimeoutSeconds: Int32?
    var customContextLimit: Bool?
    var contextCharLimit: Int32?
    var contextSoftCapTokens: Int32?
    var autoWake: Bool?
    var headlessBackground: Bool?
    var toolFeatures: ToolFeaturePolicyDTO?
    var memory: MemoryPolicyDTO?
    var hooksDisabled: Bool?
}

// MARK: - Catalog & Cluster DTOs

struct SystemInfoDTO: Codable, Equatable, Sendable {
    var apiVersion: String = ""
    var minCompatibleVersion: String = ""
    var mode: EndpointModeDTO = .unspecified
    var instanceId: String = ""
    var os: String = ""
    var arch: String = ""
    var defaultWorkspacePath: String = ""
    var onlineWorkers: Int32 = 0
    var buildVersion: String = ""
    var buildCommit: String = ""

    enum CodingKeys: String, CodingKey {
        case apiVersion, minCompatibleVersion, mode, instanceId, os, arch, defaultWorkspacePath, onlineWorkers, buildVersion, buildCommit
    }
    init() {}
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        apiVersion = (try? c.decodeIfPresent(String.self, forKey: .apiVersion)) ?? ""
        minCompatibleVersion = (try? c.decodeIfPresent(String.self, forKey: .minCompatibleVersion)) ?? ""
        mode = (try? c.decodeIfPresent(EndpointModeDTO.self, forKey: .mode)) ?? .unspecified
        instanceId = (try? c.decodeIfPresent(String.self, forKey: .instanceId)) ?? ""
        os = (try? c.decodeIfPresent(String.self, forKey: .os)) ?? ""
        arch = (try? c.decodeIfPresent(String.self, forKey: .arch)) ?? ""
        defaultWorkspacePath = (try? c.decodeIfPresent(String.self, forKey: .defaultWorkspacePath)) ?? ""
        onlineWorkers = (try? c.decodeIfPresent(Int32.self, forKey: .onlineWorkers)) ?? 0
        buildVersion = (try? c.decodeIfPresent(String.self, forKey: .buildVersion)) ?? ""
        buildCommit = (try? c.decodeIfPresent(String.self, forKey: .buildCommit)) ?? ""
    }
}

struct ProjectDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var name: String = ""
    var defaultRepoUrl: String = ""
    var defaultBranch: String = ""
    var gitUsername: String = ""
    var hasGitSecret: Bool = false
    var defaultModelProfileId: String = ""
    var defaultPolicy: ExecutionPolicyDTO?
    var defaultSkillIds: [String]?
    var defaultMcpIds: [String]?
    var useDefaultMcpIds: Bool?

    var mcpSelection: Set<String>? {
        get {
            guard useDefaultMcpIds == true || defaultMcpIds?.isEmpty == false else { return nil }
            return Set(defaultMcpIds ?? [])
        }
        set {
            useDefaultMcpIds = newValue != nil
            defaultMcpIds = newValue?.sorted() ?? []
        }
    }

    func enabledServers(_ servers: [McpServerSpecDTO]) -> [McpServerSpecDTO] {
        let selection = mcpSelection
        return servers.filter { selection?.contains($0.id) ?? ($0.enabledByDefault == true) }
    }

    enum CodingKeys: String, CodingKey {
        case id, name, defaultRepoUrl, defaultBranch, gitUsername, hasGitSecret, defaultModelProfileId, defaultPolicy
        case defaultSkillIds, defaultMcpIds, useDefaultMcpIds
    }
    init(id: String = "", name: String = "", defaultRepoUrl: String = "", defaultBranch: String = "main") {
        self.id = id
        self.name = name
        self.defaultRepoUrl = defaultRepoUrl
        self.defaultBranch = defaultBranch
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? ""
        name = (try? c.decodeIfPresent(String.self, forKey: .name)) ?? id
        defaultRepoUrl = (try? c.decodeIfPresent(String.self, forKey: .defaultRepoUrl)) ?? ""
        defaultBranch = (try? c.decodeIfPresent(String.self, forKey: .defaultBranch)) ?? ""
        gitUsername = (try? c.decodeIfPresent(String.self, forKey: .gitUsername)) ?? ""
        hasGitSecret = (try? c.decodeIfPresent(Bool.self, forKey: .hasGitSecret)) ?? false
        defaultModelProfileId = (try? c.decodeIfPresent(String.self, forKey: .defaultModelProfileId)) ?? ""
        defaultPolicy = try c.decodeIfPresent(ExecutionPolicyDTO.self, forKey: .defaultPolicy)
        defaultSkillIds = try c.decodeIfPresent([String].self, forKey: .defaultSkillIds)
        defaultMcpIds = try c.decodeIfPresent([String].self, forKey: .defaultMcpIds)
        useDefaultMcpIds = try c.decodeIfPresent(Bool.self, forKey: .useDefaultMcpIds)
    }
}

struct SessionSummaryDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var projectId: String = "default"
    var title: String = "新会话"
    var activeRunId: String = ""
    var lastRunStatus: RunStatusDTO = .unspecified
    var messageCount: Int32 = 0
    var warmWorkerId: String = ""
    var updatedAtUnixMs: Int64 = 0
    var lastPauseReason: PauseReasonDTO = .unspecified
    var lastPauseDetail: String = ""
    var lastGoalUnverifiedReason: String = ""
    var pendingInterruptCount: Int32 = 0
    var chatOnly: Bool = false
    var planMode: Bool = false
    var planPendingApproval: Bool = false
    var goalCondition: String = ""
    var goalStatus: GoalStatusDTO = .unspecified
    var goalPaused: Bool = false
    var manualTitle: Bool = false
    var autoTitled: Bool = false

    enum CodingKeys: String, CodingKey {
        case id, projectId, title, activeRunId, lastRunStatus, messageCount, warmWorkerId, updatedAtUnixMs
        case lastPauseReason, lastPauseDetail, lastGoalUnverifiedReason, pendingInterruptCount
        case chatOnly, planMode, planPendingApproval, goalCondition, goalStatus, goalPaused, manualTitle, autoTitled
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? ""
        projectId = (try? c.decodeIfPresent(String.self, forKey: .projectId)) ?? "default"
        title = (try? c.decodeIfPresent(String.self, forKey: .title)) ?? "新会话"
        activeRunId = (try? c.decodeIfPresent(String.self, forKey: .activeRunId)) ?? ""
        lastRunStatus = (try? c.decodeIfPresent(RunStatusDTO.self, forKey: .lastRunStatus)) ?? .unspecified
        messageCount = (try? c.decodeIfPresent(Int32.self, forKey: .messageCount)) ?? 0
        warmWorkerId = (try? c.decodeIfPresent(String.self, forKey: .warmWorkerId)) ?? ""
        updatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .updatedAtUnixMs)
        lastPauseReason = (try? c.decodeIfPresent(PauseReasonDTO.self, forKey: .lastPauseReason)) ?? .unspecified
        lastPauseDetail = (try? c.decodeIfPresent(String.self, forKey: .lastPauseDetail)) ?? ""
        lastGoalUnverifiedReason = (try? c.decodeIfPresent(String.self, forKey: .lastGoalUnverifiedReason)) ?? ""
        pendingInterruptCount = (try? c.decodeIfPresent(Int32.self, forKey: .pendingInterruptCount)) ?? 0
        chatOnly = (try? c.decodeIfPresent(Bool.self, forKey: .chatOnly)) ?? false
        planMode = (try? c.decodeIfPresent(Bool.self, forKey: .planMode)) ?? false
        planPendingApproval = (try? c.decodeIfPresent(Bool.self, forKey: .planPendingApproval)) ?? false
        goalCondition = (try? c.decodeIfPresent(String.self, forKey: .goalCondition)) ?? ""
        goalStatus = (try? c.decodeIfPresent(GoalStatusDTO.self, forKey: .goalStatus)) ?? .unspecified
        goalPaused = (try? c.decodeIfPresent(Bool.self, forKey: .goalPaused)) ?? false
        manualTitle = (try? c.decodeIfPresent(Bool.self, forKey: .manualTitle)) ?? false
        autoTitled = (try? c.decodeIfPresent(Bool.self, forKey: .autoTitled)) ?? false
    }
}

struct SessionDetailDTO: Codable, Equatable, Sendable {
    var summary: SessionSummaryDTO?
    var messages: [ChatMessageDTO] = []
    var todos: [TodoItemDTO] = []
    var latestDiffPatch: String = ""
    var usageRecords: [UsageRecordDTO] = []
    var fileChanges: [FileChangeDiffDTO] = []
    var pendingInterrupts: [InterruptRequestDTO] = []
    var mcpDiscovery: McpDiscoveryDTO?
    var sessionGrants: [SessionGrantDTO] = []
    var sandboxStatus: SandboxStatusDTO?
    var goalReviews: [String] = []
    var goalReviewEntries: [GoalReviewEntryDTO] = []
    var activityLogs: [ActivityEntryDTO] = []
    var checkpointCount: Int32 = 0
    var lastPushError: String = ""

    enum CodingKeys: String, CodingKey {
        case summary, messages, todos, latestDiffPatch, usageRecords, fileChanges
        case pendingInterrupts, mcpDiscovery, sessionGrants, sandboxStatus
        case checkpointCount, lastPushError, goalReviews, goalReviewEntries, activityLogs
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        summary = try? c.decodeIfPresent(SessionSummaryDTO.self, forKey: .summary)
        messages = (try? c.decodeIfPresent([ChatMessageDTO].self, forKey: .messages)) ?? []
        todos = (try? c.decodeIfPresent([TodoItemDTO].self, forKey: .todos)) ?? []
        latestDiffPatch = (try? c.decodeIfPresent(String.self, forKey: .latestDiffPatch)) ?? ""
        usageRecords = (try? c.decodeIfPresent([UsageRecordDTO].self, forKey: .usageRecords)) ?? []
        fileChanges = (try? c.decodeIfPresent([FileChangeDiffDTO].self, forKey: .fileChanges)) ?? []
        mcpDiscovery = try? c.decodeIfPresent(McpDiscoveryDTO.self, forKey: .mcpDiscovery)
        pendingInterrupts = (try? c.decodeIfPresent([InterruptRequestDTO].self, forKey: .pendingInterrupts)) ?? []
        sessionGrants = (try? c.decodeIfPresent([SessionGrantDTO].self, forKey: .sessionGrants)) ?? []
        sandboxStatus = try? c.decodeIfPresent(SandboxStatusDTO.self, forKey: .sandboxStatus)
        goalReviews = (try? c.decodeIfPresent([String].self, forKey: .goalReviews)) ?? []
        goalReviewEntries = (try? c.decodeIfPresent([GoalReviewEntryDTO].self, forKey: .goalReviewEntries)) ?? []
        activityLogs = (try? c.decodeIfPresent([ActivityEntryDTO].self, forKey: .activityLogs)) ?? []
        checkpointCount = (try? c.decodeIfPresent(Int32.self, forKey: .checkpointCount)) ?? 0
        lastPushError = (try? c.decodeIfPresent(String.self, forKey: .lastPushError)) ?? ""
    }
}

struct UpdateSessionRequestDTO: Encodable, Sendable {
    var sessionId: String
    var title: String?
    var manualTitle: Bool?
    var projectId: String?
    var chatOnly: Bool?
    var planMode: Bool?
    var goalCondition: String?
    var goalPaused: Bool?
    var goalStatus: GoalStatusDTO?
}

struct GenerateSessionTitleResponseDTO: Decodable, Sendable {
    var summary: SessionSummaryDTO?
    var generatedTitle: String = ""
    var updated: Bool = false
    var usageRecord: UsageRecordDTO?

    enum CodingKeys: String, CodingKey { case summary, generatedTitle, updated, usageRecord }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        summary = try? c.decodeIfPresent(SessionSummaryDTO.self, forKey: .summary)
        generatedTitle = (try? c.decodeIfPresent(String.self, forKey: .generatedTitle)) ?? ""
        updated = (try? c.decodeIfPresent(Bool.self, forKey: .updated)) ?? false
        usageRecord = try? c.decodeIfPresent(UsageRecordDTO.self, forKey: .usageRecord)
    }
}

struct ModelProfileDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var name: String = ""
    var kind: ProviderKindDTO = .openAICompatible
    var baseUrl: String = ""
    var model: String = ""
    var hasApiKey: Bool = false
    var maskedApiKey: String = ""
    var maxTokens: Int32 = 0
    var temperature: Double?
    var useMaxCompletionTokens: Bool = false
    var extraHeaders: [String: String]?
    var reasoningEffort: String?
    var providerLevel: String?
    var compactionProviderLevel: String?
    var stream: Bool = true
    var isDefault: Bool = false
    var oauthConnected: Bool = false
    var oauthEmail: String = ""
    var oauthPlanUsageEnabled: Bool = false
    var oauthExpiresAtUnixMs: Int64 = 0
    var oauthReauthRequired: Bool = false
    var compactionModel: String = ""
    var compactionReasoningEffort: String?
    var subagentLightModel: String = ""

    var isCredentialReady: Bool {
        kind == .chatGPT ? (oauthConnected && oauthPlanUsageEnabled) : hasApiKey
    }

    var credentialStatusHint: String? {
        if kind == .chatGPT {
            if oauthReauthRequired { return "需重新登录" }
            if !oauthConnected { return "未登录" }
            if !oauthPlanUsageEnabled { return "未授权套餐" }
            return nil
        }
        return hasApiKey ? nil : "未设密钥"
    }

    enum CodingKeys: String, CodingKey {
        case id, name, kind, baseUrl, model, hasApiKey, maskedApiKey, maxTokens, stream, isDefault
        case temperature, useMaxCompletionTokens, extraHeaders, reasoningEffort
        case oauthConnected, oauthEmail, oauthPlanUsageEnabled, oauthExpiresAtUnixMs, oauthReauthRequired
        case compactionModel, compactionReasoningEffort, subagentLightModel
        case providerLevel = "reasoningLevel"
        case compactionProviderLevel = "compactionReasoningLevel"
    }
    init(
        id: String = "",
        name: String = "",
        kind: ProviderKindDTO = .openAICompatible,
        baseUrl: String = "https://api.deepseek.com/v1",
        model: String = "deepseek-chat",
        stream: Bool = true,
        isDefault: Bool = false
    ) {
        self.id = id
        self.name = name
        self.kind = kind
        self.baseUrl = baseUrl
        self.model = model
        self.stream = stream
        self.isDefault = isDefault
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(String.self, forKey: .id)) ?? ""
        name = (try? c.decodeIfPresent(String.self, forKey: .name)) ?? id
        kind = (try? c.decodeIfPresent(ProviderKindDTO.self, forKey: .kind)) ?? .openAICompatible
        baseUrl = (try? c.decodeIfPresent(String.self, forKey: .baseUrl)) ?? ""
        model = (try? c.decodeIfPresent(String.self, forKey: .model)) ?? ""
        hasApiKey = (try? c.decodeIfPresent(Bool.self, forKey: .hasApiKey)) ?? false
        maskedApiKey = (try? c.decodeIfPresent(String.self, forKey: .maskedApiKey)) ?? ""
        maxTokens = (try? c.decodeIfPresent(Int32.self, forKey: .maxTokens)) ?? 0
        temperature = try c.decodeIfPresent(Double.self, forKey: .temperature)
        useMaxCompletionTokens = try c.decodeIfPresent(Bool.self, forKey: .useMaxCompletionTokens) ?? false
        extraHeaders = try c.decodeIfPresent([String: String].self, forKey: .extraHeaders)
        reasoningEffort = try? c.decodeIfPresent(String.self, forKey: .reasoningEffort)
        // Non-optional proto3 booleans are omitted when false.
        stream = try c.decodeIfPresent(Bool.self, forKey: .stream) ?? false
        isDefault = (try? c.decodeIfPresent(Bool.self, forKey: .isDefault)) ?? false
        oauthConnected = (try? c.decodeIfPresent(Bool.self, forKey: .oauthConnected)) ?? false
        oauthEmail = (try? c.decodeIfPresent(String.self, forKey: .oauthEmail)) ?? ""
        oauthPlanUsageEnabled = (try? c.decodeIfPresent(Bool.self, forKey: .oauthPlanUsageEnabled)) ?? false
        if let s = try? c.decodeIfPresent(String.self, forKey: .oauthExpiresAtUnixMs), let v = Int64(s) {
            oauthExpiresAtUnixMs = v
        } else {
            oauthExpiresAtUnixMs = (try? c.decodeIfPresent(Int64.self, forKey: .oauthExpiresAtUnixMs)) ?? 0
        }
        oauthReauthRequired = (try? c.decodeIfPresent(Bool.self, forKey: .oauthReauthRequired)) ?? false
        compactionModel = (try? c.decodeIfPresent(String.self, forKey: .compactionModel)) ?? ""
        subagentLightModel = (try? c.decodeIfPresent(String.self, forKey: .subagentLightModel)) ?? ""
        providerLevel = try? c.decodeIfPresent(String.self, forKey: .providerLevel)
        compactionProviderLevel = try? c.decodeIfPresent(String.self, forKey: .compactionProviderLevel)
        compactionReasoningEffort = try? c.decodeIfPresent(String.self, forKey: .compactionReasoningEffort)
    }
}

enum UpdatePhaseDTO: String, Codable, Equatable, Sendable {
    case unspecified = "UPDATE_PHASE_UNSPECIFIED"
    case idle = "UPDATE_PHASE_IDLE"
    case checking = "UPDATE_PHASE_CHECKING"
    case available = "UPDATE_PHASE_AVAILABLE"
    case downloading = "UPDATE_PHASE_DOWNLOADING"
    case updating = "UPDATE_PHASE_UPDATING"
    case completed = "UPDATE_PHASE_COMPLETED"
    case failed = "UPDATE_PHASE_FAILED"

    var isActive: Bool {
        self == .downloading || self == .updating || self == .checking
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self), let v = Self(rawValue: s) {
            self = v
            return
        }
        if let n = try? c.decode(Int.self) {
            switch n {
            case 1: self = .idle
            case 2: self = .checking
            case 3: self = .available
            case 4: self = .downloading
            case 5: self = .updating
            case 6: self = .completed
            case 7: self = .failed
            default: self = .unspecified
            }
            return
        }
        self = .unspecified
    }
}

struct UpdateStatusDTO: Codable, Equatable, Sendable {
    var phase: UpdatePhaseDTO = .idle
    var currentVersion: String = ""
    var targetVersion: String = ""
    var latestVersion: String = ""
    var platform: String = ""
    var downloadedBytes: Int64 = 0
    var totalBytes: Int64 = 0
    var progressPercent: Double = 0
    var message: String = ""
    var error: String = ""
    var updatedAtUnixMs: Int64 = 0
    var commit: String = ""

    enum CodingKeys: String, CodingKey {
        case phase, currentVersion, targetVersion, latestVersion, platform
        case downloadedBytes, totalBytes, progressPercent, message, error
        case updatedAtUnixMs, commit
    }

    init(
        phase: UpdatePhaseDTO = .idle,
        currentVersion: String = "",
        targetVersion: String = "",
        latestVersion: String = "",
        platform: String = "",
        downloadedBytes: Int64 = 0,
        totalBytes: Int64 = 0,
        progressPercent: Double = 0,
        message: String = "",
        error: String = "",
        updatedAtUnixMs: Int64 = 0,
        commit: String = ""
    ) {
        self.phase = phase
        self.currentVersion = currentVersion
        self.targetVersion = targetVersion
        self.latestVersion = latestVersion
        self.platform = platform
        self.downloadedBytes = downloadedBytes
        self.totalBytes = totalBytes
        self.progressPercent = progressPercent
        self.message = message
        self.error = error
        self.updatedAtUnixMs = updatedAtUnixMs
        self.commit = commit
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        phase = (try? c.decodeIfPresent(UpdatePhaseDTO.self, forKey: .phase)) ?? .idle
        currentVersion = (try? c.decodeIfPresent(String.self, forKey: .currentVersion)) ?? ""
        targetVersion = (try? c.decodeIfPresent(String.self, forKey: .targetVersion)) ?? ""
        latestVersion = (try? c.decodeIfPresent(String.self, forKey: .latestVersion)) ?? ""
        platform = (try? c.decodeIfPresent(String.self, forKey: .platform)) ?? ""
        downloadedBytes = ProtoNum.decodeInt64(c, forKey: .downloadedBytes)
        totalBytes = ProtoNum.decodeInt64(c, forKey: .totalBytes)
        progressPercent = (try? c.decodeIfPresent(Double.self, forKey: .progressPercent)) ?? 0
        message = (try? c.decodeIfPresent(String.self, forKey: .message)) ?? ""
        error = (try? c.decodeIfPresent(String.self, forKey: .error)) ?? ""
        updatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .updatedAtUnixMs)
        commit = (try? c.decodeIfPresent(String.self, forKey: .commit)) ?? ""
    }
}

struct WorkerUpdateEntryDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { workerId }
    var workerId: String = ""
    var hostname: String = ""
    var os: String = ""
    var arch: String = ""
    var platform: String = ""
    var online: Bool = false
    var currentVersion: String = ""
    var status: UpdateStatusDTO?

    enum CodingKeys: String, CodingKey {
        case workerId, hostname, os, arch, platform, online, currentVersion, status
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        workerId = (try? c.decodeIfPresent(String.self, forKey: .workerId)) ?? ""
        hostname = (try? c.decodeIfPresent(String.self, forKey: .hostname)) ?? ""
        os = (try? c.decodeIfPresent(String.self, forKey: .os)) ?? ""
        arch = (try? c.decodeIfPresent(String.self, forKey: .arch)) ?? ""
        platform = (try? c.decodeIfPresent(String.self, forKey: .platform)) ?? ""
        online = (try? c.decodeIfPresent(Bool.self, forKey: .online)) ?? false
        currentVersion = (try? c.decodeIfPresent(String.self, forKey: .currentVersion)) ?? ""
        status = try? c.decodeIfPresent(UpdateStatusDTO.self, forKey: .status)
    }
}

struct CheckWorkerUpdatesResponseDTO: Codable, Equatable, Sendable {
    var latestVersion: String = ""
    var latestCommit: String = ""
    var workers: [WorkerUpdateEntryDTO] = []

    enum CodingKeys: String, CodingKey {
        case latestVersion, latestCommit, workers
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        latestVersion = (try? c.decodeIfPresent(String.self, forKey: .latestVersion)) ?? ""
        latestCommit = (try? c.decodeIfPresent(String.self, forKey: .latestCommit)) ?? ""
        workers = (try? c.decodeIfPresent([WorkerUpdateEntryDTO].self, forKey: .workers)) ?? []
    }
}

struct WorkerNodeInfoDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { workerId }
    var workerId: String = ""
    var hostname: String = ""
    var os: String = ""
    var arch: String = ""
    var labels: [String: String] = [:]
    var maxConcurrency: Int32 = 0
    var activeRuns: Int32 = 0
    var online: Bool = true
    var version: String = ""
    var buildCommit: String = ""
    var updateStatus: UpdateStatusDTO?
    var sandboxCapabilities: SandboxCapabilitiesDTO?
    var browserCapabilities: BrowserCapabilitiesDTO?

    enum CodingKeys: String, CodingKey {
        case workerId, hostname, os, arch, labels, maxConcurrency, activeRuns, online, version, buildCommit, updateStatus, sandboxCapabilities, browserCapabilities
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        workerId = (try? c.decodeIfPresent(String.self, forKey: .workerId)) ?? ""
        hostname = (try? c.decodeIfPresent(String.self, forKey: .hostname)) ?? ""
        os = (try? c.decodeIfPresent(String.self, forKey: .os)) ?? ""
        arch = (try? c.decodeIfPresent(String.self, forKey: .arch)) ?? ""
        labels = (try? c.decodeIfPresent([String: String].self, forKey: .labels)) ?? [:]
        maxConcurrency = (try? c.decodeIfPresent(Int32.self, forKey: .maxConcurrency)) ?? 0
        activeRuns = (try? c.decodeIfPresent(Int32.self, forKey: .activeRuns)) ?? 0
        online = (try? c.decodeIfPresent(Bool.self, forKey: .online)) ?? false
        version = (try? c.decodeIfPresent(String.self, forKey: .version)) ?? ""
        buildCommit = (try? c.decodeIfPresent(String.self, forKey: .buildCommit)) ?? ""
        updateStatus = try? c.decodeIfPresent(UpdateStatusDTO.self, forKey: .updateStatus)
        sandboxCapabilities = try? c.decodeIfPresent(SandboxCapabilitiesDTO.self, forKey: .sandboxCapabilities)
        browserCapabilities = try? c.decodeIfPresent(BrowserCapabilitiesDTO.self, forKey: .browserCapabilities)
    }
}

struct EnvTemplateDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String = ""
    var clusterId: String = ""
    var name: String = ""
    var description: String = ""
    var dockerfileContent: String = ""
    var lastImageRef: String = ""
}

// MARK: - Execution & RunEvent Stream DTOs

struct ComputeTargetDTO: Codable, Equatable, Sendable {
    var workerId: String?
    var labelSelector: String?
    var k8sEnvTemplateId: String?
}

struct GitWorkspaceDTO: Codable, Equatable, Sendable {
    var repoUrl: String
    var ref: String = "HEAD"
    var pushTargetBranch: String?
}

struct WorkspaceSourceDTO: Codable, Equatable, Sendable {
    var git: GitWorkspaceDTO?
    var emptyScratch: Bool?
}

struct SubmitTurnRequestDTO: Codable, Sendable {
    var projectId: String
    var sessionId: String
    var userInput: ChatMessageDTO?
    var target: ComputeTargetDTO?
    var workspaceOverride: WorkspaceSourceDTO?
    var mainModelProfileId: String?
    var mainReasoningEffort: String?
    var mainReasoningLevel: String?
    var mainPriority: Bool?
    var evaluatorModelProfileId: String?
    var auxiliaryModelProfileId: String?
    var lightweightModelProfileId: String?
    var lightweightReasoningEffort: String?
    var policyOverride: ExecutionPolicyDTO?
    var policyOverrideFields: [String]?
    var useSkillIdsOverride: Bool?
    var skillIdsOverride: [String]?
    var useMcpIdsOverride: Bool?
    var mcpIdsOverride: [String]?
    var compactContext: Bool?
    var continueRun: Bool?
    var chatOnly: Bool?
    var autoTitle: Bool?
    var clientRequestId: String? = nil
}

struct SubmitTurnResponseDTO: Codable, Sendable {
    var runId: String = ""
    var sessionId: String = ""
    var status: RunStatusDTO?
    var apiVersion: String?
}

struct SubscribeRunEventsRequestDTO: Codable, Sendable {
    var runId: String
    var afterSeq: String
}

struct InterruptRequestDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { interruptId }
    var interruptId: String = ""
    var runId: String = ""
    var sessionId: String = ""
    var kind: String = ""
    var agentName: String = ""
    var toolName: String = ""
    var inputJson: String = ""
    var reason: String = ""
    var suggestedPrefix: String = ""

    var isBrowserTakeover: Bool {
        kind == "INTERRUPT_KIND_BROWSER_TAKEOVER" || kind == "3" || toolName == "browser_handoff"
    }

    var isBrowserPayment: Bool {
        toolName == "browser_click"
    }

    enum CodingKeys: String, CodingKey {
        case interruptId, runId, sessionId, kind, agentName, toolName, inputJson, reason, suggestedPrefix
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        interruptId = (try? c.decodeIfPresent(String.self, forKey: .interruptId)) ?? UUID().uuidString
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        if let rawKind = try? c.decodeIfPresent(String.self, forKey: .kind) {
            kind = rawKind
        } else if let numKind = try? c.decodeIfPresent(Int.self, forKey: .kind) {
            kind = String(numKind)
        }
        agentName = (try? c.decodeIfPresent(String.self, forKey: .agentName)) ?? "main"
        toolName = (try? c.decodeIfPresent(String.self, forKey: .toolName)) ?? ""
        inputJson = (try? c.decodeIfPresent(String.self, forKey: .inputJson)) ?? "{}"
        reason = (try? c.decodeIfPresent(String.self, forKey: .reason)) ?? ""
        suggestedPrefix = (try? c.decodeIfPresent(String.self, forKey: .suggestedPrefix)) ?? ""
    }
}

struct InterruptResolutionDTO: Codable, Equatable, Sendable {
    var interruptId: String
    var runId: String
    var decision: InterruptDecisionDTO
    var allowedPrefix: String?
    var feedback: String?
}

struct ToolStartDeltaDTO: Codable, Equatable, Sendable {
    var toolUseId: String = ""
    var toolName: String = ""
}

struct ToolInputDeltaDTO: Codable, Equatable, Sendable {
    var toolUseId: String = ""
    var partialJson: String = ""
}

struct StreamDeltaDTO: Codable, Equatable, Sendable {
    var messageId: String = ""
    var text: String?
    var thinking: String?
    var toolStart: ToolStartDeltaDTO?
    var toolInput: ToolInputDeltaDTO?
}

struct RunStatusChangedDTO: Codable, Equatable, Sendable {
    var status: RunStatusDTO = .unspecified
    var detail: String?
    var workerId: String?
    var round: Int32?
    var maxRounds: Int32?
}

struct TodosUpdatedDTO: Codable, Equatable, Sendable {
    var todos: [TodoItemDTO]?
}

struct GitOutcomeDTO: Codable, Equatable, Sendable {
    var headSha: String?
    var branch: String?
    var pushed: Bool?
    var uncommittedDiffPatch: String?
    var pushError: String?
    var aheadCount: Int32?
    var hasUncommittedChanges: Bool?
}

struct RunCompletedDTO: Codable, Equatable, Sendable {
    var gitOutcome: GitOutcomeDTO?
    var totalUsage: TokenUsageDTO?
    var summary: String?
    var goalUnverifiedReason: String?
    var goalStatus: GoalStatusDTO?
}

struct RunFailedDTO: Codable, Equatable, Sendable {
    var code: String?
    var message: String?
    var retryable: Bool?
}

struct RunPausedDTO: Codable, Equatable, Sendable {
    var reason: PauseReasonDTO?
    var detail: String?
    var handoffSummary: String?
    var gitOutcome: GitOutcomeDTO?
    var totalUsage: TokenUsageDTO?
    var goalUnverifiedReason: String?
    var goalStatus: GoalStatusDTO?
}

struct McpServerStatusDTO: Codable, Equatable, Sendable {
    var serverId: String
    var tools: [String]?
    var error: String?
    var serverName: String?
    var state: McpConnectionStateDTO?
}

struct McpDiscoveryDTO: Codable, Equatable, Sendable {
    var servers: [McpServerStatusDTO]?
}

struct RunEventDTO: Codable, Equatable, Sendable {
    var runId: String = ""
    var sessionId: String = ""
    var seq: UInt64 = 0
    var timestampUnixMs: Int64 = 0

    var statusChanged: RunStatusChangedDTO?
    var streamDelta: StreamDeltaDTO?
    var messageAppended: ChatMessageDTO?
    var todosUpdated: TodosUpdatedDTO?
    var interruptRaised: InterruptRequestDTO?
    var interruptResolved: InterruptResolutionDTO?
    var fileChanged: FileChangeDiffDTO?
    var usageRecorded: UsageRecordDTO?
    var imageBuildLog: String?
    var runCompleted: RunCompletedDTO?
    var runFailed: RunFailedDTO?
    var runPaused: RunPausedDTO?
    var mcpDiscovery: McpDiscoveryDTO?
    var sandboxStatus: SandboxStatusDTO?
    var checkpointCreated: CheckpointRecordDTO?
    var browserState: BrowserPageStateDTO?
    var taskUpdated: BackgroundTaskDTO?
    var activityLogged: ActivityEntryDTO?

    enum CodingKeys: String, CodingKey {
        case runId, sessionId, seq, timestampUnixMs
        case statusChanged, streamDelta, messageAppended, todosUpdated
        case interruptRaised, interruptResolved, fileChanged, usageRecorded
        case imageBuildLog, runCompleted, runFailed, runPaused, mcpDiscovery, sandboxStatus
        case checkpointCreated, browserState, activityLogged, taskUpdated
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        seq = ProtoNum.decodeUInt64(c, forKey: .seq)
        timestampUnixMs = ProtoNum.decodeInt64(c, forKey: .timestampUnixMs)
        statusChanged = try? c.decodeIfPresent(RunStatusChangedDTO.self, forKey: .statusChanged)
        streamDelta = try? c.decodeIfPresent(StreamDeltaDTO.self, forKey: .streamDelta)
        messageAppended = try? c.decodeIfPresent(ChatMessageDTO.self, forKey: .messageAppended)
        todosUpdated = try? c.decodeIfPresent(TodosUpdatedDTO.self, forKey: .todosUpdated)
        interruptRaised = try? c.decodeIfPresent(InterruptRequestDTO.self, forKey: .interruptRaised)
        interruptResolved = try? c.decodeIfPresent(InterruptResolutionDTO.self, forKey: .interruptResolved)
        fileChanged = try? c.decodeIfPresent(FileChangeDiffDTO.self, forKey: .fileChanged)
        usageRecorded = try? c.decodeIfPresent(UsageRecordDTO.self, forKey: .usageRecorded)
        imageBuildLog = try? c.decodeIfPresent(String.self, forKey: .imageBuildLog)
        runCompleted = try? c.decodeIfPresent(RunCompletedDTO.self, forKey: .runCompleted)
        runFailed = try? c.decodeIfPresent(RunFailedDTO.self, forKey: .runFailed)
        mcpDiscovery = try? c.decodeIfPresent(McpDiscoveryDTO.self, forKey: .mcpDiscovery)
        sandboxStatus = try? c.decodeIfPresent(SandboxStatusDTO.self, forKey: .sandboxStatus)
        runPaused = try? c.decodeIfPresent(RunPausedDTO.self, forKey: .runPaused)
        checkpointCreated = try? c.decodeIfPresent(CheckpointRecordDTO.self, forKey: .checkpointCreated)
        browserState = try? c.decodeIfPresent(BrowserPageStateDTO.self, forKey: .browserState)
        taskUpdated = try? c.decodeIfPresent(BackgroundTaskDTO.self, forKey: .taskUpdated)
        activityLogged = try? c.decodeIfPresent(ActivityEntryDTO.self, forKey: .activityLogged)
    }
}


struct GitHubAppStatusDTO: Codable, Equatable, Sendable {
    var configured: Bool = false
    var appId: String = ""
    var appSlug: String = ""
    var installationId: String = ""
    var accountLogin: String = ""
    var repositorySelection: String = ""
    var repositories: [String] = []
    var tokenValid: Bool = false
    var tokenExpiresAtUnixMs: Int64 = 0
    var updatedAtUnixMs: Int64 = 0
    var lastError: String = ""

    enum CodingKeys: String, CodingKey {
        case configured, appId, appSlug, installationId, accountLogin
        case repositorySelection, repositories, tokenValid, tokenExpiresAtUnixMs
        case updatedAtUnixMs, lastError
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        configured = (try? c.decodeIfPresent(Bool.self, forKey: .configured)) ?? false
        appId = (try? c.decodeIfPresent(String.self, forKey: .appId)) ?? ""
        appSlug = (try? c.decodeIfPresent(String.self, forKey: .appSlug)) ?? ""
        installationId = (try? c.decodeIfPresent(String.self, forKey: .installationId)) ?? ""
        accountLogin = (try? c.decodeIfPresent(String.self, forKey: .accountLogin)) ?? ""
        repositorySelection = (try? c.decodeIfPresent(String.self, forKey: .repositorySelection)) ?? ""
        repositories = (try? c.decodeIfPresent([String].self, forKey: .repositories)) ?? []
        tokenValid = (try? c.decodeIfPresent(Bool.self, forKey: .tokenValid)) ?? false
        tokenExpiresAtUnixMs = ProtoNum.decodeInt64(c, forKey: .tokenExpiresAtUnixMs)
        updatedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .updatedAtUnixMs)
        lastError = (try? c.decodeIfPresent(String.self, forKey: .lastError)) ?? ""
    }
}

struct BackgroundTaskDTO: Codable, Identifiable, Equatable, Sendable {
    var id, runId, sessionId, owner, kind, status: String
    var startedAtMs, finishedAtMs: Int64
    var exitCode: Int?
    var output, requestJson, patch, worktree: String?
    var steps: [String]?
    var messages: [ChatMessageDTO]?

    enum CodingKeys: String, CodingKey {
        case id, runId, sessionId, owner, kind, status, startedAtMs, finishedAtMs, exitCode
        case output, requestJson, patch, worktree, steps, messages
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        runId = try c.decode(String.self, forKey: .runId)
        sessionId = try c.decode(String.self, forKey: .sessionId)
        kind = try c.decode(String.self, forKey: .kind)
        status = try c.decode(String.self, forKey: .status)
        owner = try c.decodeIfPresent(String.self, forKey: .owner) ?? "main"
        startedAtMs = ProtoNum.decodeInt64(c, forKey: .startedAtMs)
        finishedAtMs = ProtoNum.decodeInt64(c, forKey: .finishedAtMs)
        exitCode = try c.decodeIfPresent(Int.self, forKey: .exitCode)
        output = try c.decodeIfPresent(String.self, forKey: .output)
        requestJson = try c.decodeIfPresent(String.self, forKey: .requestJson)
        patch = try c.decodeIfPresent(String.self, forKey: .patch)
        worktree = try c.decodeIfPresent(String.self, forKey: .worktree)
        steps = try c.decodeIfPresent([String].self, forKey: .steps)
        messages = try c.decodeIfPresent([ChatMessageDTO].self, forKey: .messages)
    }

    var isAcp: Bool { kind == "acp" }

    var acpAgentName: String? {
        guard isAcp,
              let raw = requestJson?.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: raw) as? [String: Any],
              let agent = (obj["agent"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
              !agent.isEmpty
        else { return nil }
        return agent
    }

    var acpDisplayTitle: String {
        if let name = acpAgentName { return "外部智能体 \(name)" }
        return "外部智能体"
    }

    var acpRunningText: String {
        "\(acpDisplayTitle) 正在运行…"
    }
}
