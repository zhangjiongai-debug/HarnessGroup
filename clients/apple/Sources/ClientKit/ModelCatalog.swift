import CryptoKit
import Foundation

struct CatalogModel: Codable, Identifiable, Equatable, Sendable {
    let id: String
    let displayName: String?

    var label: String {
        guard let displayName, displayName != id, !displayName.isEmpty else { return id }
        return "\(displayName)（\(id)）"
    }
}

enum ReasoningLevel: String, CaseIterable, Identifiable, Codable, Sendable {
    case automatic = "REASONING_EFFORT_UNSPECIFIED"
    case minimal = "REASONING_EFFORT_MINIMAL"
    case low = "REASONING_EFFORT_LOW"
    case medium = "REASONING_EFFORT_MEDIUM"
    case high = "REASONING_EFFORT_HIGH"

    var id: String { rawValue }
    var value: String? { self == .automatic ? nil : rawValue }
    var menuDetail: String {
        switch self {
        case .automatic: "跟随模型自身默认级别（不发送参数）"
        case .minimal: "几乎不思考，响应最快"
        case .low: "少量思考，速度与质量兼顾"
        case .medium: "适中思考，日常推荐"
        case .high: "深入思考，慢但适合复杂任务"
        }
    }

    var title: String {
        switch self {
        case .automatic: "默认"
        case .minimal: "最低"
        case .low: "低"
        case .medium: "中"
        case .high: "高"
        }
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
        get { reasoningEffort.flatMap(ReasoningLevel.init(rawValue:)) ?? .automatic }
        set { reasoningEffort = newValue.value }
    }
}

/// Per-control-plane selection for context compaction, independent from the task model.
struct CompactionModelSettings: Codable, Equatable, Sendable {
    var modelProfileId: String = ""
    /// nil = follow the selected compaction model's own reasoning level.
    /// Non-nil (including .automatic) = explicit override sent as lightweightReasoningEffort.
    var reasoningLevel: ReasoningLevel? = nil

    static func cacheKey(endpointID: String) -> String {
        "compaction." + Data(SHA256.hash(data: Data(endpointID.utf8))).base64EncodedString()
    }

    static func load(endpointID: String, defaults: UserDefaults = .standard) -> CompactionModelSettings {
        guard !endpointID.isEmpty,
            let data = defaults.data(forKey: cacheKey(endpointID: endpointID)),
            let decoded = try? JSONDecoder().decode(CompactionModelSettings.self, from: data)
        else { return CompactionModelSettings() }
        return decoded
    }

    func save(endpointID: String, defaults: UserDefaults = .standard) {
        guard !endpointID.isEmpty, let data = try? JSONEncoder().encode(self) else { return }
        defaults.set(data, forKey: Self.cacheKey(endpointID: endpointID))
    }

    func effectiveProfile(in profiles: [ModelProfileDTO], fallbackMainID: String) -> ModelProfileDTO? {
        if !modelProfileId.isEmpty, let match = profiles.first(where: { $0.id == modelProfileId }) {
            return match
        }
        return profiles.first(where: { $0.id == fallbackMainID })
            ?? profiles.first(where: \.isDefault)
            ?? profiles.first
    }

    func requestRouting(
        profiles: [ModelProfileDTO],
        fallbackMainID: String
    ) -> (profileId: String?, reasoningEffort: String?) {
        let matched = !modelProfileId.isEmpty ? profiles.first(where: { $0.id == modelProfileId }) : nil
        let effective = matched ?? effectiveProfile(in: profiles, fallbackMainID: fallbackMainID)
        let effort: String?
        if let reasoningLevel, effective?.kind.usesResponsesAPI == true {
            effort = reasoningLevel.rawValue
        } else {
            effort = nil
        }
        return (matched?.id, effort)
    }
}

enum ModelCatalog {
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

    // Only model identifiers and display names are cached, never credentials or request headers.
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
}
