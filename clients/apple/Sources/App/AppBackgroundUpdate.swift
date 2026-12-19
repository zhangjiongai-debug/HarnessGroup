import AppKit
import Foundation

/// Background client-only updates: periodically checks GitHub for a newer macos-v* release,
/// downloads and SHA-256 verifies it ahead of time, and lets the sidebar badge install it.
extension AppUpdater {
    /// How often the background check runs while the app is open.
    static let backgroundCheckInterval: Duration = .seconds(30 * 60)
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
        backgroundLoop = Task { [weak self] in
            try? await Task.sleep(for: Self.backgroundInitialDelay)
            while !Task.isCancelled {
                await self?.runBackgroundUpdateCheck()
                try? await Task.sleep(for: Self.backgroundCheckInterval)
            }
        }
    }

    private var stagingDirectory: URL {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let bundleID = Bundle.main.bundleIdentifier ?? "com.harnessgroup.macos"
        return base.appendingPathComponent(bundleID, isDirectory: true)
            .appendingPathComponent("staged-update", isDirectory: true)
    }

    private func stagedZipURL(for candidate: MacOSReleaseCandidate) -> URL {
        let safe = candidate.tagName.replacingOccurrences(of: "/", with: "_")
        return stagingDirectory.appendingPathComponent(safe, isDirectory: true)
            .appendingPathComponent(UpdateEngine.expectedZipAssetName)
    }

    func runBackgroundUpdateCheck() async {
        if backgroundInstalling || backgroundBusy { return }
        backgroundBusy = true
        defer { backgroundBusy = false }
        do {
            let apiURLString: String
            if let customURL = ProcessInfo.processInfo.environment["HARNESS_UPDATE_API_URL"],
               !customURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                apiURLString = customURL.trimmingCharacters(in: .whitespacesAndNewlines)
            } else {
                apiURLString = "https://api.github.com/repos/\(githubRepo)/releases?per_page=30"
            }
            guard let apiURL = URL(string: apiURLString) else { return }
            let data = try await Self.fetchGitHubData(from: apiURL, acceptJSONAPI: true)
            guard var candidate = try UpdateEngine.selectLatestMacOSRelease(from: data) else {
                clearBackgroundUpdate()
                return
            }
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
            // Never stage a package we cannot verify.
            guard let sha = candidate.expectedSHA256, !sha.isEmpty else { return }
            guard candidate.version.isNewer(than: currentVersion) else {
                clearBackgroundUpdate()
                return
            }
            // Already staged this exact release.
            if let staged = backgroundCandidate, staged.tagName == candidate.tagName,
               staged.zipDownloadURL == candidate.zipDownloadURL, backgroundUpdateReady {
                return
            }
            await stageBackgroundUpdate(candidate)
        } catch {
            // Network hiccups are silent in the background; the next periodic check retries.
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

    private func stageBackgroundUpdate(_ candidate: MacOSReleaseCandidate) async {
        let version = candidate.version.shortVersion
        let zipFile = stagedZipURL(for: candidate)
        backgroundCandidate = candidate
        backgroundUpdate = .downloading(version: version, progress: 0)
        do {
            try? FileManager.default.removeItem(at: stagingDirectory)
            try FileManager.default.createDirectory(
                at: zipFile.deletingLastPathComponent(), withIntermediateDirectories: true)
            guard let zipURL = URL(string: candidate.zipDownloadURL) else {
                throw NSError(domain: "HarnessUpdater", code: 400, userInfo: [
                    NSLocalizedDescriptionKey: "无效的更新包下载地址"
                ])
            }
            try await downloadFileWithProgress(from: zipURL, to: zipFile, expectedSize: candidate.zipSizeBytes) {
                received, total in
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
            if true {
                let actualSHA = try await Task.detached(priority: .utility) {
                    try UpdateEngine.computeSHA256Hex(of: zipFile)
                }.value
                guard actualSHA.lowercased() == expectedSHA.lowercased() else {
                    throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                        NSLocalizedDescriptionKey: "更新包 SHA-256 校验不匹配"
                    ])
                }
            }
            backgroundStagedZip = zipFile
            backgroundUpdate = .ready(version: version)
            if installWhenStaged {
                installWhenStaged = false
                await applyBackgroundUpdate()
            }
        } catch {
            try? FileManager.default.removeItem(at: stagingDirectory)
            backgroundStagedZip = nil
            let wanted = installWhenStaged
            installWhenStaged = false
            backgroundUpdate = .none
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
        let tempRoot = zipFile.deletingLastPathComponent()
        do {
            // Re-verify right before installing.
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
            let extractDir = tempRoot.appendingPathComponent("extracted", isDirectory: true)
            try? FileManager.default.removeItem(at: extractDir)
            try FileManager.default.createDirectory(at: extractDir, withIntermediateDirectories: true)
            try await Task.detached(priority: .userInitiated) {
                try Self.runProcess("/usr/bin/ditto", arguments: ["-x", "-k", zipFile.path, extractDir.path])
            }.value
            let stagedAppURL = try Self.findExtractedAppBundle(in: extractDir)
            try Self.validateExtractedAppBundle(stagedAppURL)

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
            try Self.spawnAtomicSwapAndRelaunchHelper(
                currentPID: ProcessInfo.processInfo.processIdentifier,
                targetAppURL: bundleURL,
                stagedAppURL: stagedAppURL,
                tempRootURL: tempRoot
            )
            NSApp.terminate(nil)
        } catch {
            backgroundUpdate = .ready(version: candidate.version.shortVersion)
            state = .failed(error.localizedDescription)
            isSheetPresented = true
        }
    }
}
