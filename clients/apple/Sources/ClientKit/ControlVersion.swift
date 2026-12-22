import Foundation

/// The installed control binary and its release channel use build versions, not API versions.
struct ControlVersion: Equatable {
    let current: String?
    let latest: String?

    init(status: UpdateStatusDTO?, buildVersion: String) {
        current = Self.valid(status?.currentVersion) ?? Self.valid(buildVersion)
        latest = Self.valid(status?.latestVersion)
    }

    static func newest(_ versions: [String]) -> String? {
        versions.compactMap(valid).max { AppBuildVersion.isVersionString($1, newerThan: $0) }
    }

    private static func valid(_ version: String?) -> String? {
        guard let version, AppBuildVersion.isValidVersionString(version) else { return nil }
        return AppBuildVersion.normalizeVersionString(version)
    }

    var updateTarget: String? {
        guard let current, let latest, AppBuildVersion.isVersionString(latest, newerThan: current) else { return nil }
        return latest
    }

    var isUpToDate: Bool {
        guard let current, let latest else { return false }
        return AppBuildVersion.compareVersionStrings(current, latest) >= 0
    }
}
