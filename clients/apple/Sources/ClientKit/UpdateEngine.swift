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

    /// Strict semantic-version comparison of two version strings (track prefixes such as
    /// "macos-v"/"control-v"/"worker-v"/"v" are ignored). Returns >0 if a > b, <0 if a < b, 0 if equal.
    /// Mirrors the control plane's CompareVersions: numeric core segments compared as integers
    /// (0.1.10 > 0.1.9), missing segments count as 0 (0.1 == 0.1.0), build metadata ("+...") ignored,
    /// a prerelease ranks below its release (0.1.9-rc.1 < 0.1.9), and unparseable versions
    /// ("dev", "") sort below every parseable version.
    public static func compareVersionStrings(_ a: String, _ b: String) -> Int {
        let pa = parseSemanticVersion(a)
        let pb = parseSemanticVersion(b)
        switch (pa, pb) {
        case (nil, nil): return 0
        case (nil, _): return -1
        case (_, nil): return 1
        default: break
        }
        guard let va = pa, let vb = pb else { return 0 }
        let count = max(va.core.count, vb.core.count)
        for idx in 0..<count {
            let l = idx < va.core.count ? va.core[idx] : 0
            let r = idx < vb.core.count ? vb.core[idx] : 0
            if l != r { return l > r ? 1 : -1 }
        }
        switch (va.pre, vb.pre) {
        case (nil, nil): return 0
        case (nil, _): return 1
        case (_, nil): return -1
        case let (x?, y?): return comparePrerelease(x, y)
        }
    }

    public static func isValidVersionString(_ raw: String) -> Bool {
        parseSemanticVersion(raw) != nil
    }

    /// Whether `candidate` is a strictly newer, valid version than `current`.
    public static func isVersionString(_ candidate: String, newerThan current: String) -> Bool {
        guard isValidVersionString(candidate) else { return false }
        return compareVersionStrings(candidate, current) > 0
    }

    static func parseSemanticVersion(_ raw: String) -> (core: [Int], pre: String?)? {
        var clean = normalizeVersionString(raw)
        if clean == "0.0.0" && raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return nil }
        if let plus = clean.firstIndex(of: "+") { clean = String(clean[..<plus]) }
        var pre: String? = nil
        if let dash = clean.firstIndex(of: "-") {
            let suffix = String(clean[clean.index(after: dash)...])
            if suffix.isEmpty { return nil }
            pre = suffix
            clean = String(clean[..<dash])
        }
        if clean.isEmpty { return nil }
        var core: [Int] = []
        for seg in clean.split(separator: ".", omittingEmptySubsequences: false) {
            guard !seg.isEmpty, seg.allSatisfy({ $0.isASCII && $0.isNumber }), let n = Int(seg) else { return nil }
            core.append(n)
        }
        return (core, pre)
    }

    static func comparePrerelease(_ a: String, _ b: String) -> Int {
        let xa = a.split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        let xb = b.split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        for idx in 0..<min(xa.count, xb.count) {
            let x = xa[idx], y = xb[idx]
            let xn = x.allSatisfy({ $0.isASCII && $0.isNumber }) ? Int(x) : nil
            let yn = y.allSatisfy({ $0.isASCII && $0.isNumber }) ? Int(y) : nil
            switch (xn, yn) {
            case let (l?, r?):
                if l != r { return l > r ? 1 : -1 }
            case (_?, nil): return -1 // numeric identifiers rank below alphanumeric ones
            case (nil, _?): return 1
            default:
                if x != y { return x > y ? 1 : -1 }
            }
        }
        if xa.count != xb.count { return xa.count > xb.count ? 1 : -1 }
        return 0
    }

    public var numericComponents: [Int] {
        AppBuildVersion.parseSemanticVersion(shortVersion)?.core ?? [0]
    }

    /// Strictly newer than `other`: higher semantic version, or the same version with a higher build number.
    public func isNewer(than other: AppBuildVersion) -> Bool {
        let cmp = AppBuildVersion.compareVersionStrings(self.shortVersion, other.shortVersion)
        if cmp != 0 {
            return cmp > 0
        }
        // An unparseable running version (e.g. "dev") is older than any valid release.
        if !AppBuildVersion.isValidVersionString(other.shortVersion) && AppBuildVersion.isValidVersionString(self.shortVersion) {
            return true
        }
        if !AppBuildVersion.isValidVersionString(self.shortVersion) {
            return false
        }
        return self.buildNumber > other.buildNumber
    }

    public static func normalizeVersionString(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for prefix in ["control-v", "worker-v", "macos-ui-v", "macos-v", "ui-v", "v", "V"] {
            if s.hasPrefix(prefix) {
                s.removeFirst(prefix.count)
                break
            }
        }
        return s.isEmpty ? "0.0.0" : s
    }

    public static func inferFromTag(_ tag: String) -> AppBuildVersion {
        let clean = normalizeVersionString(tag)
        let parts = parseSemanticVersion(clean)?.core ?? []
        let inferredBuild = parts.count >= 3 ? parts[2] : 0
        return AppBuildVersion(shortVersion: clean, buildNumber: inferredBuild)
    }
}

public struct MacOSReleaseManifest: Codable, Equatable, Sendable {
    public var tagName: String?
    public var version: String
    public var build: Int
    public var commit: String?
    public var assetName: String?
    public var sha256: String?
    public var publishedAt: String?

    enum CodingKeys: String, CodingKey {
        case tagName = "tag_name"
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
    public static let defaultDownloadBase = "https://github.com"
    public static let latestChannelsTag = "latest-channels"
    public static let latestChannelManifestAssetName = "HarnessGroup-macos-latest.json"

    /// Static CDN URL for the rolling macOS latest channel manifest (bypasses api.github.com rate limits).
    public static func latestChannelManifestURL(repo: String, downloadBase: String = defaultDownloadBase) -> String {
        let base = downloadBase.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        return "\(base)/\(repo)/releases/download/\(latestChannelsTag)/\(latestChannelManifestAssetName)"
    }

    /// Builds a `MacOSReleaseCandidate` directly from a static channel manifest JSON without calling api.github.com.
    public static func candidate(
        fromChannelManifest manifestData: Data,
        repo: String,
        downloadBase: String = defaultDownloadBase
    ) -> MacOSReleaseCandidate? {
        guard let manifest = try? JSONDecoder().decode(MacOSReleaseManifest.self, from: manifestData) else {
            return nil
        }
        let normVer = AppBuildVersion.normalizeVersionString(manifest.version)
        guard AppBuildVersion.isValidVersionString(normVer), !normVer.contains("-") else {
            return nil
        }
        let tagName: String
        if let rawTag = manifest.tagName?.trimmingCharacters(in: .whitespacesAndNewlines),
           !rawTag.isEmpty,
           (rawTag.hasPrefix("macos-v") || rawTag.hasPrefix("macos-ui-v") || rawTag.hasPrefix("ui-v")),
           AppBuildVersion.compareVersionStrings(rawTag, normVer) == 0 {
            tagName = rawTag
        } else {
            tagName = "macos-v\(normVer)"
        }
        let base = downloadBase.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let assetName = (manifest.assetName?.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0.isEmpty ? nil : $0 }
            ?? expectedZipAssetName
        let sha = manifest.sha256?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let ver = AppBuildVersion(
            shortVersion: normVer,
            buildNumber: manifest.build,
            commitSHA: manifest.commit ?? ""
        )
        return MacOSReleaseCandidate(
            tagName: tagName,
            title: "HarnessGroup macOS UI v\(normVer)",
            releaseNotes: "",
            htmlURL: "\(base)/\(repo)/releases/tag/\(tagName)",
            publishedAt: manifest.publishedAt ?? "",
            version: ver,
            zipDownloadURL: "\(base)/\(repo)/releases/download/\(tagName)/\(assetName)",
            zipSizeBytes: 0,
            manifestDownloadURL: "\(base)/\(repo)/releases/download/\(tagName)/\(expectedManifestAssetName)",
            sha256DownloadURL: "\(base)/\(repo)/releases/download/\(tagName)/\(expectedSHA256AssetName)",
            expectedSHA256: (sha?.isEmpty == false) ? sha : nil
        )
    }

    /// Default GitHub Releases list URL: 100 items per page; callers follow `Link: rel="next"`.
    public static func releasesListURL(repo: String) -> String {
        "https://api.github.com/repos/\(repo)/releases?per_page=100"
    }

    /// Extracts the `rel="next"` URL from a GitHub `Link` response header, if any.
    public static func nextPageURL(fromLinkHeader header: String?) -> String? {
        guard let header, !header.isEmpty else { return nil }
        for part in header.split(separator: ",") {
            let segs = part.split(separator: ";").map { $0.trimmingCharacters(in: .whitespaces) }
            guard segs.count >= 2 else { continue }
            let urlPart = segs[0]
            guard urlPart.hasPrefix("<"), urlPart.hasSuffix(">") else { continue }
            if segs.dropFirst().contains(where: { $0 == "rel=\"next\"" || $0 == "rel=next" }) {
                return String(urlPart.dropFirst().dropLast())
            }
        }
        return nil
    }

    /// Merges several GitHub Releases list pages (JSON arrays) into one JSON array.
    public static func mergeReleasePages(_ pages: [Data]) throws -> Data {
        var merged: [Any] = []
        for page in pages {
            let obj = try JSONSerialization.jsonObject(with: page)
            if let arr = obj as? [Any] {
                merged.append(contentsOf: arr)
            } else if obj is [String: Any] {
                merged.append(obj)
            } else {
                throw NSError(domain: "HarnessUpdater", code: 422, userInfo: [
                    NSLocalizedDescriptionKey: "无法解析 GitHub Releases 响应数据"
                ])
            }
        }
        return try JSONSerialization.data(withJSONObject: merged)
    }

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
            // Only macOS UI releases (macos-v*, or legacy ui-v*) with a parseable version qualify.
            let tag = rel.tagName.trimmingCharacters(in: .whitespacesAndNewlines)
            guard tag.hasPrefix("macos-v") || tag.hasPrefix("macos-ui-v") || tag.hasPrefix("ui-v") else { continue }
            guard AppBuildVersion.isValidVersionString(tag) else { continue }
            if AppBuildVersion.normalizeVersionString(tag).contains("-") { continue } // prerelease tag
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
        // The tag is the release identity; only trust the manifest version if it agrees with the tag.
        let tagVersion = AppBuildVersion.normalizeVersionString(candidate.tagName)
        let manifestVersion = AppBuildVersion.normalizeVersionString(manifest.version)
        let useManifest = AppBuildVersion.isValidVersionString(manifestVersion)
            && AppBuildVersion.compareVersionStrings(manifestVersion, tagVersion) == 0
        updated.version = AppBuildVersion(
            shortVersion: useManifest ? manifest.version : tagVersion,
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
