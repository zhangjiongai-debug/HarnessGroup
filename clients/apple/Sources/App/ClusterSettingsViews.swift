import SwiftUI

struct EndpointWorkersView: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater
    let endpoint: EndpointConfig

    private var updates: EndpointWorkerUpdates {
        clusterUpdater.workerUpdates[endpoint.id] ?? EndpointWorkerUpdates()
    }

    var body: some View {
        let connecting = store.isEndpointConnecting(endpoint.id)
        let ready = store.isEndpointConnected(endpoint.id) && !connecting
        let rows = updates.rows(for: store.workers(for: endpoint.id))
        let multiple = rows.count > 1

        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                if rows.isEmpty {
                    Image(systemName: "square.stack.3d.up").foregroundStyle(.gray).accessibilityHidden(true)
                } else if !multiple, let row = rows.first {
                    workerTitle(row.id, online: ready && row.online)
                }
                if ready {
                    Text("\(rows.filter(\.online).count)/\(rows.count) 在线").foregroundStyle(.secondary)
                    if !updates.latestVersion.isEmpty {
                        Text("· 最新版本 v\(AppBuildVersion.normalizeVersionString(updates.latestVersion))")
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if updates.isBusy {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("检查更新") { perform(.check) }
                    }
                    Button("全部更新") { perform(.update(workerIDs: [])) }
                        .buttonStyle(.borderedProminent)
                        .help("仅更新「\(endpoint.name)」下的工作节点")
                        .disabled(updates.isBusy || updates.hasActiveUpdates || !canUpdateAll)
                } else {
                    Text(connecting ? "正在连接控制层…" : "未连接控制层").foregroundStyle(.secondary)
                }
            }
            .controlSize(.small)

            if ready {
                if let error = updates.error {
                    Label(error, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.red)
                }
                if rows.isEmpty && !updates.isBusy {
                    Text("暂无工作节点。可在节点机器上运行：\n./bin/harnessd worker --control-url \(endpoint.baseURL)")
                        .font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                }
                ForEach(rows) { row in
                    if multiple { Divider() }
                    workerRow(row, showTitle: multiple)
                }
            } else if multiple {
                ForEach(rows) { row in
                    workerTitle(row.id, online: false)
                }
            }
        }
        .padding(.vertical, 4)
        .task(id: ready) {
            if ready { perform(.check) }
        }
    }

    private var canUpdateAll: Bool {
        if updates.latestVersion.isEmpty { return updates.entries.contains(where: \.online) }
        return ClusterUpdateDecision.anyWorkerOutdated(updates.entries, latest: updates.latestVersion)
    }

    private func perform(_ action: ClusterUpdater.WorkerAction) {
        clusterUpdater.performWorkerAction(action, store: store, endpointID: endpoint.id)
    }

    private func workerTitle(_ name: String, online: Bool) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "square.stack.3d.up")
                .foregroundStyle(online ? Color.green : Color.gray)
                .accessibilityLabel(online ? "在线" : "离线")
            Text(name).fontWeight(.medium).lineLimit(1).truncationMode(.middle).help(name)
        }
    }

    @ViewBuilder private func workerRow(_ row: EndpointWorkerUpdates.Row, showTitle: Bool) -> some View {
        let w = row.worker
        let status = row.entry?.status ?? w?.updateStatus
        let version = (row.entry?.currentVersion.isEmpty == false ? row.entry?.currentVersion : w?.version) ?? ""
        let details = HStack(spacing: 10) {
            if let w, !w.hostname.isEmpty { Text(w.hostname) }
            let os = w?.os ?? row.entry?.os ?? ""
            let arch = w?.arch ?? row.entry?.arch ?? ""
            if !os.isEmpty || !arch.isEmpty { Text("\(os)/\(arch)") }
            if !version.isEmpty { Text("v\(AppBuildVersion.normalizeVersionString(version))") }
            if let w { Text("槽位 \(w.activeRuns)/\(w.maxConcurrency)") }
        }
        .font(.callout).foregroundStyle(.secondary)
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 8) {
                if showTitle {
                    workerTitle(row.id, online: row.online)
                } else {
                    details
                }
                Spacer()
                if let status, status.phase != .idle && status.phase != .unspecified {
                    UpdatePhaseBadge(phase: status.phase, progressPercent: status.progressPercent)
                }
                let latest = status?.latestVersion ?? ""
                let workerLatest = latest.isEmpty ? updates.latestVersion : latest
                let outdated = ClusterUpdateDecision.updateAvailable(current: version, latest: workerLatest)
                Button(outdated || workerLatest.isEmpty ? "更新" : "重新安装") {
                    perform(.update(workerIDs: [row.id]))
                }
                .controlSize(.small)
                .disabled(!row.online || updates.isBusy || status?.phase.isActive == true)
            }
            if showTitle { details }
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
            Text("仅更新 macOS 客户端；控制层与工作节点的版本更新请在「设置 → 控制层」中管理。")
        }
    }
}
