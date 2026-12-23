import AppKit
import Foundation

/// Background client-only updates: periodically checks GitHub for a newer macos-v* release,
/// downloads and SHA-256 verifies it ahead of time, and lets the sidebar badge install it.
///
/// Cadence: every 30 s while the app is active (frontmost), every 30 min while it is not.
/// Becoming active again wakes the scheduler immediately. Checks continue even after an
/// update has been downloaded and staged, and a newer release supersedes the staged one.
/// Background checks use conditional requests (ETag / If-None-Match); a 304 does not count
/// against GitHub's unauthenticated rate limit.
extension AppUpdater {
    /// Delay before the first background check after launch.
    static let backgroundInitialDelay: Duration = .seconds(5)

    var backgroundUpdateVersion: String? {
        switch backgroundUpdate {
        case .none: return nil
        case .downloading(let v, _), .ready(let v), .installing(let v): return v
        }
    }

    var backgroundUpdateReady: Bool {
        if case .ready = backgroundUpdate { return true }
        return false
    }

    var backgroundInstalling: Bool {
        if case .installing = backgroundUpdate { return true }
        return false
    }

    func startBackgroundUpdateChecks() {
        guard backgroundLoop == nil else { return }
        observeAppActivationForBackgroundChecks()
        backgroundLoop = Task { [weak self] in
            try? await Task.sleep(for: Self.backgroundInitialDelay)
            while !Task.isCancelled {
                guard let self else { return }
                await self.runBackgroundUpdateCheck()
                self.backgroundLastCheckAt = Date()
                await self.waitForNextBackgroundCheck()
            }
        }
    }

    // MARK: - Scheduling

    private func observeAppActivationForBackgroundChecks() {
        guard backgroundActivityObservers.isEmpty else { return }
        let center = NotificationCenter.default
        for name in [NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification] {
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // Wake the sleeping scheduler so it re-evaluates the interval for the new state.
                    self?.wakeBackgroundScheduler()
                }
            }
            backgroundActivityObservers.append(token)
        }
    }

    /// Sleeps until the next check is due, waking early when the app's active state changes.
    private func waitForNextBackgroundCheck() async {
        while !Task.isCancelled {
            let elapsed = backgroundLastCheckAt.map { Date().timeIntervalSince($0) }
            let wait = UpdateEngine.backgroundSecondsUntilNextCheck(
                appIsActive: NSApp.isActive, secondsSinceLastCheck: elapsed)
            if wait <= 0 { return }
            let finished = await interruptibleBackgroundSleep(seconds: wait)
            if finished { return }
            // Interrupted by an activation change: loop and recompute the remaining wait.
        }
    }

    /// Returns true if the sleep ran to completion, false if it was interrupted.
    private func interruptibleBackgroundSleep(seconds: TimeInterval) async -> Bool {
        await withCheckedContinuation { (cont: CheckedContinuation<Bool, Never>) in
            backgroundWaitContinuation = cont
            backgroundWaitTimer = Task { [weak self] in
                do {
                    try await Task.sleep(for: .milliseconds(Int((seconds * 1000).rounded(.up))))
                } catch {
                    return
                }
                self?.finishBackgroundWait(completed: true)
            }
        }
    }

    private func finishBackgroundWait(completed: Bool) {
        guard let cont = backgroundWaitContinuation else { return }
        backgroundWaitContinuation = nil
        backgroundWaitTimer?.cancel()
        backgroundWaitTimer = nil
        cont.resume(returning: completed)
    }

    private func wakeBackgroundScheduler() {
        finishBackgroundWait(completed: false)
    }

    // MARK: - Staging locations

    private var stagingDirectory: URL {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let bundleID = Bundle.main.bundleIdentifier ?? "com.harnessgroup.macos"
        return base.appendingPathComponent(bundleID, isDirectory: true)
            .appendingPathComponent("staged-update", isDirectory: true)
    }

    private func stagedZipURL(for candidate: MacOSReleaseCandidate) -> URL {
        let safe = candidate.tagName.replacingOccurrences(of: "/", with: "_")
        // Unique per attempt so a re-download never overwrites a zip that is already staged.
        let unique = String(UUID().uuidString.prefix(8))
        return stagingDirectory.appendingPathComponent("\(safe)-\(unique)", isDirectory: true)
            .appendingPathComponent(UpdateEngine.expectedZipAssetName)
    }

    /// The version of the update that is downloaded, verified and ready to install (if any).
    private var readyStagedVersion: AppBuildVersion? {
        guard backgroundUpdateReady, let staged = backgroundCandidate,
              let zip = backgroundStagedZip, FileManager.default.fileExists(atPath: zip.path) else { return nil }
        return staged.version
    }

    // MARK: - Checking

    private func backgroundReleasesAPIURL() -> URL? {
        let apiURLString: String
        if let customURL = ProcessInfo.processInfo.environment["HARNESS_UPDATE_API_URL"],
           !customURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            apiURLString = customURL.trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            apiURLString = UpdateEngine.releasesListURL(repo: githubRepo)
        }
        return URL(string: apiURLString)
    }

    /// Conditional GET of every page of the releases list (ETag / If-None-Match per page), merged
    /// into one JSON array. A 304 on a page reuses that page's cached body and does not count
    /// against GitHub's rate limit.
    private func fetchBackgroundReleasesList() async throws -> Data? {
        guard let apiURL = backgroundReleasesAPIURL() else { return nil }
        var pages: [Data] = []
        var next: URL? = apiURL
        var visited = Set<String>()
        while let url = next, pages.count < 20, visited.insert(url.absoluteString).inserted {
            let key = url.absoluteString
            var req = URLRequest(url: url)
            req.cachePolicy = .reloadIgnoringLocalCacheData
            req.timeoutInterval = 30
            req.setValue("HarnessGroup-macOS-Updater", forHTTPHeaderField: "User-Agent")
            req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
            if let etag = backgroundReleasesPageETags[key], backgroundReleasesPageCache[key] != nil {
                req.setValue(etag, forHTTPHeaderField: "If-None-Match")
            }
            if let token = ProcessInfo.processInfo.environment["HARNESS_GITHUB_TOKEN"]
                ?? ProcessInfo.processInfo.environment["GITHUB_TOKEN"],
               !token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                req.setValue("Bearer \(token.trimmingCharacters(in: .whitespacesAndNewlines))", forHTTPHeaderField: "Authorization")
            }
            let (data, resp) = try await Self.backgroundCheckSession.data(for: req)
            let http = resp as? HTTPURLResponse
            let status = http?.statusCode ?? 500
            let body: Data
            if status == 304, let cached = backgroundReleasesPageCache[key] {
                body = cached
            } else {
                guard (200..<300).contains(status) else {
                    // Includes 403 rate limiting: thrown, swallowed by the caller, retried next tick.
                    throw NSError(domain: "HarnessUpdater", code: status, userInfo: [
                        NSLocalizedDescriptionKey: "请求 GitHub Releases 失败 (HTTP \(status))"
                    ])
                }
                body = data
                if let etag = http?.value(forHTTPHeaderField: "ETag"), !etag.isEmpty {
                    backgroundReleasesPageETags[key] = etag
                    backgroundReleasesPageCache[key] = data
                } else {
                    backgroundReleasesPageETags[key] = nil
                    backgroundReleasesPageCache[key] = nil
                }
            }
            pages.append(body)
            // A 304 carries the same Link header as the 200 response.
            if let n = UpdateEngine.nextPageURL(fromLinkHeader: http?.value(forHTTPHeaderField: "Link")),
               let nu = URL(string: n) {
                next = nu
            } else {
                next = nil
            }
        }
        let merged = try UpdateEngine.mergeReleasePages(pages)
        backgroundReleasesCache = merged
        return merged
    }

    /// Conditional GET of the static latest-channels CDN manifest (bypasses api.github.com rate limits).
    private func fetchBackgroundChannelCandidate() async -> MacOSReleaseCandidate? {
        if let customAPI = ProcessInfo.processInfo.environment["HARNESS_UPDATE_API_URL"],
           !customAPI.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return nil
        }
        let envBase = ProcessInfo.processInfo.environment["HARNESS_UPDATE_DOWNLOAD_BASE"]?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let downloadBase = (envBase?.isEmpty == false) ? envBase! : UpdateEngine.defaultDownloadBase
        let urlString = UpdateEngine.latestChannelManifestURL(repo: githubRepo, downloadBase: downloadBase)
        guard let url = URL(string: urlString) else { return nil }

        var req = URLRequest(url: url)
        req.cachePolicy = .reloadIgnoringLocalCacheData
        req.timeoutInterval = 30
        req.setValue("HarnessGroup-macOS-Updater", forHTTPHeaderField: "User-Agent")
        if let etag = backgroundReleasesPageETags[urlString], backgroundReleasesPageCache[urlString] != nil {
            req.setValue(etag, forHTTPHeaderField: "If-None-Match")
        }
        guard let (data, resp) = try? await Self.backgroundCheckSession.data(for: req) else {
            return nil
        }
        let http = resp as? HTTPURLResponse
        let status = http?.statusCode ?? 500
        let body: Data
        if status == 304, let cached = backgroundReleasesPageCache[urlString] {
            body = cached
        } else if (200..<300).contains(status) {
            body = data
            if let etag = http?.value(forHTTPHeaderField: "ETag"), !etag.isEmpty {
                backgroundReleasesPageETags[urlString] = etag
                backgroundReleasesPageCache[urlString] = data
            } else {
                backgroundReleasesPageETags[urlString] = nil
                backgroundReleasesPageCache[urlString] = nil
            }
        } else {
            return nil
        }
        return UpdateEngine.candidate(fromChannelManifest: body, repo: githubRepo, downloadBase: downloadBase)
    }

    func runBackgroundUpdateCheck() async {
        if backgroundInstalling || backgroundBusy { return }
        let diagCurrent = currentVersion.shortVersion
        backgroundBusy = true
        defer { backgroundBusy = false }
        do {
            var candidate: MacOSReleaseCandidate
            var fromChannel = false
            if let channelCandidate = await fetchBackgroundChannelCandidate() {
                candidate = channelCandidate
                fromChannel = true
            } else {
                guard let data = try await fetchBackgroundReleasesList() else { return }
                guard let apiCandidate = try UpdateEngine.selectLatestMacOSRelease(from: data) else {
                    clearBackgroundUpdate()
                    return
                }
                candidate = apiCandidate
            }
            guard candidate.version.isNewer(than: currentVersion) else {
                ClientDiag.log("update_check", fields: ["current_version": diagCurrent, "latest_version": candidate.version.shortVersion, "from_channel": fromChannel, "result": "up_to_date"])
                clearBackgroundUpdate()
                return
            }
            // Keep checking even when an update is already staged; only download if strictly newer
            // than both the running version and the staged version.
            let stagedReady = readyStagedVersion
            guard UpdateEngine.shouldDownloadBackgroundCandidate(
                candidate: candidate.version, current: currentVersion, staged: stagedReady) else {
                return
            }
            // Same release already staged (e.g. identical version numbers)? Skip.
            if let staged = backgroundCandidate, stagedReady != nil,
               staged.tagName == candidate.tagName, staged.zipDownloadURL == candidate.zipDownloadURL {
                return
            }
            if !fromChannel {
                if let manifestURLStr = candidate.manifestDownloadURL,
                   let manifestURL = URL(string: manifestURLStr),
                   let manifestData = try? await Self.fetchGitHubData(from: manifestURL, acceptJSONAPI: false) {
                    candidate = UpdateEngine.enrichCandidate(candidate, with: manifestData)
                } else if let shaURLStr = candidate.sha256DownloadURL,
                          let shaURL = URL(string: shaURLStr),
                          let shaData = try? await Self.fetchGitHubData(from: shaURL, acceptJSONAPI: false),
                          let rawSHA = String(data: shaData, encoding: .utf8)?
                            .split(whereSeparator: \.isWhitespace).first {
                    candidate.expectedSHA256 = String(rawSHA).lowercased()
                }
            }
            // Never stage a package we cannot verify.
            guard let sha = candidate.expectedSHA256, !sha.isEmpty else { return }
            // The manifest may carry a different version; re-evaluate against it.
            guard UpdateEngine.shouldDownloadBackgroundCandidate(
                candidate: candidate.version, current: currentVersion, staged: readyStagedVersion) else {
                return
            }
            if backgroundInstalling { return }
            await stageBackgroundUpdate(candidate)
        } catch {
            // Network hiccups / transient HTTP errors are silent in the background; the next check retries.
            var f = ClientDiag.errorFields(error)
            f["current_version"] = diagCurrent
            f["result"] = "check_failed"
            ClientDiag.log("update_check", fields: f)
        }
    }

    private func clearBackgroundUpdate() {
        guard !backgroundInstalling else { return }
        backgroundCandidate = nil
        backgroundStagedZip = nil
        backgroundUpdate = .none
        installWhenStaged = false
        try? FileManager.default.removeItem(at: stagingDirectory)
    }

    /// Removes everything in the staging directory except the directory containing the kept zip.
    private func removeStagedFiles(except keep: URL?) {
        let fm = FileManager.default
        let keepDir = keep?.deletingLastPathComponent().standardizedFileURL.path
        guard let entries = try? fm.contentsOfDirectory(at: stagingDirectory, includingPropertiesForKeys: nil) else { return }
        for entry in entries where entry.standardizedFileURL.path != keepDir {
            try? fm.removeItem(at: entry)
        }
    }

    private func stageBackgroundUpdate(_ candidate: MacOSReleaseCandidate) async {
        let version = candidate.version.shortVersion
        let zipFile = stagedZipURL(for: candidate)
        let zipDir = zipFile.deletingLastPathComponent()

        // If an older update is already staged and ready, keep it (and the badge on it) intact
        // until the newer package is downloaded and verified.
        let previousCandidate = backgroundCandidate
        let previousZip = backgroundStagedZip
        let keepPrevious = readyStagedVersion != nil && previousZip != nil
        let previousState = backgroundUpdate

        if !keepPrevious {
            backgroundCandidate = candidate
            backgroundUpdate = .downloading(version: version, progress: 0)
            // Drop leftovers from earlier failed attempts; nothing is staged right now.
            removeStagedFiles(except: nil)
        }
        do {
            try FileManager.default.createDirectory(at: zipDir, withIntermediateDirectories: true)
            guard let zipURL = URL(string: candidate.zipDownloadURL) else {
                throw NSError(domain: "HarnessUpdater", code: 400, userInfo: [
                    NSLocalizedDescriptionKey: "无效的更新包下载地址"
                ])
            }
            try await downloadFileWithProgress(from: zipURL, to: zipFile, expectedSize: candidate.zipSizeBytes) {
                received, total in
                guard !keepPrevious else { return }
                let frac = total > 0 ? min(1.0, Double(received) / Double(total)) : 0
                if case .downloading = self.backgroundUpdate {
                    self.backgroundUpdate = .downloading(version: version, progress: frac)
                }
            }
            guard let expectedSHA = candidate.expectedSHA256, !expectedSHA.isEmpty else {
                throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                    NSLocalizedDescriptionKey: "Release 未提供 SHA-256 校验值"
                ])
            }
            let actualSHA = try await Task.detached(priority: .utility) {
                try UpdateEngine.computeSHA256Hex(of: zipFile)
            }.value
            guard actualSHA.lowercased() == expectedSHA.lowercased() else {
                throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                    NSLocalizedDescriptionKey: "更新包 SHA-256 校验不匹配"
                ])
            }
            // Unpack and validate now, in the background, so that clicking the ready badge only
            // has to swap the bundle and relaunch (no unzip/validation on the click path).
            try await Task.detached(priority: .utility) {
                _ = try Self.extractAndValidateStagedApp(zipFile: zipFile)
            }.value

            if backgroundInstalling {
                // The user started installing the previously staged update; don't touch its files.
                try? FileManager.default.removeItem(at: zipDir)
                return
            }
            if keepPrevious, let prev = previousCandidate, !candidate.version.isNewer(than: prev.version) {
                // Shouldn't happen, but never downgrade a staged update.
                try? FileManager.default.removeItem(at: zipDir)
                return
            }
            // Atomically switch the staged update to the newer verified package.
            backgroundCandidate = candidate
            backgroundStagedZip = zipFile
            backgroundUpdate = .ready(version: version)
            ClientDiag.log("update_staged", fields: ["current_version": currentVersion.shortVersion, "staged_version": version, "tag": candidate.tagName])
            removeStagedFiles(except: zipFile)
            if installWhenStaged {
                installWhenStaged = false
                await applyBackgroundUpdate()
            }
        } catch {
            try? FileManager.default.removeItem(at: zipDir)
            if keepPrevious {
                // Keep the previously staged update ready.
                backgroundCandidate = previousCandidate
                backgroundStagedZip = previousZip
                if !backgroundInstalling { backgroundUpdate = previousState }
                return
            }
            backgroundStagedZip = nil
            backgroundCandidate = nil
            let wanted = installWhenStaged
            installWhenStaged = false
            backgroundUpdate = .none
            var f = ClientDiag.errorFields(error)
            f["target_version"] = version
            f["shown_to_user"] = wanted
            ClientDiag.log("update_stage_failed", fields: f)
            if wanted {
                state = .failed("后台下载新版本失败：\(error.localizedDescription)")
                isSheetPresented = true
            }
        }
    }

    /// Sidebar badge click: install the staged update now (or finish staging first, then install).
    func installBackgroundUpdate() {
        if backgroundInstalling { return }
        if backgroundUpdateReady {
            Task { await applyBackgroundUpdate() }
        } else if case .downloading = backgroundUpdate {
            installWhenStaged = true
            backgroundUpdate = backgroundUpdate  // republish for observers
        } else {
            installWhenStaged = true
            Task { await runBackgroundUpdateCheck() }
        }
    }

    private func applyBackgroundUpdate() async {
        guard let candidate = backgroundCandidate, let zipFile = backgroundStagedZip,
              FileManager.default.fileExists(atPath: zipFile.path) else {
            installWhenStaged = true
            await runBackgroundUpdateCheck()
            return
        }
        let bundleURL = Bundle.main.bundleURL
        guard bundleURL.pathExtension == "app" else {
            state = .failed("当前并非从 .app 应用包启动（路径: \(bundleURL.path)），无法原地替换应用包。")
            isSheetPresented = true
            return
        }
        let parentDir = bundleURL.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parentDir.path) else {
            state = .failed("当前应用所在目录只读（\(parentDir.path)），请先将 HarnessGroup.app 移至“应用程序”或可写目录后再更新。")
            isSheetPresented = true
            return
        }
        backgroundUpdate = .installing(version: candidate.version.shortVersion)
        ClientDiag.log("update_install_start", fields: ["current_version": currentVersion.shortVersion, "target_version": candidate.version.shortVersion])
        let tempRoot = zipFile.deletingLastPathComponent()
        do {
            // Re-verify right before installing (fast: ~20 ms for a ~4 MB zip).
            if let expectedSHA = candidate.expectedSHA256, !expectedSHA.isEmpty {
                let actualSHA = try await Task.detached(priority: .userInitiated) {
                    try UpdateEngine.computeSHA256Hex(of: zipFile)
                }.value
                guard actualSHA.lowercased() == expectedSHA.lowercased() else {
                    throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                        NSLocalizedDescriptionKey: "更新包 SHA-256 校验不匹配"
                    ])
                }
            }
            // Normally already unpacked and validated while staging; unpack here only as a fallback
            // (e.g. the extracted copy was removed).
            let stagedAppURL = try await Task.detached(priority: .userInitiated) {
                if let pre = Self.preExtractedStagedApp(zipFile: zipFile) { return pre }
                return try Self.extractAndValidateStagedApp(zipFile: zipFile)
            }.value

            isSheetPresented = false
            let deadline = ContinuousClock.now + .seconds(3)
            while NSApp.modalWindow != nil || NSApp.windows.contains(where: { $0.attachedSheet != nil }) {
                guard ContinuousClock.now < deadline else {
                    throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                        NSLocalizedDescriptionKey: "仍有对话框阻止应用退出。请关闭其他对话框后重试更新。"
                    ])
                }
                try await Task.sleep(for: .milliseconds(50))
            }
            ClientDiag.log("update_install_relaunch", fields: ["current_version": currentVersion.shortVersion, "target_version": candidate.version.shortVersion])
            try Self.spawnAtomicSwapAndRelaunchHelper(
                currentPID: ProcessInfo.processInfo.processIdentifier,
                targetAppURL: bundleURL,
                stagedAppURL: stagedAppURL,
                tempRootURL: tempRoot
            )
            NSApp.terminate(nil)
        } catch {
            var f = ClientDiag.errorFields(error)
            f["current_version"] = currentVersion.shortVersion
            f["target_version"] = candidate.version.shortVersion
            ClientDiag.log("update_install_failed", fields: f)
            backgroundUpdate = .ready(version: candidate.version.shortVersion)
            state = .failed(error.localizedDescription)
            isSheetPresented = true
        }
    }
}

extension AppUpdater {
    /// Directory (next to the staged zip) that holds the unpacked, validated new app bundle.
    nonisolated static func stagedExtractDirectory(zipFile: URL) -> URL {
        zipFile.deletingLastPathComponent().appendingPathComponent("extracted", isDirectory: true)
    }

    /// The pre-unpacked app bundle for a staged zip, if it exists and still passes validation.
    nonisolated static func preExtractedStagedApp(zipFile: URL) -> URL? {
        let dir = stagedExtractDirectory(zipFile: zipFile)
        guard FileManager.default.fileExists(atPath: dir.path),
              let app = try? findExtractedAppBundle(in: dir),
              (try? validateExtractedAppBundle(app)) != nil else { return nil }
        return app
    }

    /// Unpacks a verified staged zip next to itself and validates the app bundle.
    @discardableResult
    nonisolated static func extractAndValidateStagedApp(zipFile: URL) throws -> URL {
        let extractDir = stagedExtractDirectory(zipFile: zipFile)
        try? FileManager.default.removeItem(at: extractDir)
        try FileManager.default.createDirectory(at: extractDir, withIntermediateDirectories: true)
        do {
            try runProcess("/usr/bin/ditto", arguments: ["-x", "-k", zipFile.path, extractDir.path])
            let app = try findExtractedAppBundle(in: extractDir)
            try validateExtractedAppBundle(app)
            return app
        } catch {
            try? FileManager.default.removeItem(at: extractDir)
            throw error
        }
    }
}
