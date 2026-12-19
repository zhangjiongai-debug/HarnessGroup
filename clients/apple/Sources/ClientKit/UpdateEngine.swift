import CryptoKit
import Foundation

public struct AppBuildVersion: Equatable, Sendable {
    public var shortVersion: String
    public var buildNumber: Int
    public var commitSHA: String

    public init(shortVersion: String, buildNumber: Int, commitSHA: String = "") {
        self.shortVersion = AppBuildVersion.normalizeVersionString(shortVersion)
        self.buildNumber = buildNumber
        self.commitSHA = commitSHA
    }

    public var displayString: String {
        if commitSHA.isEmpty || commitSHA == "dev" || commitSHA == "local" {
            return "v\(shortVersion) (Build \(buildNumber))"
        }
        return "v\(shortVersion) (Build \(buildNumber) · \(commitSHA))"
    }

    public var numericComponents: [Int] {
        let core = shortVersion.split(separator: "-", maxSplits: 1).first.map(String.init) ?? shortVersion
        return core.split(separator: ".").map { Int($0) ?? 0 }
    }

    public func isNewer(than other: AppBuildVersion) -> Bool {
        let lhs = self.numericComponents
        let rhs = other.numericComponents
        let count = max(lhs.count, rhs.count)
        for idx in 0..<count {
            let l = idx < lhs.count ? lhs[idx] : 0
            let r = idx < rhs.count ? rhs[idx] : 0
            if l != r {
                return l > r
            }
        }
        return self.buildNumber > other.buildNumber
    }

    public static func normalizeVersionString(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for prefix in ["macos-ui-v", "macos-v", "ui-v", "v", "V"] {
            if s.hasPrefix(prefix) {
                s.removeFirst(prefix.count)
                break
            }
        }
        return s.isEmpty ? "0.0.0" : s
    }

    public static func inferFromTag(_ tag: String) -> AppBuildVersion {
        let clean = normalizeVersionString(tag)
        let parts = clean.split(separator: ".").compactMap { Int($0) }
        let inferredBuild = parts.count >= 3 ? parts[2] : 0
        return AppBuildVersion(shortVersion: clean, buildNumber: inferredBuild)
    }
}

public struct MacOSReleaseManifest: Codable, Equatable, Sendable {
    public var version: String
    public var build: Int
    public var commit: String?
    public var assetName: String?
    public var sha256: String?
    public var publishedAt: String?

    enum CodingKeys: String, CodingKey {
        case version
        case build
        case commit
        case assetName = "asset_name"
        case sha256
        case publishedAt = "published_at"
    }
}

public struct GitHubReleaseAssetDTO: Codable, Equatable, Sendable {
    public var name: String
    public var size: Int64
    public var browserDownloadUrl: String

    enum CodingKeys: String, CodingKey {
        case name
        case size
        case browserDownloadUrl = "browser_download_url"
    }
}

public struct GitHubReleaseDTO: Codable, Equatable, Sendable {
    public var tagName: String
    public var name: String?
    public var body: String?
    public var draft: Bool?
    public var prerelease: Bool?
    public var htmlUrl: String?
    public var publishedAt: String?
    public var assets: [GitHubReleaseAssetDTO]?

    enum CodingKeys: String, CodingKey {
        case tagName = "tag_name"
        case name
        case body
        case draft
        case prerelease
        case htmlUrl = "html_url"
        case publishedAt = "published_at"
        case assets
    }
}

public struct MacOSReleaseCandidate: Equatable, Sendable {
    public var tagName: String
    public var title: String
    public var releaseNotes: String
    public var htmlURL: String
    public var publishedAt: String
    public var version: AppBuildVersion
    public var zipDownloadURL: String
    public var zipSizeBytes: Int64
    public var manifestDownloadURL: String?
    public var sha256DownloadURL: String?
    public var expectedSHA256: String?
}

public enum UpdateEngine {
    public static let expectedZipAssetName = "HarnessGroup-macos.zip"
    public static let expectedManifestAssetName = "HarnessGroup-macos-manifest.json"
    public static let expectedSHA256AssetName = "HarnessGroup-macos.zip.sha256"

    /// Selects the newest non-draft GitHub Release that includes a macOS `.zip` bundle asset.
    public static func selectLatestMacOSRelease(from releasesJSON: Data) throws -> MacOSReleaseCandidate? {
        let decoder = JSONDecoder()
        let releases: [GitHubReleaseDTO]
        if let list = try? decoder.decode([GitHubReleaseDTO].self, from: releasesJSON) {
            releases = list
        } else if let single = try? decoder.decode(GitHubReleaseDTO.self, from: releasesJSON) {
            releases = [single]
        } else {
            throw NSError(
                domain: "HarnessUpdater",
                code: 422,
                userInfo: [NSLocalizedDescriptionKey: "无法解析 GitHub Releases 响应数据"]
            )
        }

        // GitHub does not guarantee that /releases is ordered newest-first (e.g. macos-v0.1.10
        // was listed after macos-v0.1.9), so evaluate every release and keep the highest version.
        var best: MacOSReleaseCandidate?
        for rel in releases {
            if rel.draft == true { continue }
            if rel.prerelease == true { continue }
            if rel.tagName.hasPrefix("control-v") || rel.tagName.hasPrefix("worker-v") { continue }
            let assets = rel.assets ?? []
            guard let zipAsset = assets.first(where: { $0.name == expectedZipAssetName })
                ?? assets.first(where: { $0.name.lowercased().contains("macos") && $0.name.lowercased().hasSuffix(".zip") }) else {
                continue
            }
            let manifestAsset = assets.first(where: { $0.name == expectedManifestAssetName })
            let shaAsset = assets.first(where: { $0.name == expectedSHA256AssetName })
            let inferredVer = AppBuildVersion.inferFromTag(rel.tagName)

            let candidate = MacOSReleaseCandidate(
                tagName: rel.tagName,
                title: (rel.name?.isEmpty == false ? rel.name! : rel.tagName),
                releaseNotes: rel.body ?? "",
                htmlURL: rel.htmlUrl ?? "",
                publishedAt: rel.publishedAt ?? "",
                version: inferredVer,
                zipDownloadURL: zipAsset.browserDownloadUrl,
                zipSizeBytes: zipAsset.size,
                manifestDownloadURL: manifestAsset?.browserDownloadUrl,
                sha256DownloadURL: shaAsset?.browserDownloadUrl,
                expectedSHA256: nil
            )
            if let current = best {
                if candidate.version.isNewer(than: current.version) {
                    best = candidate
                }
            } else {
                best = candidate
            }
        }
        return best
    }

    public static func enrichCandidate(_ candidate: MacOSReleaseCandidate, with manifestData: Data) -> MacOSReleaseCandidate {
        guard let manifest = try? JSONDecoder().decode(MacOSReleaseManifest.self, from: manifestData) else {
            return candidate
        }
        var updated = candidate
        updated.version = AppBuildVersion(
            shortVersion: manifest.version,
            buildNumber: manifest.build,
            commitSHA: manifest.commit ?? ""
        )
        if let sha = manifest.sha256?.trimmingCharacters(in: .whitespacesAndNewlines), !sha.isEmpty {
            updated.expectedSHA256 = sha.lowercased()
        }
        return updated
    }

    public static func computeSHA256Hex(of fileURL: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: fileURL)
        defer { try? handle.close() }
        var hasher = SHA256()
        while autoreleasepool(invoking: {
            let chunk = handle.readData(ofLength: 64 * 1024)
            if chunk.isEmpty { return false }
            hasher.update(data: chunk)
            return true
        }) {}
        let digest = hasher.finalize()
        return digest.map { String(format: "%02x", $0) }.joined()
    }
}

// MARK: - Background update scheduling & supersede decisions (pure helpers)

extension UpdateEngine {
    /// Background check interval while the app is active (the user is working in it).
    public static let backgroundActiveCheckInterval: TimeInterval = 30
    /// Background check interval while the app is not active.
    public static let backgroundInactiveCheckInterval: TimeInterval = 30 * 60

    public static func backgroundCheckInterval(appIsActive: Bool) -> TimeInterval {
        appIsActive ? backgroundActiveCheckInterval : backgroundInactiveCheckInterval
    }

    /// Seconds to wait before the next background check. 0 means "check now".
    /// A nil secondsSinceLastCheck means no check has run yet.
    public static func backgroundSecondsUntilNextCheck(
        appIsActive: Bool, secondsSinceLastCheck: TimeInterval?
    ) -> TimeInterval {
        guard let elapsed = secondsSinceLastCheck else { return 0 }
        return max(0, backgroundCheckInterval(appIsActive: appIsActive) - max(0, elapsed))
    }

    /// Whether a background candidate should be downloaded: it must be strictly newer than the
    /// running version and, if an update is already staged and ready, strictly newer than that too.
    public static func shouldDownloadBackgroundCandidate(
        candidate: AppBuildVersion, current: AppBuildVersion, staged: AppBuildVersion?
    ) -> Bool {
        guard candidate.isNewer(than: current) else { return false }
        if let staged, !candidate.isNewer(than: staged) { return false }
        return true
    }
}
