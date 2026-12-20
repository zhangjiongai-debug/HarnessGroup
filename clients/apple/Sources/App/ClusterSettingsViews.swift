import SwiftUI

// Settings panes that gather control-plane management, worker-node management and
// version updates, which used to live on the main workbench.

struct ControlUpdateSettingsSection: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater

    var body: some View {
        Section {
            HStack(spacing: 10) {
                Label("控制端", systemImage: "server.rack").fontWeight(.medium)
                if let st = clusterUpdater.controlStatus {
                    UpdatePhaseBadge(phase: st.phase, progressPercent: st.progressPercent)
                }
                Spacer()
                if clusterUpdater.controlChecking {
                    ProgressView().controlSize(.small)
                } else {
                    Button("检查更新") {
                        Task { await clusterUpdater.checkControlUpdate(store: store, checkRemote: true) }
                    }
                    .disabled(!store.isConnected || clusterUpdater.controlStatus?.phase.isActive == true)
                }
                if let st = clusterUpdater.controlStatus, !st.latestVersion.isEmpty, !st.phase.isActive {
                    Button(ClusterUpdateDecision.controlButtonTitle(current: st.currentVersion, latest: st.latestVersion)) {
                        clusterUpdater.triggerControlUpdate(store: store)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(!store.isConnected)
                }
            }
            if !store.isConnected && clusterUpdater.controlStatus?.phase.isActive != true {
                Text("未连接到控制端，连接后即可检查并一键更新。").foregroundStyle(.secondary)
            } else if let err = clusterUpdater.controlError {
                Label(err, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.red)
            } else if let st = clusterUpdater.controlStatus {
                LabeledContent("当前版本", value: "v\(AppBuildVersion.normalizeVersionString(st.currentVersion))")
                if !st.latestVersion.isEmpty {
                    LabeledContent("最新版本", value: "v\(AppBuildVersion.normalizeVersionString(st.latestVersion))")
                }
                if !st.platform.isEmpty {
                    LabeledContent("平台", value: st.platform)
                }
                if st.phase != .idle && st.phase != .unspecified {
                    UpdateStatusProgressView(status: st)
                }
            } else {
                Text("点击“检查更新”获取控制端版本信息。").foregroundStyle(.secondary)
            }
        } header: {
            Text("控制端版本更新")
        } footer: {
            Text("更新时控制端会下载新版本、校验后替换并自动重启，重启期间会自动重连。")
        }
        .task(id: store.selectedEndpointID + "\(store.isConnected)") {
            if store.isConnected {
                await clusterUpdater.checkControlUpdate(store: store, checkRemote: true)
            }
        }
    }
}

struct WorkerSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater

    private struct Row: Identifiable {
        let id: String
        let worker: WorkerNodeInfoDTO?
        let entry: WorkerUpdateEntryDTO?
    }

    private var rows: [Row] {
        var ids = store.workers.map(\.workerId)
        for e in clusterUpdater.workerEntries where !ids.contains(e.workerId) { ids.append(e.workerId) }
        if !store.targetWorkerID.isEmpty && !ids.contains(store.targetWorkerID) { ids.append(store.targetWorkerID) }
        return ids.sorted().map { id in
            Row(
                id: id,
                worker: store.workers.first { $0.workerId == id },
                entry: clusterUpdater.workerEntries.first { $0.workerId == id })
        }
    }

    var body: some View {
        Form {
            Section {
                Picker("调度策略", selection: $store.targetWorkerID) {
                    Text("自动调度").tag("")
                    ForEach(rows) { row in
                        let online = row.worker?.online ?? row.entry?.online ?? false
                        Text(row.id + (online ? "" : "（离线）")).tag(row.id)
                    }
                }
            } header: {
                Text("任务调度")
            } footer: {
                Text("自动调度由控制端把任务分配给可用的工作节点；指定节点后，之后提交的任务只发送到该节点。")
            }

            Section {
                HStack {
                    Text("在线节点 \(store.workers.filter(\.online).count) 个").foregroundStyle(.secondary)
                    if !clusterUpdater.workerLatestVersion.isEmpty {
                        Text("· 最新版本 v\(AppBuildVersion.normalizeVersionString(clusterUpdater.workerLatestVersion))")
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if clusterUpdater.workersChecking {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("检查更新") {
                            Task {
                                await store.refreshWorkers()
                                await clusterUpdater.checkWorkerUpdates(store: store, checkRemote: true)
                            }
                        }
                        .disabled(!store.isConnected)
                    }
                    Button("全部更新") {
                        clusterUpdater.triggerWorkerUpdate(store: store)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(
                        !store.isConnected || clusterUpdater.workerEntries.isEmpty
                            || clusterUpdater.workerEntries.allSatisfy { !$0.online }
                            || (!clusterUpdater.workerLatestVersion.isEmpty
                                && !ClusterUpdateDecision.anyWorkerOutdated(
                                    clusterUpdater.workerEntries, latest: clusterUpdater.workerLatestVersion)))
                }
                if let err = clusterUpdater.workersError {
                    Label(err, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.red)
                }
                if !store.isConnected {
                    Text("未连接到控制端。").foregroundStyle(.secondary)
                } else if rows.isEmpty {
                    Text("暂无工作节点。可在节点机器上运行：\n./bin/harnessd worker --control-url \(store.currentEndpoint.baseURL)")
                        .foregroundStyle(.secondary).textSelection(.enabled)
                }
                ForEach(rows) { row in workerRow(row) }
            } header: {
                Text("工作节点")
            }
        }
        .formStyle(.grouped)
        .task(id: store.selectedEndpointID + "\(store.isConnected)") {
            if store.isConnected {
                await store.refreshWorkers()
                await clusterUpdater.checkWorkerUpdates(store: store, checkRemote: true)
            }
        }
    }

    @ViewBuilder private func workerRow(_ row: Row) -> some View {
        let w = row.worker
        let online = w?.online ?? row.entry?.online ?? false
        let status = row.entry?.status ?? w?.updateStatus
        let version = (row.entry?.currentVersion.isEmpty == false ? row.entry?.currentVersion : w?.version) ?? ""
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 8) {
                Circle().fill(online ? Color.green : Color.gray).frame(width: 7, height: 7)
                Text(row.id).fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                Spacer()
                if let status, status.phase != .idle && status.phase != .unspecified {
                    UpdatePhaseBadge(phase: status.phase, progressPercent: status.progressPercent)
                }
                let workerLatest = (status?.latestVersion.isEmpty == false ? status!.latestVersion : clusterUpdater.workerLatestVersion)
                let outdated = ClusterUpdateDecision.updateAvailable(current: version, latest: workerLatest)
                Button(outdated || workerLatest.isEmpty ? "更新" : "重新安装") {
                    clusterUpdater.triggerWorkerUpdate(store: store, workerIDs: [row.id])
                }
                .controlSize(.small)
                .disabled(!online || status?.phase.isActive == true)
            }
            HStack(spacing: 10) {
                if let w, !w.hostname.isEmpty { Text(w.hostname) }
                let os = w?.os ?? row.entry?.os ?? ""
                let arch = w?.arch ?? row.entry?.arch ?? ""
                if !os.isEmpty || !arch.isEmpty { Text("\(os)/\(arch)") }
                if !version.isEmpty { Text("v\(AppBuildVersion.normalizeVersionString(version))") }
                if let w { Text("槽位 \(w.activeRuns)/\(w.maxConcurrency)") }
            }
            .font(.callout).foregroundStyle(.secondary)
            if let w, !w.labels.isEmpty {
                Text(w.labels.map { "\($0.key)=\($0.value)" }.sorted().joined(separator: ", "))
                    .font(.caption.monospaced()).foregroundStyle(.blue)
            }
            if let sb = w?.sandboxCapabilities, !sb.backend.isEmpty {
                HStack(spacing: 8) {
                    Label(sb.backendDisplayName, systemImage: sb.filesystemIsolation ? "checkmark.shield" : "exclamationmark.shield")
                        .foregroundStyle(sb.filesystemIsolation ? Color.green : Color.orange)
                    Text("文件\(sb.filesystemIsolation ? "✓" : "✗")")
                        .foregroundStyle(sb.filesystemIsolation ? Color.secondary : Color.orange)
                    Text("网络\(sb.networkIsolation ? "✓" : "✗")")
                        .foregroundStyle(sb.networkIsolation ? Color.secondary : Color.orange)
                }
                .font(.caption)
                if !sb.detail.isEmpty {
                    Text(sb.detail).font(.caption2).foregroundStyle(.secondary)
                }
            }
            if let br = w?.browserCapabilities {
                HStack(spacing: 6) {
                    Label(
                        br.available ? "浏览器就绪（\(br.executableName)）" : "未检测到浏览器",
                        systemImage: br.available ? "globe" : "globe.badge.chevron.backward"
                    )
                    .foregroundStyle(br.available ? Color.secondary : Color.orange)
                }
                .font(.caption)
            }
            if let status, status.phase != .idle && status.phase != .unspecified {
                UpdateStatusProgressView(status: status)
            }
        }
        .padding(.vertical, 3)
    }
}

struct ClientUpdateSettingsSection: View {
    @EnvironmentObject private var updater: AppUpdater

    var body: some View {
        Section {
            LabeledContent("客户端版本", value: updater.currentVersion.displayString)
            switch updater.state {
            case .idle:
                Button("检查更新…") { updater.checkForUpdates() }
            case .checking:
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("正在查询最新版本…").foregroundStyle(.secondary)
                }
            case .upToDate(let latest):
                HStack {
                    Label("当前已是最新版本", systemImage: "checkmark.seal.fill").foregroundStyle(.green)
                    if let latest { Text("（最新 \(latest.version.displayString)）").foregroundStyle(.secondary) }
                    Spacer()
                    Button("重新检查") { updater.checkForUpdates() }
                }
            case .updateAvailable(let candidate):
                HStack {
                    Label("发现新版本: \(candidate.version.displayString)", systemImage: "sparkles")
                        .foregroundStyle(.blue)
                    Spacer()
                    Button("更新客户端") { updater.downloadAndInstall(candidate) }
                        .buttonStyle(.borderedProminent)
                }
            case .downloading(let candidate, let progress, let received, let total):
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("正在下载 \(candidate.version.displayString)…")
                        Spacer()
                        Button("取消") { updater.cancelActiveOperation() }.controlSize(.small)
                    }
                    ProgressView(value: progress)
                    HStack {
                        Text("下载中 \(Int(progress * 100))%")
                        Spacer()
                        Text(
                            "\(ByteCountFormatter.string(fromByteCount: received, countStyle: .file)) / \(ByteCountFormatter.string(fromByteCount: max(total, received), countStyle: .file))"
                        )
                    }
                    .font(.caption).foregroundStyle(.secondary)
                }
            case .installing(_, let step):
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(step).foregroundStyle(.orange)
                }
            case .failed(let message):
                HStack {
                    Label(message, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.red)
                    Spacer()
                    Button("重试") { updater.checkForUpdates() }
                }
            }
        } header: {
            Text("客户端版本更新")
        } footer: {
            Text("仅更新 macOS 客户端；控制端与工作端的版本更新请在“控制层”和“工作节点”中管理。")
        }
    }
}
