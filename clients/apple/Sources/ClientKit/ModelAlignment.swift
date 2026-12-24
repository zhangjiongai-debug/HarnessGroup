import Foundation

private extension ModelProfileDTO {
    // Credentials and OAuth status belong to the target's vault, never to the shared template.
    var portable: Self {
        var copy = self
        copy.hasApiKey = false
        copy.maskedApiKey = ""
        copy.oauthConnected = false
        copy.oauthEmail = ""
        copy.oauthPlanUsageEnabled = false
        copy.oauthExpiresAtUnixMs = 0
        copy.oauthReauthRequired = false
        if copy.extraHeaders?.isEmpty == true { copy.extraHeaders = nil }
        return copy
    }
}

struct ModelAlignment {
    struct Snapshot {
        let endpointID: String
        let profiles: [ModelProfileDTO]

        func matches(_ other: [ModelProfileDTO]) -> Bool {
            profiles.map(\.portable).sorted { $0.id < $1.id } == other.map(\.portable).sorted { $0.id < $1.id }
        }
    }

    struct Source: Identifiable {
        let id: String // endpoint ID
        let profile: ModelProfileDTO
    }

    struct Group: Identifiable {
        let id: String
        let sources: [Source]
        let conflict: Bool

        init(_ sources: [Source]) {
            let key = sources.map(\.profile.id).min()!
            self.id = key
            self.sources = sources
            // A locally generated UUID and the global default choice are not configuration conflicts.
            let values = sources.map { source in
                var value = source.profile.portable
                value.id = key
                value.isDefault = false
                return value
            }
            conflict = values.dropFirst().contains { $0 != values[0] }
        }
    }

    struct Issue: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    let snapshots: [Snapshot]
    let groups: [Group]
    let defaults: [Group]
    var choices: [String: String] = [:]
    var defaultID: String?

    init(_ snapshots: [Snapshot]) throws {
        guard snapshots.count >= 2, Set(snapshots.map(\.endpointID)).count == snapshots.count else {
            throw Issue(message: "请至少选择两个不同的控制端。")
        }
        self.snapshots = snapshots
        let sources = snapshots.flatMap { snapshot in
            snapshot.profiles.map { Source(id: snapshot.endpointID, profile: $0) }
        }
        // Join by stable ID first, then by name for profiles created independently. If a
        // name occurs twice on one endpoint it isn't a unique key; keep those IDs distinct.
        let byName = Dictionary(grouping: sources) { $0.profile.name.trimmingCharacters(in: .whitespacesAndNewlines) }
        var buckets = Dictionary(grouping: sources, by: \.profile.id)
        guard buckets[""] == nil else { throw Issue(message: "发现缺少 ID 的模型配置，请修复后重试。") }
        var owner = Dictionary(uniqueKeysWithValues: buckets.keys.map { ($0, $0) })
        for (name, entries) in byName where !name.isEmpty && entries.count > 1 {
            guard Set(entries.map(\.id)).count == entries.count else { continue }
            let keys = Set(entries.compactMap { owner[$0.profile.id] })
            guard keys.count > 1, let key = keys.min() else { continue }
            let merged = keys.flatMap { buckets.removeValue(forKey: $0) ?? [] }
            for source in merged { owner[source.profile.id] = key }
            buckets[key] = merged
        }
        let order = snapshots.map(\.endpointID)
        var groups: [Group] = []
        for entries in buckets.values {
            guard Set(entries.map(\.id)).count == entries.count else {
                throw Issue(message: "「\(entries[0].profile.name)」的名称与 ID 对应多个配置，请先区分名称后再整合。")
            }
            groups.append(Group(entries.sorted { order.firstIndex(of: $0.id)! < order.firstIndex(of: $1.id)! }))
        }
        groups.sort { ($0.sources[0].profile.name, $0.id) < ($1.sources[0].profile.name, $1.id) }
        self.groups = groups
        defaults = groups.filter { $0.sources.contains { $0.profile.isDefault } }
        if defaults.count == 1 { defaultID = defaults[0].id }
    }

    func selected(_ group: Group) -> Source? {
        group.conflict ? group.sources.first { $0.id == choices[group.id] } : group.sources.first
    }

    struct Target {
        let before: Snapshot
        let expected: Snapshot
        let changes: [ModelProfileDTO]
    }

    // No writes are possible until every conflict (including competing defaults) is resolved.
    var targets: [Target]? {
        guard defaults.isEmpty || defaults.contains(where: { $0.id == defaultID }) else { return nil }
        var templates: [ModelProfileDTO] = []
        for group in groups {
            guard let source = selected(group) else { return nil }
            var value = source.profile.portable
            value.isDefault = group.id == defaultID
            templates.append(value)
        }
        return snapshots.map { snapshot in
            var expected: [ModelProfileDTO] = []
            var changes: [ModelProfileDTO] = []
            for (group, template) in zip(groups, templates) {
                let local = group.sources.first { $0.id == snapshot.endpointID }?.profile
                var value = template
                value.id = local?.id ?? group.id
                expected.append(value)
                if local?.portable != value { changes.append(value) }
            }
            // Setting the new default atomically unsets the previous one on the server.
            changes.sort { $0.isDefault && !$1.isDefault }
            return Target(before: snapshot, expected: Snapshot(endpointID: snapshot.endpointID, profiles: expected), changes: changes)
        }
    }

    struct Result: Identifiable {
        let id: String
        let error: String?
        let missingCredentials: [String]
    }

    @MainActor
    func synchronize(
        read: (String) async throws -> [ModelProfileDTO],
        endpointName: (String) -> String = { $0 },
        write: (String, ModelProfileDTO) async throws -> Void
    ) async throws -> [Result] {
        guard let targets else { throw Issue(message: "请先选择冲突配置和默认模型。") }
        // Re-read every participant before the first write. Never merge a stale or partial catalog.
        for target in targets {
            let id = target.before.endpointID
            let current = try await read(id)
            guard target.before.matches(current) else {
                throw Issue(message: "\(endpointName(id)) 的配置已变化，尚未写入。请重新整合。")
            }
            // The catalog preserves an existing OAuth session on upsert. Do not redirect
            // it to a different provider or URL through a configuration from another host.
            for profile in target.changes {
                guard let local = current.first(where: { $0.id == profile.id }), local.oauthConnected else { continue }
                if local.kind != profile.kind || local.baseUrl != profile.baseUrl {
                    throw Issue(message: "\(endpointName(id)) 的「\(local.name)」已登录，不能直接更换服务地址或类型。请先退出该模型的登录，或重新整合并选择原配置。")
                }
            }
        }
        var results: [Result] = []
        for target in targets {
            let id = target.before.endpointID
            var failure: String?
            var missing: [String] = []
            for profile in target.changes {
                do {
                    try await write(id, profile)
                } catch {
                    failure = "\(profile.name)：\(error.localizedDescription)"
                    break
                }
            }
            do {
                let actual = try await read(id)
                if !target.expected.matches(actual) && failure == nil { failure = "回读结果与预期不符，请重新整合。" }
                missing = actual.filter { !$0.isCredentialReady }.map(\.name)
            } catch {
                failure = failure ?? "无法核对结果：\(error.localizedDescription)"
            }
            results.append(Result(id: id, error: failure, missingCredentials: missing))
        }
        return results
    }
}
