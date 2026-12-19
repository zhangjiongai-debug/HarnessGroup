import AppKit
import Foundation
import SwiftUI

@MainActor
final class AppUpdater: ObservableObject {
    enum State: Equatable {
        case idle
        case checking
        case upToDate(latest: MacOSReleaseCandidate?)
        case updateAvailable(MacOSReleaseCandidate)
        case downloading(candidate: MacOSReleaseCandidate, progress: Double, receivedBytes: Int64, totalBytes: Int64)
        case installing(candidate: MacOSReleaseCandidate, step: String)
        case failed(String)
    }

    @Published var isSheetPresented: Bool = false
    @Published var state: State = .idle

    let currentVersion: AppBuildVersion
    let githubRepo: String

    private var activeTask: Task<Void, Never>?

    init() {
        let info = Bundle.main.infoDictionary ?? [:]
        let shortVer = (info["CFBundleShortVersionString"] as? String) ?? "0.1.0"
        let buildStr = (info["CFBundleVersion"] as? String) ?? "1"
        let commit = (info["HGBuildCommit"] as? String) ?? ""
        self.currentVersion = AppBuildVersion(
            shortVersion: shortVer,
            buildNumber: Int(buildStr) ?? 1,
            commitSHA: commit
        )

        let envRepo = ProcessInfo.processInfo.environment["HARNESS_UPDATE_REPO"]?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let plistRepo = (info["HGGitHubRepo"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let envRepo, !envRepo.isEmpty {
            self.githubRepo = envRepo
        } else if let plistRepo, !plistRepo.isEmpty {
            self.githubRepo = plistRepo
        } else {
            self.githubRepo = "zhangjiongai-debug/HarnessGroup"
        }
    }

    func openSheetAndCheckForUpdates() {
        if case .installing = state { return }
        isSheetPresented = true
        checkForUpdates()
    }

    func cancelActiveOperation() {
        activeTask?.cancel()
        activeTask = nil
        if case .downloading(let c, _, _, _) = state {
            state = .updateAvailable(c)
        } else if case .checking = state {
            state = .idle
        }
    }

    func checkForUpdates() {
        activeTask?.cancel()
        state = .checking

        let repo = self.githubRepo
        let current = self.currentVersion

        activeTask = Task {
            do {
                let apiURLString: String
                if let customURL = ProcessInfo.processInfo.environment["HARNESS_UPDATE_API_URL"],
                   !customURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    apiURLString = customURL.trimmingCharacters(in: .whitespacesAndNewlines)
                } else {
                    apiURLString = "https://api.github.com/repos/\(repo)/releases?per_page=30"
                }

                guard let apiURL = URL(string: apiURLString) else {
                    throw NSError(domain: "HarnessUpdater", code: 400, userInfo: [
                        NSLocalizedDescriptionKey: "无效的更新检查地址: \(apiURLString)"
                    ])
                }

                let data = try await Self.fetchGitHubData(from: apiURL, acceptJSONAPI: true)
                if Task.isCancelled { return }

                guard var candidate = try UpdateEngine.selectLatestMacOSRelease(from: data) else {
                    self.state = .upToDate(latest: nil)
                    return
                }

                if let manifestURLStr = candidate.manifestDownloadURL,
                   let manifestURL = URL(string: manifestURLStr),
                   let manifestData = try? await Self.fetchGitHubData(from: manifestURL, acceptJSONAPI: false) {
                    candidate = UpdateEngine.enrichCandidate(candidate, with: manifestData)
                } else if candidate.expectedSHA256 == nil,
                          let shaURLStr = candidate.sha256DownloadURL,
                          let shaURL = URL(string: shaURLStr),
                          let shaData = try? await Self.fetchGitHubData(from: shaURL, acceptJSONAPI: false),
                          let rawSHA = String(data: shaData, encoding: .utf8)?
                            .split(whereSeparator: \.isWhitespace).first {
                    candidate.expectedSHA256 = String(rawSHA).lowercased()
                }

                if Task.isCancelled { return }

                if candidate.version.isNewer(than: current) {
                    self.state = .updateAvailable(candidate)
                } else {
                    self.state = .upToDate(latest: candidate)
                }
            } catch {
                if !Task.isCancelled {
                    self.state = .failed(error.localizedDescription)
                }
            }
        }
    }

    func downloadAndInstall(_ candidate: MacOSReleaseCandidate) {
        let bundleURL = Bundle.main.bundleURL
        guard bundleURL.pathExtension == "app" else {
            state = .failed("当前并非从 .app 应用包启动（路径: \(bundleURL.path)），无法原地替换应用包。")
            return
        }
        let parentDir = bundleURL.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parentDir.path) else {
            state = .failed("当前应用所在目录只读（\(parentDir.path)），请先将 HarnessGroup.app 移至“应用程序”或可写目录后再更新。")
            return
        }
        guard let zipURL = URL(string: candidate.zipDownloadURL) else {
            state = .failed("无效的更新包下载地址: \(candidate.zipDownloadURL)")
            return
        }

        activeTask?.cancel()
        state = .downloading(candidate: candidate, progress: 0, receivedBytes: 0, totalBytes: candidate.zipSizeBytes)

        activeTask = Task {
            let tempRoot = FileManager.default.temporaryDirectory
                .appendingPathComponent("harnessgroup-update-\(UUID().uuidString)", isDirectory: true)
            do {
                try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
                let zipFile = tempRoot.appendingPathComponent(UpdateEngine.expectedZipAssetName)

                try await downloadFileWithProgress(from: zipURL, to: zipFile, expectedSize: candidate.zipSizeBytes) { received, total in
                    let frac = total > 0 ? min(1.0, Double(received) / Double(total)) : 0
                    self.state = .downloading(
                        candidate: candidate,
                        progress: frac,
                        receivedBytes: received,
                        totalBytes: total
                    )
                }

                if Task.isCancelled {
                    try? FileManager.default.removeItem(at: tempRoot)
                    return
                }

                if let expectedSHA = candidate.expectedSHA256, !expectedSHA.isEmpty {
                    self.state = .installing(candidate: candidate, step: "正在校验 SHA-256 签名摘要…")
                    let actualSHA = try await Task.detached(priority: .userInitiated) {
                        try UpdateEngine.computeSHA256Hex(of: zipFile)
                    }.value
                    guard actualSHA.lowercased() == expectedSHA.lowercased() else {
                        throw NSError(domain: "HarnessUpdater", code: 409, userInfo: [
                            NSLocalizedDescriptionKey: "更新包 SHA-256 校验不匹配（期望 \(expectedSHA.prefix(12))…，实际 \(actualSHA.prefix(12))…）"
                        ])
                    }
                }

                self.state = .installing(candidate: candidate, step: "正在解压并校验新版应用包…")
                let extractDir = tempRoot.appendingPathComponent("extracted", isDirectory: true)
                try FileManager.default.createDirectory(at: extractDir, withIntermediateDirectories: true)

                try await Task.detached(priority: .userInitiated) {
                    try Self.runProcess("/usr/bin/ditto", arguments: ["-x", "-k", zipFile.path, extractDir.path])
                }.value

                let stagedAppURL = try Self.findExtractedAppBundle(in: extractDir)
                try Self.validateExtractedAppBundle(stagedAppURL)

                self.state = .installing(candidate: candidate, step: "正在应用更新并重启 HarnessGroup…")
                // SwiftUI's onDismiss can run before AppKit detaches the sheet.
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
                try? FileManager.default.removeItem(at: tempRoot)
                if !Task.isCancelled {
                    self.state = .failed(error.localizedDescription)
                    self.isSheetPresented = true
                }
            }
        }
    }

    // MARK: - Networking & Installation Helpers

    private static func makeGitHubRequest(url: URL, acceptJSONAPI: Bool) -> URLRequest {
        var req = URLRequest(url: url)
        req.cachePolicy = .reloadIgnoringLocalCacheData
        req.timeoutInterval = 60
        req.setValue("HarnessGroup-macOS-Updater", forHTTPHeaderField: "User-Agent")
        req.setValue("no-cache", forHTTPHeaderField: "Cache-Control")
        if acceptJSONAPI {
            req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        }
        if let token = ProcessInfo.processInfo.environment["HARNESS_GITHUB_TOKEN"]
            ?? ProcessInfo.processInfo.environment["GITHUB_TOKEN"],
           !token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            req.setValue("Bearer \(token.trimmingCharacters(in: .whitespacesAndNewlines))", forHTTPHeaderField: "Authorization")
        }
        return req
    }

    private static func fetchGitHubData(from url: URL, acceptJSONAPI: Bool) async throws -> Data {
        let req = makeGitHubRequest(url: url, acceptJSONAPI: acceptJSONAPI)
        let (data, resp) = try await URLSession.shared.data(for: req)
        let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
        guard (200..<300).contains(status) else {
            let body = String(data: data, encoding: .utf8) ?? ""
            throw NSError(domain: "HarnessUpdater", code: status, userInfo: [
                NSLocalizedDescriptionKey: "请求 GitHub Releases 失败 (HTTP \(status)): \(body.prefix(180))"
            ])
        }
        return data
    }

    private func downloadFileWithProgress(
        from url: URL,
        to destination: URL,
        expectedSize: Int64,
        onProgress: @escaping @MainActor (Int64, Int64) -> Void
    ) async throws {
        let req = Self.makeGitHubRequest(url: url, acceptJSONAPI: false)
        let (bytes, resp) = try await URLSession.shared.bytes(for: req)
        let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
        guard (200..<300).contains(status) else {
            throw NSError(domain: "HarnessUpdater", code: status, userInfo: [
                NSLocalizedDescriptionKey: "下载更新包失败 (HTTP \(status))"
            ])
        }
        let total = resp.expectedContentLength > 0 ? resp.expectedContentLength : expectedSize

        FileManager.default.createFile(atPath: destination.path, contents: nil)
        let handle = try FileHandle(forWritingTo: destination)
        defer { try? handle.close() }

        var buffer = Data()
        buffer.reserveCapacity(64 * 1024)
        var received: Int64 = 0
        var lastReported: Int64 = 0

        for try await byte in bytes {
            if Task.isCancelled { throw CancellationError() }
            buffer.append(byte)
            if buffer.count >= 64 * 1024 {
                try handle.write(contentsOf: buffer)
                received += Int64(buffer.count)
                buffer.removeAll(keepingCapacity: true)
                if received - lastReported >= 128 * 1024 {
                    lastReported = received
                    onProgress(received, total)
                }
            }
        }
        if !buffer.isEmpty {
            try handle.write(contentsOf: buffer)
            received += Int64(buffer.count)
        }
        onProgress(received, max(total, received))
    }

    nonisolated private static func runProcess(_ executable: String, arguments: [String]) throws {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: executable)
        proc.arguments = arguments
        let errPipe = Pipe()
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = errPipe
        try proc.run()
        proc.waitUntilExit()
        if proc.terminationStatus != 0 {
            let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
            let errStr = String(data: errData, encoding: .utf8) ?? ""
            throw NSError(domain: "HarnessUpdater", code: Int(proc.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: "命令 \(executable) 执行失败 (\(proc.terminationStatus)): \(errStr)"
            ])
        }
    }

    nonisolated private static func findExtractedAppBundle(in dir: URL) throws -> URL {
        let direct = dir.appendingPathComponent("HarnessGroup.app", isDirectory: true)
        if FileManager.default.fileExists(atPath: direct.path) {
            return direct
        }
        let items = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        if let app = items.first(where: { $0.pathExtension == "app" }) {
            return app
        }
        throw NSError(domain: "HarnessUpdater", code: 404, userInfo: [
            NSLocalizedDescriptionKey: "更新压缩包中未找到 HarnessGroup.app"
        ])
    }

    nonisolated private static func validateExtractedAppBundle(_ appURL: URL) throws {
        let execURL = appURL.appendingPathComponent("Contents/MacOS/HarnessGroup")
        let plistURL = appURL.appendingPathComponent("Contents/Info.plist")
        guard FileManager.default.isExecutableFile(atPath: execURL.path),
              let plistData = try? Data(contentsOf: plistURL),
              let plist = try? PropertyListSerialization.propertyList(from: plistData, format: nil) as? [String: Any] else {
            throw NSError(domain: "HarnessUpdater", code: 422, userInfo: [
                NSLocalizedDescriptionKey: "下载的新版 HarnessGroup.app 结构不完整"
            ])
        }
        let bundleID = (plist["CFBundleIdentifier"] as? String) ?? ""
        guard bundleID == "com.harnessgroup.macos" else {
            throw NSError(domain: "HarnessUpdater", code: 422, userInfo: [
                NSLocalizedDescriptionKey: "应用包 Bundle ID 不匹配 (\(bundleID))"
            ])
        }
        try? runProcess("/usr/bin/xattr", arguments: ["-dr", "com.apple.quarantine", appURL.path])
    }

    nonisolated private static func spawnAtomicSwapAndRelaunchHelper(
        currentPID: Int32,
        targetAppURL: URL,
        stagedAppURL: URL,
        tempRootURL: URL
    ) throws {
        let script = """
        OLD_PID="$1"
        TARGET_APP="$2"
        STAGED_APP="$3"
        TEMP_ROOT="$4"
        BACKUP_APP="${TARGET_APP}.backup-${OLD_PID}"

        for _ in $(seq 1 60); do
          if ! kill -0 "$OLD_PID" 2>/dev/null; then
            break
          fi
          sleep 0.2
        done

        if kill -0 "$OLD_PID" 2>/dev/null; then
          rm -rf "$TEMP_ROOT"
          exit 1
        fi

        rm -rf "$BACKUP_APP"
        if [ -d "$TARGET_APP" ]; then
          mv "$TARGET_APP" "$BACKUP_APP" || exit 1
        fi
        if mv "$STAGED_APP" "$TARGET_APP"; then
          rm -rf "$BACKUP_APP" "$TEMP_ROOT"
          /usr/bin/xattr -dr com.apple.quarantine "$TARGET_APP" >/dev/null 2>&1 || true
          /usr/bin/open "$TARGET_APP"
        else
          if [ -d "$BACKUP_APP" ]; then
            mv "$BACKUP_APP" "$TARGET_APP"
          fi
          exit 1
        fi
        """

        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/bin/bash")
        proc.arguments = [
            "-c",
            script,
            "harnessgroup-updater",
            String(currentPID),
            targetAppURL.path,
            stagedAppURL.path,
            tempRootURL.path,
        ]
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try proc.run()
    }
}

struct SoftwareUpdateSheetView: View {
    @ObservedObject var updater: AppUpdater
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                Image(systemName: "arrow.triangle.2.circlepath.circle.fill")
                    .font(.system(size: 32))
                    .foregroundStyle(.blue)
                VStack(alignment: .leading, spacing: 3) {
                    Text("HarnessGroup 三端版本更新")
                        .font(.headline)
                    Text("客户端 · 控制端 · 工作端统一检查与一键升级 · 仓库: \(updater.githubRepo)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("全部重新检查") {
                    updater.checkForUpdates()
                    clusterUpdater.checkAll(store: store, checkRemote: true)
                }
                .controlSize(.small)
                .disabled(clusterUpdater.isAnyUpdateActive)
            }

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    clientCard
                    controlCard
                    workersCard
                }
                .padding(.vertical, 2)
            }
            .frame(minHeight: 360, maxHeight: 520)

            Divider()

            HStack {
                if let url = URL(string: "https://github.com/\(updater.githubRepo)/releases") {
                    Link("查看 GitHub Releases", destination: url)
                        .font(.caption)
                }
                Spacer()
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 600)
        .onAppear {
            clusterUpdater.checkAll(store: store, checkRemote: true)
        }
    }

    @ViewBuilder
    private var clientCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("客户端（macOS App）", systemImage: "macwindow")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Text(updater.currentVersion.displayString)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
            }

            switch updater.state {
            case .idle, .checking:
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("正在查询 macOS 客户端最新版本…")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

            case .upToDate(let latest):
                HStack {
                    Label("当前已是最新版本", systemImage: "checkmark.seal.fill")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.green)
                    if let latest {
                        Text("（最新 \(latest.version.displayString)）")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if let latest {
                        Button("重新安装") {
                            updater.downloadAndInstall(latest)
                        }
                        .controlSize(.small)
                    }
                }

            case .updateAvailable(let candidate):
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Label("发现新版本: \(candidate.version.displayString)", systemImage: "sparkles")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.blue)
                        Spacer()
                        Text(ByteCountFormatter.string(fromByteCount: candidate.zipSizeBytes, countStyle: .file))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                        Button("更新客户端") {
                            updater.downloadAndInstall(candidate)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                    if !candidate.releaseNotes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(candidate.releaseNotes)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(4)
                    }
                }

            case .downloading(let candidate, let progress, let received, let total):
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("正在下载 \(candidate.version.displayString)…")
                            .font(.caption.weight(.medium))
                        Spacer()
                        Button("取消") { updater.cancelActiveOperation() }
                            .controlSize(.mini)
                    }
                    ProgressView(value: progress)
                    HStack {
                        Text("下载中 \(Int(progress * 100))%")
                        Spacer()
                        Text("\(ByteCountFormatter.string(fromByteCount: received, countStyle: .file)) / \(ByteCountFormatter.string(fromByteCount: max(total, received), countStyle: .file))")
                    }
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                }

            case .installing(_, let step):
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(step)
                        .font(.caption)
                        .foregroundStyle(.orange)
                }

            case .failed(let message):
                HStack {
                    Label(message, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                    Spacer()
                    Button("重试") { updater.checkForUpdates() }
                        .controlSize(.small)
                }
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
    }

    @ViewBuilder
    private var controlCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("控制端（Control Plane）", systemImage: "server.rack")
                    .font(.subheadline.weight(.semibold))
                if let st = clusterUpdater.controlStatus {
                    UpdatePhaseBadge(phase: st.phase, progressPercent: st.progressPercent)
                }
                Spacer()
                if clusterUpdater.controlChecking {
                    ProgressView().controlSize(.small)
                } else {
                    Button("检查") {
                        Task { await clusterUpdater.checkControlUpdate(store: store, checkRemote: true) }
                    }
                    .controlSize(.small)
                    .disabled(!store.isConnected || (clusterUpdater.controlStatus?.phase.isActive == true))
                }
                if let st = clusterUpdater.controlStatus,
                   !st.latestVersion.isEmpty,
                   !st.phase.isActive {
                    Button(st.phase == .available ? "更新控制端" : "重新安装") {
                        clusterUpdater.triggerControlUpdate(store: store)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(!store.isConnected)
                }
            }

            if !store.isConnected && clusterUpdater.controlStatus?.phase.isActive != true {
                Text("未连接到控制端，连接后即可在此检查并一键更新。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else if let err = clusterUpdater.controlError {
                Label(err, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            } else if let st = clusterUpdater.controlStatus {
                HStack(spacing: 12) {
                    Text("当前: v\(AppBuildVersion.normalizeVersionString(st.currentVersion))")
                    if !st.platform.isEmpty {
                        Text("平台: \(st.platform)")
                    }
                    if !st.latestVersion.isEmpty {
                        Text("最新: v\(AppBuildVersion.normalizeVersionString(st.latestVersion))")
                    }
                }
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)

                UpdateStatusProgressView(status: st)
            } else {
                Text("点击“检查”获取控制端版本信息。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
    }

    @ViewBuilder
    private var workersCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("工作端（计算节点）", systemImage: "cpu")
                    .font(.subheadline.weight(.semibold))
                if !clusterUpdater.workerLatestVersion.isEmpty {
                    Text("最新: v\(AppBuildVersion.normalizeVersionString(clusterUpdater.workerLatestVersion))")
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }
                Spacer()
                if clusterUpdater.workersChecking {
                    ProgressView().controlSize(.small)
                } else {
                    Button("检查") {
                        Task { await clusterUpdater.checkWorkerUpdates(store: store, checkRemote: true) }
                    }
                    .controlSize(.small)
                    .disabled(!store.isConnected)
                }
                if !clusterUpdater.workerEntries.isEmpty {
                    Button("全部更新") {
                        clusterUpdater.triggerWorkerUpdate(store: store)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(!store.isConnected || clusterUpdater.workerEntries.allSatisfy { !$0.online })
                }
            }

            if let err = clusterUpdater.workersError {
                Label(err, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            }

            if clusterUpdater.workerEntries.isEmpty {
                Text("暂无在线工作节点。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(clusterUpdater.workerEntries) { entry in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 8) {
                            Circle()
                                .fill(entry.online ? Color.green : Color.orange)
                                .frame(width: 7, height: 7)
                            Text(entry.workerId)
                                .font(.caption.weight(.semibold))
                            Text("(\(entry.hostname) · \(entry.platform))")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Spacer()
                            if let st = entry.status {
                                UpdatePhaseBadge(phase: st.phase, progressPercent: st.progressPercent)
                            }
                            Button("更新") {
                                clusterUpdater.triggerWorkerUpdate(store: store, workerIDs: [entry.workerId])
                            }
                            .controlSize(.mini)
                            .disabled(!entry.online || (entry.status?.phase.isActive == true))
                        }

                        Text("当前版本: v\(AppBuildVersion.normalizeVersionString(entry.currentVersion))")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)

                        if let st = entry.status,
                           st.phase != .idle && st.phase != .unspecified {
                            UpdateStatusProgressView(status: st)
                        }
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.04)))
                }
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
    }
}
