import Foundation
import SwiftUI

@MainActor
final class ClusterUpdater: ObservableObject {
    @Published var controlStatus: UpdateStatusDTO?
    @Published var controlChecking: Bool = false
    @Published var controlError: String?

    @Published var workerLatestVersion: String = ""
    @Published var workerLatestCommit: String = ""
    @Published var workerEntries: [WorkerUpdateEntryDTO] = []
    @Published var workersChecking: Bool = false
    @Published var workersError: String?

    private var pollTask: Task<Void, Never>?
    private var expectedControlTarget: String = ""
    private var controlRestartGraceStarted: Date?
    private var pollingEndpointID: String?
    private weak var activeStore: EndpointStore?

    func attach(store: EndpointStore) {
        self.activeStore = store
    }

    var isAnyUpdateActive: Bool {
        if let c = controlStatus, c.phase.isActive { return true }
        return workerEntries.contains { ($0.status?.phase.isActive) == true }
    }

    func checkAll(store: EndpointStore, endpointID: String? = nil, checkRemote: Bool = true) {
        self.activeStore = store
        Task {
            await checkControlUpdate(store: store, endpointID: endpointID, checkRemote: checkRemote)
            await checkWorkerUpdates(store: store, endpointID: endpointID, checkRemote: checkRemote)
            ensurePollingIfNeeded(store: store, endpointID: endpointID)
        }
    }

    func checkControlUpdate(store: EndpointStore, endpointID: String? = nil, checkRemote: Bool = true) async {
        self.activeStore = store
        let epID = endpointID ?? store.selectedEndpointID
        guard let client = store.client(for: epID) else {
            controlError = "尚未连接到控制端"
            return
        }
        controlChecking = true
        if checkRemote { controlError = nil }
        defer { controlChecking = false }

        do {
            let st = try await client.getControlUpdateStatus(checkRemote: checkRemote)
            controlRestartGraceStarted = nil
            if !expectedControlTarget.isEmpty,
               AppBuildVersion.normalizeVersionString(st.currentVersion) == AppBuildVersion.normalizeVersionString(expectedControlTarget) {
                var done = st
                done.phase = .completed
                done.progressPercent = 100
                if done.message.isEmpty {
                    done.message = "更新完成，当前版本 v\(AppBuildVersion.normalizeVersionString(st.currentVersion))"
                }
                controlStatus = done
                expectedControlTarget = ""
                await store.refreshWorkers(endpointID: epID)
            } else {
                controlStatus = st
            }
            controlError = nil
        } catch {
            if isWaitingForControlRestart {
                keepControlRestartingState()
            } else {
                controlError = error.localizedDescription
            }
        }
    }

    func triggerControlUpdate(store: EndpointStore, endpointID: String? = nil, targetVersion: String = "") {
        self.activeStore = store
        let epID = endpointID ?? store.selectedEndpointID
        guard let client = store.client(for: epID) else {
            controlError = "尚未连接到控制端"
            return
        }
        let target = targetVersion.isEmpty ? (controlStatus?.latestVersion ?? "") : targetVersion
        expectedControlTarget = AppBuildVersion.normalizeVersionString(target)
        controlError = nil

        Task {
            do {
                let st = try await client.triggerControlUpdate(targetVersion: target)
                controlStatus = st
                startPolling(store: store, endpointID: epID)
            } catch {
                controlError = error.localizedDescription
                expectedControlTarget = ""
            }
        }
    }

    func checkWorkerUpdates(store: EndpointStore, endpointID: String? = nil, checkRemote: Bool = true) async {
        self.activeStore = store
        let epID = endpointID ?? store.selectedEndpointID
        guard let client = store.client(for: epID) else {
            workersError = "尚未连接到控制端"
            return
        }
        workersChecking = true
        if checkRemote { workersError = nil }
        defer { workersChecking = false }

        do {
            let res = try await client.checkWorkerUpdates(checkRemote: checkRemote)
            if !res.latestVersion.isEmpty {
                workerLatestVersion = res.latestVersion
            }
            if !res.latestCommit.isEmpty {
                workerLatestCommit = res.latestCommit
            }
            workerEntries = res.workers
            workersError = nil
        } catch {
            if !isWaitingForControlRestart {
                workersError = error.localizedDescription
            }
        }
    }

    func triggerWorkerUpdate(store: EndpointStore, endpointID: String? = nil, workerIDs: [String] = [], targetVersion: String = "") {
        self.activeStore = store
        let epID = endpointID ?? store.selectedEndpointID
        guard let client = store.client(for: epID) else {
            workersError = "尚未连接到控制端"
            return
        }
        let target = targetVersion.isEmpty ? workerLatestVersion : targetVersion
        workersError = nil

        Task {
            do {
                let updated = try await client.triggerWorkerUpdate(workerIDs: workerIDs, targetVersion: target)
                mergeWorkerEntries(updated)
                startPolling(store: store, endpointID: epID)
            } catch {
                workersError = error.localizedDescription
            }
        }
    }

    func stopPolling() {
        pollTask?.cancel()
        pollTask = nil
    }

    private func mergeWorkerEntries(_ updated: [WorkerUpdateEntryDTO]) {
        var map = Dictionary(uniqueKeysWithValues: workerEntries.map { ($0.workerId, $0) })
        for entry in updated {
            map[entry.workerId] = entry
        }
        workerEntries = map.values.sorted { $0.workerId < $1.workerId }
    }

    private var isWaitingForControlRestart: Bool {
        if !expectedControlTarget.isEmpty { return true }
        if let p = controlStatus?.phase, p.isActive { return true }
        return false
    }

    private func keepControlRestartingState() {
        let now = Date()
        if controlRestartGraceStarted == nil {
            controlRestartGraceStarted = now
        }
        if let started = controlRestartGraceStarted, now.timeIntervalSince(started) > 120 {
            controlStatus = UpdateStatusDTO(
                phase: .failed,
                currentVersion: controlStatus?.currentVersion ?? "",
                targetVersion: expectedControlTarget,
                latestVersion: expectedControlTarget,
                platform: controlStatus?.platform ?? "",
                progressPercent: 0,
                message: "等待控制端重启超时",
                error: "控制端在 120 秒内未恢复连接，请检查服务进程状态。"
            )
            expectedControlTarget = ""
            controlRestartGraceStarted = nil
            return
        }
        var cur = controlStatus ?? UpdateStatusDTO()
        cur.phase = .updating
        cur.progressPercent = 100
        cur.message = "正在重启控制端，等待重新连接…"
        controlStatus = cur
        controlError = nil
    }

    private func ensurePollingIfNeeded(store: EndpointStore, endpointID: String? = nil) {
        if isAnyUpdateActive {
            startPolling(store: store, endpointID: endpointID)
        }
    }

    private func startPolling(store: EndpointStore, endpointID: String? = nil) {
        let epID = endpointID ?? store.selectedEndpointID
        if pollTask != nil && pollingEndpointID == epID { return }
        pollTask?.cancel()
        pollingEndpointID = epID
        pollTask = Task { [weak self] in
            guard let self else { return }
            defer { self.pollTask = nil }
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 800_000_000)
                if Task.isCancelled { break }
                guard let client = store.client(for: epID) else { break }

                var stillActive = false

                // Poll control plane status
                if self.isWaitingForControlRestart {
                    do {
                        let st = try await client.getControlUpdateStatus(checkRemote: false)
                        self.controlRestartGraceStarted = nil
                        if !self.expectedControlTarget.isEmpty,
                           AppBuildVersion.normalizeVersionString(st.currentVersion) == AppBuildVersion.normalizeVersionString(self.expectedControlTarget) {
                            var done = st
                            done.phase = .completed
                            done.progressPercent = 100
                            done.message = "更新完成，当前版本 v\(AppBuildVersion.normalizeVersionString(st.currentVersion))"
                            self.controlStatus = done
                            self.expectedControlTarget = ""
                            await store.refreshWorkers(endpointID: epID)
                        } else {
                            self.controlStatus = st
                            if st.phase == .completed || st.phase == .failed {
                                self.expectedControlTarget = ""
                                if st.phase == .completed {
                                    await store.refreshWorkers(endpointID: epID)
                                }
                            } else if st.phase.isActive {
                                stillActive = true
                            }
                        }
                        self.controlError = nil
                    } catch {
                        self.keepControlRestartingState()
                        if self.controlStatus?.phase.isActive == true {
                            stillActive = true
                        }
                    }
                }

                // Poll worker update statuses
                if self.workerEntries.contains(where: { ($0.status?.phase.isActive) == true }) {
                    do {
                        let res = try await client.checkWorkerUpdates(checkRemote: false)
                        if !res.latestVersion.isEmpty {
                            self.workerLatestVersion = res.latestVersion
                        }
                        let hadActive = self.workerEntries.contains { ($0.status?.phase.isActive) == true }
                        self.workerEntries = res.workers
                        let nowActive = res.workers.contains { ($0.status?.phase.isActive) == true }
                        if nowActive {
                            stillActive = true
                        } else if hadActive {
                            await store.refreshWorkers(endpointID: epID)
                        }
                    } catch {
                        stillActive = true
                    }
                }

                if !stillActive {
                    break
                }
            }
        }
    }
}

/// Pure UI decisions for control-plane / worker updates. The control plane decides which
/// version is latest and reports it; the client compares it with the installed version using the
/// same semantic-version rules (never string comparison) and decides what to offer.
enum ClusterUpdateDecision {
    /// Whether `latest` (as reported by the control plane) is strictly newer than `current`.
    static func updateAvailable(current: String, latest: String) -> Bool {
        let cur = current.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cur.isEmpty else { return false }
        return AppBuildVersion.isVersionString(latest, newerThan: cur)
    }

    /// Control-plane button title: "更新控制端" only when latest > current, otherwise "重新安装".
    static func controlButtonTitle(current: String, latest: String) -> String {
        updateAvailable(current: current, latest: latest) ? "更新控制端" : "重新安装"
    }

    /// Whether any online worker is older than the latest worker release reported by the control plane.
    static func anyWorkerOutdated(_ entries: [WorkerUpdateEntryDTO], latest: String) -> Bool {
        entries.contains { entry in
            guard entry.online else { return false }
            let cur = entry.currentVersion.isEmpty ? (entry.status?.currentVersion ?? "") : entry.currentVersion
            return updateAvailable(current: cur, latest: latest)
        }
    }
}

struct UpdatePhaseBadge: View {
    let phase: UpdatePhaseDTO
    let progressPercent: Double

    var body: some View {
        HStack(spacing: 4) {
            Circle()
                .fill(color)
                .frame(width: 6, height: 6)
            Text(label)
                .font(.caption.weight(.medium))
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 2)
        .background(Capsule().fill(color.opacity(0.14)))
        .foregroundStyle(color)
    }

    private var label: String {
        switch phase {
        case .downloading:
            return progressPercent > 0 ? "下载中 \(Int(progressPercent.rounded()))%" : "下载中"
        case .updating:
            return "更新中"
        case .completed:
            return "更新完成"
        case .failed:
            return "更新失败"
        case .available:
            return "可更新"
        case .checking:
            return "检查中"
        case .idle, .unspecified:
            return "已是最新"
        }
    }

    private var color: Color {
        switch phase {
        case .downloading, .available, .checking: return .blue
        case .updating: return .orange
        case .completed: return .green
        case .failed: return .red
        case .idle, .unspecified: return .secondary
        }
    }
}

struct UpdateStatusProgressView: View {
    let status: UpdateStatusDTO

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            switch status.phase {
            case .downloading:
                ProgressView(value: min(max(status.progressPercent / 100.0, 0), 1))
                HStack {
                    Text(status.message.isEmpty ? "正在下载…" : status.message)
                    Spacer()
                    if status.totalBytes > 0 {
                        Text("\(ByteCountFormatter.string(fromByteCount: status.downloadedBytes, countStyle: .file)) / \(ByteCountFormatter.string(fromByteCount: max(status.totalBytes, status.downloadedBytes), countStyle: .file))")
                    } else {
                        Text("\(Int(status.progressPercent.rounded()))%")
                    }
                }
                .font(.caption2)
                .foregroundStyle(.secondary)

            case .updating:
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(status.message.isEmpty ? "更新中，正在替换并重启…" : status.message)
                        .font(.caption)
                        .foregroundStyle(.orange)
                }

            case .completed:
                Label(
                    status.message.isEmpty ? "更新完成" : status.message,
                    systemImage: "checkmark.circle.fill"
                )
                .font(.caption)
                .foregroundStyle(.green)

            case .failed:
                VStack(alignment: .leading, spacing: 2) {
                    Label(
                        status.message.isEmpty ? "更新失败" : status.message,
                        systemImage: "exclamationmark.triangle.fill"
                    )
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.red)
                    if !status.error.isEmpty {
                        Text(status.error)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }

            default:
                if !status.message.isEmpty {
                    Text(status.message)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}
