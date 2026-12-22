import Foundation
import SwiftUI

@MainActor
final class ClusterUpdater: ObservableObject {
    @Published private(set) var controlStatuses: [String: UpdateStatusDTO] = [:]
    private var controlTasks: [String: Task<Void, Never>] = [:]

    @Published private(set) var workerUpdates: [String: EndpointWorkerUpdates] = [:]
    private var workerTasks: [String: Task<Void, Never>] = [:]

    func forgetControl(_ endpointID: String) {
        controlTasks.removeValue(forKey: endpointID)?.cancel()
        controlStatuses.removeValue(forKey: endpointID)
        workerTasks.removeValue(forKey: endpointID)?.cancel()
        workerUpdates.removeValue(forKey: endpointID)
    }

    // Each endpoint owns its request and subsequent polling, independent of the worker selection.
    func checkControlUpdate(store: EndpointStore, endpointID: String, updateTo target: String? = nil) {
        guard let client = store.client(for: endpointID) else { return }
        if let target {
            let version = ControlVersion(status: controlStatuses[endpointID], buildVersion: store.systemInfo(for: endpointID)?.buildVersion ?? "")
            guard controlTasks[endpointID] == nil, version.updateTarget == target else { return }
        } else {
            // A reconnect can replace an in-flight check, never an installation.
            if let phase = controlStatuses[endpointID]?.phase, phase == .downloading || phase == .updating { return }
            controlTasks[endpointID]?.cancel()
        }

        var status = controlStatuses[endpointID] ?? UpdateStatusDTO()
        status.phase = target == nil ? .checking : .downloading
        status.progressPercent = 0
        status.error = ""
        controlStatuses[endpointID] = status
        controlTasks[endpointID] = Task { [weak store] in
            defer { if !Task.isCancelled { controlTasks[endpointID] = nil } }
            do {
                if let target {
                    status = try await client.triggerControlUpdate(targetVersion: target)
                } else {
                    status = try await client.getControlUpdateStatus(checkRemote: true)
                }
                try Task.checkCancellation()
                let installing = target != nil || status.phase.isActive
                let expected = target ?? status.targetVersion
                var disconnectedSince: Date?
                while status.phase.isActive {
                    controlStatuses[endpointID] = status
                    try await Task.sleep(nanoseconds: 2_000_000_000)
                    do {
                        status = try await client.getControlUpdateStatus(checkRemote: false)
                        disconnectedSince = nil
                    } catch {
                        // The control process normally disappears briefly while replacing itself.
                        let since = disconnectedSince ?? Date()
                        disconnectedSince = since
                        if Date().timeIntervalSince(since) >= 120 {
                            status.phase = .failed
                            status.error = "控制层在 120 秒内未恢复连接，请检查服务进程状态。"
                        } else {
                            status.phase = .updating
                            status.progressPercent = 100
                        }
                    }
                    try Task.checkCancellation()
                    if status.latestVersion.isEmpty { status.latestVersion = expected }
                }
                controlStatuses[endpointID] = status
                if installing && status.phase != .failed {
                    await store?.refreshWorkers(endpointID: endpointID)
                }
            } catch {
                guard !Task.isCancelled else { return }
                status.phase = .failed
                status.error = error.localizedDescription
                if target == nil { status.latestVersion = "" }
                controlStatuses[endpointID] = status
            }
        }
    }

    enum WorkerAction {
        case check
        case update(workerIDs: [String])
    }

    func performWorkerAction(_ action: WorkerAction, store: EndpointStore, endpointID: String) {
        guard let client = store.client(for: endpointID) else { return }
        var updates = workerUpdates[endpointID] ?? EndpointWorkerUpdates()
        guard !updates.isBusy else { return }

        // Replace only this endpoint's progress poll. A late poll must not overwrite a new request.
        workerTasks[endpointID]?.cancel()
        updates.isBusy = true
        updates.error = nil
        workerUpdates[endpointID] = updates
        workerTasks[endpointID] = Task { [weak store] in
            defer { if !Task.isCancelled { workerTasks[endpointID] = nil } }
            do {
                switch action {
                case .check:
                    await store?.refreshWorkers(endpointID: endpointID)
                    try Task.checkCancellation()
                    updates.apply(try await client.checkWorkerUpdates(checkRemote: true))
                case .update(let workerIDs):
                    let result = try await client.triggerWorkerUpdate(workerIDs: workerIDs, targetVersion: updates.latestVersion)
                    updates.merge(result)
                }
            } catch {
                if controlStatuses[endpointID]?.phase != .updating {
                    updates.error = error.localizedDescription
                }
            }
            guard !Task.isCancelled else { return }
            guard store?.client(for: endpointID) === client else {
                workerUpdates[endpointID] = nil
                if let store { performWorkerAction(.check, store: store, endpointID: endpointID) }
                return
            }
            updates.isBusy = false
            workerUpdates[endpointID] = updates

            while updates.hasActiveUpdates {
                try? await Task.sleep(nanoseconds: 800_000_000)
                guard !Task.isCancelled, let client = store?.client(for: endpointID) else { return }
                do {
                    let result = try await client.checkWorkerUpdates(checkRemote: false)
                    guard !Task.isCancelled, store?.client(for: endpointID) === client else { return }
                    updates.apply(result)
                    workerUpdates[endpointID] = updates
                    if !updates.hasActiveUpdates { await store?.refreshWorkers(endpointID: endpointID) }
                } catch {
                    // The control layer may briefly disconnect during its own update.
                    continue
                }
            }
        }
    }
}

/// Pure UI decisions for worker updates. The control plane decides which
/// version is latest and reports it; the client compares it with the installed version using the
/// same semantic-version rules (never string comparison) and decides what to offer.
enum ClusterUpdateDecision {
    /// Whether `latest` (as reported by the control plane) is strictly newer than `current`.
    static func updateAvailable(current: String, latest: String) -> Bool {
        let cur = current.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cur.isEmpty else { return false }
        return AppBuildVersion.isVersionString(latest, newerThan: cur)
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
