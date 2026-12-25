import CryptoKit
import Foundation

struct CatalogModel: Codable, Identifiable, Equatable, Sendable {
    let id: String
    let displayName: String?
    var defaultReasoningLevel: String? = nil
    var supportedReasoningLevels: [SupportedLevel]? = nil
    var supportsPriority: Bool? = nil

    struct SupportedLevel: Codable, Equatable, Sendable {
        let effort: String
        let description: String?
    }

    var label: String {
        guard let displayName, displayName != id, !displayName.isEmpty else { return id }
        return "\(displayName)（\(id)）"
    }
}

// Legacy choices keep their proto enum values in saved session preferences.
// Provider-defined choices use a separate namespace, never a made-up proto enum.
struct ReasoningLevel: RawRepresentable, Identifiable, Codable, Hashable, Sendable {
    let rawValue: String
    private init(_ value: String) { rawValue = value }
    static let automatic = Self("REASONING_EFFORT_UNSPECIFIED")
    static let minimal = Self("REASONING_EFFORT_MINIMAL")
    static let low = Self("REASONING_EFFORT_LOW")
    static let medium = Self("REASONING_EFFORT_MEDIUM")
    static let high = Self("REASONING_EFFORT_HIGH")
    static let allCases = [automatic, minimal, low, medium, high]

    init?(rawValue: String) {
        guard Self.allCases.contains(where: { $0.rawValue == rawValue }) ||
            (rawValue.hasPrefix("provider:") && rawValue.count > 9) else { return nil }
        self.rawValue = rawValue
    }

    static func provider(_ effort: String) -> Self {
        allCases.dropFirst().first { $0.effort == effort } ?? Self("provider:" + effort)
    }

    var providerValue: String? { rawValue.hasPrefix("provider:") ? String(rawValue.dropFirst(9)) : nil }
    var enumValue: String? { providerValue == nil ? rawValue : nil }
    var effort: String { providerValue ?? rawValue.dropFirst("REASONING_EFFORT_".count).lowercased() }
    var id: String { rawValue }
    var value: String? { self == .automatic ? nil : enumValue }
    var menuDetail: String {
        switch self {
        case .automatic: "跟随模型自身默认级别（不发送参数）"
        case .minimal: "几乎不思考，响应最快"
        case .low: "少量思考，速度与质量兼顾"
        case .medium: "适中思考，日常推荐"
        case .high: "深入思考，慢但适合复杂任务"
        default:
            switch effort {
            case "none": "关闭推理，直接响应"
            case "xhigh": "极高深度思考，适合极复杂任务"
            case "max": "最高深度思考，耗时最长"
            case "ultra": "Ultra 级别深度思考"
            default: effort
            }
        }
    }

    var title: String {
        switch self {
        case .automatic: "默认"
        case .minimal: "最低"
        case .low: "轻度"
        case .medium: "中"
        case .high: "高"
        default:
            switch effort {
            case "none": "关闭"
            case "xhigh": "极高"
            case "max": "最高"
            case "ultra": "Ultra"
            default: effort
            }
        }
    }
}

struct ReasoningOptions {
    private static let chatGPTStandardEfforts = ["low", "medium", "high", "xhigh", "max"]

    let levels: [ReasoningLevel]
    let hasCatalogLevels: Bool
    private let model: CatalogModel?
    private let isChatGPT: Bool

    // Older catalogs omit speed tiers. Only an explicit denial should prevent opting in.
    var supportsPriority: Bool? { isChatGPT ? model?.supportsPriority : false }

    init(profile: ModelProfileDTO, catalog: [CatalogModel], compaction: Bool = false) {
        let id = (compaction && !profile.compactionModel.isEmpty ? profile.compactionModel : profile.model)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        model = profile.kind == .chatGPT ? catalog.first { $0.id == id } : nil
        isChatGPT = profile.kind == .chatGPT
        if profile.kind == .chatGPT {
            var seen = Set<ReasoningLevel>()
            let rawSupported = (model?.supportedReasoningLevels ?? []).compactMap { item -> ReasoningLevel? in
                let effort = item.effort.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                guard !effort.isEmpty else { return nil }
                let level = ReasoningLevel.provider(effort)
                return seen.insert(level).inserted ? level : nil
            }
            let standard = Self.chatGPTStandardEfforts.compactMap { effort in
                rawSupported.first { $0.effort == effort }
            }
            let supported = standard.isEmpty ? rawSupported : standard
            hasCatalogLevels = !supported.isEmpty
            levels = [.automatic] + supported
        } else if profile.kind == .gemini {
            hasCatalogLevels = true
            levels = [.automatic, .minimal, .low, .medium, .high, .provider("xhigh")]
        } else {
            hasCatalogLevels = true
            levels = ReasoningLevel.allCases
        }
    }

    func validated(_ level: ReasoningLevel) -> ReasoningLevel {
        // "ultra" is a catalog preset (max reasoning with automatic task delegation), not a
        // Responses API reasoning.effort value; migrate saved "ultra" selections to "max".
        let level = isChatGPT && level.effort.lowercased() == "ultra" ? ReasoningLevel.provider("max") : level
        guard hasCatalogLevels else { return level }
        return levels.contains(level) ? level : .automatic
    }

    func pickerLevels(including selected: ReasoningLevel?) -> [ReasoningLevel] {
        guard let selected, !levels.contains(selected) else { return levels }
        return levels + [selected]
    }

    func title(_ level: ReasoningLevel) -> String {
        if level == .automatic, let name = model?.defaultReasoningLevel?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty {
            return "默认（\(ReasoningLevel.provider(name.lowercased()).title)）"
        }
        return level.title
    }

    func detail(_ level: ReasoningLevel) -> String {
        model?.supportedReasoningLevels?.first { $0.effort.lowercased() == level.effort }?.description ?? level.menuDetail
    }
}

extension ModelProfileDTO {
    func pickerTitle(endpointID: String) -> String {
        let id = model.trimmingCharacters(in: .whitespacesAndNewlines)
        let display = ModelCatalog.cached(endpointID: endpointID, profile: self).first { $0.id == id }?.displayName
        for value in [display ?? "", id, name] {
            let title = value.prefix { $0 != "(" && $0 != "（" }.trimmingCharacters(in: .whitespacesAndNewlines)
            if !title.isEmpty { return title }
        }
        return "未命名模型"
    }

    var reasoningLevel: ReasoningLevel {
        get { providerLevel.flatMap { $0.isEmpty ? nil : ReasoningLevel.provider($0) } ?? reasoningEffort.flatMap(ReasoningLevel.init(rawValue:)) ?? .automatic }
        set { reasoningEffort = newValue.value; providerLevel = newValue.providerValue }
    }

    /// nil = follow the task model's reasoning level; non-nil (including .automatic) = explicit override.
    var compactionReasoningLevel: ReasoningLevel? {
        get { compactionProviderLevel.flatMap { $0.isEmpty ? nil : ReasoningLevel.provider($0) } ?? compactionReasoningEffort.flatMap(ReasoningLevel.init(rawValue:)) }
        set { compactionReasoningEffort = newValue?.enumValue; compactionProviderLevel = newValue?.providerValue }
    }

    var acceptsImages: Bool { ModelCatalog.guessVision(model: model) }
}

enum ModelCatalog {
    /// Models are assumed to take images unless the name matches a known text-only family
    /// (aligned with HarnessStudio ProviderProfile.guessVision).
    static func guessVision(model: String) -> Bool {
        let m = model.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if m.contains("vision") || m.contains("-vl") || m.contains("vl-") { return true }
        return !["deepseek", "gpt-3.5", "o1-mini", "o1-preview", "o3-mini"].contains { m.contains($0) }
    }
    // The control plane resolves saved connections. A draft never combines an
    // edited URL with credentials from a saved profile.
    enum Source: Encodable, Sendable {
        case saved(id: String)
        case preview(kind: ProviderKindDTO, baseUrl: String, apiKey: String)

        private enum CodingKeys: String, CodingKey { case profileId, preview }
        private enum PreviewKeys: String, CodingKey { case kind, baseUrl, apiKey }

        func encode(to encoder: Encoder) throws {
            var container = encoder.container(keyedBy: CodingKeys.self)
            switch self {
            case .saved(let id):
                try container.encode(id, forKey: .profileId)
            case .preview(let kind, let baseUrl, let apiKey):
                var preview = container.nestedContainer(keyedBy: PreviewKeys.self, forKey: .preview)
                try preview.encode(kind, forKey: .kind)
                try preview.encode(baseUrl, forKey: .baseUrl)
                if !apiKey.isEmpty { try preview.encode(apiKey, forKey: .apiKey) }
            }
        }
    }

    // Only model metadata are cached, never credentials or request headers.
    static func cacheKey(endpointID: String, profile: ModelProfileDTO) -> String {
        let identity = [endpointID, profile.id, profile.kind.rawValue, profile.baseUrl].joined(separator: "\u{0}")
        return "catalog." + Data(SHA256.hash(data: Data(identity.utf8))).base64EncodedString()
    }

    static func cached(endpointID: String, profile: ModelProfileDTO) -> [CatalogModel] {
        guard !profile.id.isEmpty,
            let data = UserDefaults.standard.data(forKey: cacheKey(endpointID: endpointID, profile: profile))
        else { return [] }
        return (try? JSONDecoder().decode([CatalogModel].self, from: data)) ?? []
    }

    static func cache(_ models: [CatalogModel], endpointID: String, profile: ModelProfileDTO) {
        guard !profile.id.isEmpty else { return }
        let key = cacheKey(endpointID: endpointID, profile: profile)
        if models.isEmpty {
            UserDefaults.standard.removeObject(forKey: key)
        } else if let data = try? JSONEncoder().encode(models) {
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    /// Estimated total input context window (in tokens) inferred from the model identifier.
    /// Mirrors HarnessStudio ProviderProfile.estimatedContextWindow(model:).
    static func estimatedContextWindow(model: String) -> Int {
        let m = model.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if m.contains("1m") || m.contains("1000k") { return 1_000_000 }
        if m.contains("256k") { return 256_000 }
        if m.contains("200k") { return 200_000 }
        if m.contains("128k") { return 128_000 }
        if m.contains("64k") { return 64_000 }
        if m.contains("32k") { return 32_000 }
        if m.contains("16k") { return 16_000 }
        if m.contains("8k") { return 8_192 }
        if m.contains("gemini") || m.contains("gpt-4.1") || m.contains("qwen-long") { return 1_000_000 }
        if m.contains("gpt-5") || m.contains("codex") { return 272_000 }
        if m.contains("kimi-k2") { return 256_000 }
        if m.contains("claude") || m.hasPrefix("o1") || m.hasPrefix("o3") || m.hasPrefix("o4")
            || m.contains("glm-4.5") || m.contains("glm-4.6") || m.contains("glm-5") {
            return 200_000
        }
        if m.contains("gpt-3.5") { return 16_000 }
        if [":7b", ":8b", "-7b", "-8b"].contains(where: { m.contains($0) }) { return 64_000 }
        return 128_000
    }
}

/// Core runtime execution settings aligned with HarnessStudio's General -> 运行 section.
struct RuntimeSettings: Codable, Equatable, Sendable {
    static let storageKey = "runtime.settings.v1"

    /// False by default: interactive main sessions run without a fixed turn ceiling and rely on doom-loop guards.
    var limitTurns: Bool = false
    var maxTurns: Int = 120
    var doomLoopProtection: Bool = true
    /// Hard turn ceiling for unattended background / scheduled runs.
    var backgroundMaxTurns: Int = 80
    /// Subagent defaults: turn ceiling and wall-clock timeout (seconds).
    var subagentMaxTurns: Int = 30
    var subagentTimeoutSeconds: Int = 900
    /// False by default: auto-compaction scales to min(model_window * 80%, contextSoftCapTokens).
    var customContextLimit: Bool = false
    var contextCharLimit: Int = 100_000
    /// Soft token cap for auto-compaction (0 disables the soft cap).
    var contextSoftCapTokens: Int = 160_000
    /// Auto-wake the agent when background tasks or team messages complete.
    var autoWake: Bool = true

    var effectiveInteractiveMaxTurns: Int {
        limitTurns ? max(1, maxTurns) : 0
    }

    func effectiveAutoCompactionTokens(forModel model: String?) -> Int {
        let window = model.map { ModelCatalog.estimatedContextWindow(model: $0) } ?? 128_000
        let rawLimit = max(4_096, Int(Double(window) * 0.80))
        return contextSoftCapTokens > 0 ? min(rawLimit, max(4_096, contextSoftCapTokens)) : rawLimit
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = RuntimeSettings()
        limitTurns = try c.decodeIfPresent(Bool.self, forKey: .limitTurns) ?? d.limitTurns
        maxTurns = try c.decodeIfPresent(Int.self, forKey: .maxTurns) ?? d.maxTurns
        doomLoopProtection = try c.decodeIfPresent(Bool.self, forKey: .doomLoopProtection) ?? d.doomLoopProtection
        backgroundMaxTurns = try c.decodeIfPresent(Int.self, forKey: .backgroundMaxTurns) ?? d.backgroundMaxTurns
        subagentMaxTurns = try c.decodeIfPresent(Int.self, forKey: .subagentMaxTurns) ?? d.subagentMaxTurns
        subagentTimeoutSeconds = try c.decodeIfPresent(Int.self, forKey: .subagentTimeoutSeconds) ?? d.subagentTimeoutSeconds
        customContextLimit = try c.decodeIfPresent(Bool.self, forKey: .customContextLimit) ?? d.customContextLimit
        contextCharLimit = try c.decodeIfPresent(Int.self, forKey: .contextCharLimit) ?? d.contextCharLimit
        contextSoftCapTokens = try c.decodeIfPresent(Int.self, forKey: .contextSoftCapTokens) ?? d.contextSoftCapTokens
        autoWake = try c.decodeIfPresent(Bool.self, forKey: .autoWake) ?? d.autoWake
    }

    static func load(from defaults: UserDefaults = .standard) -> RuntimeSettings {
        guard let data = defaults.data(forKey: storageKey),
              let decoded = try? JSONDecoder().decode(RuntimeSettings.self, from: data)
        else { return RuntimeSettings() }
        return decoded
    }

    func save(to defaults: UserDefaults = .standard) {
        if let data = try? JSONEncoder().encode(self) {
            defaults.set(data, forKey: Self.storageKey)
        }
    }
}
