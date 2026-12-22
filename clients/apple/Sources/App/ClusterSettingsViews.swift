import SwiftUI

/// The enclosing ForEach gives each control or worker its own disclosure state.
struct ClusterNodeRow<Summary: View, Action: View, Details: View>: View {
    @ViewBuilder let summary: () -> Summary
    @ViewBuilder let action: () -> Action
    @ViewBuilder let details: () -> Details
    @State private var isExpanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                summary()
                Spacer(minLength: 0)
                action().fixedSize()
                Button {
                    isExpanded.toggle()
                } label: {
                    HStack(spacing: 3) {
                        Text(isExpanded ? "收起" : "详细")
                        Image(systemName: isExpanded ? "chevron.up" : "chevron.down").imageScale(.small)
                    }
                }
                .buttonStyle(.borderless)
                .fixedSize()
            }
            if isExpanded {
                VStack(alignment: .leading, spacing: 5) { details() }
                    .padding(.leading, 28)
                    .textSelection(.enabled)
            }
        }
        .padding(.vertical, 3)
    }
}

struct ClusterVersionAction: View {
    let version: ClusterVersion
    let status: UpdateStatusDTO?
    let update: (String) -> Void

    var body: some View {
        if let status, status.phase.isActive {
            if status.phase == .downloading && status.progressPercent > 0 {
                Text("下载中 \(Int(status.progressPercent.rounded()))%").font(.callout)
            } else {
                Text(status.phase == .checking ? "检查中…" : "更新中…").font(.callout).foregroundStyle(.secondary)
            }
        } else if let target = version.updateTarget {
            if status?.phase == .failed {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red).accessibilityLabel("更新失败")
            }
            Button("更新至 v\(target)") { update(target) }
                .buttonStyle(.borderedProminent)
        } else if status?.phase == .failed {
            Text("检查失败").font(.callout).foregroundStyle(.red)
        } else {
            Text(version.isUpToDate ? "当前是最新版本" : "版本未知").font(.callout).foregroundStyle(.secondary)
        }
    }
}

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

        VStack(alignment: .leading, spacing: 8) {
            if rows.isEmpty {
                if !ready {
                    Text(connecting ? "正在连接控制层…" : "未连接控制层").foregroundStyle(.secondary)
                } else if updates.pendingAction == .check {
                    Text("正在查询工作节点…").foregroundStyle(.secondary)
                } else {
                    ClusterNodeRow {
                        Label(updates.checkError == nil ? "暂无工作节点" : "工作节点查询失败", systemImage: "square.stack.3d.up")
                            .foregroundStyle(.secondary)
                    } action: {
                        EmptyView()
                    } details: {
                        if let error = updates.checkError {
                            Text(error).foregroundStyle(.red)
                        } else {
                            Text("可在节点机器上运行：\n./bin/harnessd worker --control-url \(endpoint.baseURL)")
                                .font(.callout).foregroundStyle(.secondary)
                        }
                    }
                }
            } else {
                if ready && rows.count > 1 {
                    Text("\(rows.filter(\.online).count)/\(rows.count) 在线").foregroundStyle(.secondary)
                }
                ForEach(rows) { row in
                    if rows.count > 1 { Divider() }
                    workerRow(row, ready: ready)
                }
            }
        }
        .controlSize(.small)
        .task(id: ready) {
            if ready { perform(.check) }
        }
    }

    private func perform(_ action: EndpointWorkerUpdates.Action) {
        clusterUpdater.performWorkerAction(action, store: store, endpointID: endpoint.id)
    }

    private func workerRow(_ row: EndpointWorkerUpdates.Row, ready: Bool) -> some View {
        let w = row.worker
        let online = ready && row.online
        let version = ClusterVersion(worker: row, latestVersion: updates.latestVersion)
        let status = updates.displayStatus(for: row)
        return ClusterNodeRow {
            Image(systemName: "square.stack.3d.up")
                .foregroundStyle(online ? Color.green : Color.gray).accessibilityHidden(true)
            Text(row.id).fontWeight(.medium).lineLimit(1).truncationMode(.middle).help(row.id)
            Text(online ? "在线" : "离线").foregroundStyle(.secondary).fixedSize()
            if let current = version.current {
                Text("v\(current)").font(.callout).foregroundStyle(.secondary).lineLimit(1)
            }
        } action: {
            if online {
                if updates.pendingAction == .check {
                    Text("检查中…").foregroundStyle(.secondary)
                } else if case .update(let id, _) = updates.pendingAction, id == row.id {
                    Text("更新中…").foregroundStyle(.secondary)
                } else if updates.checkError != nil {
                    Text("检查失败").foregroundStyle(.red)
                } else {
                    ClusterVersionAction(version: version, status: status) { target in
                        perform(.update(workerID: row.id, target: target))
                    }
                    .disabled(updates.pendingAction != nil)
                }
            }
        } details: {
            if let error = updates.checkError, ready { Text(error).font(.caption).foregroundStyle(.red) }
            HStack(spacing: 10) {
                let hostname = w?.hostname ?? row.entry?.hostname ?? ""
                if !hostname.isEmpty { Text(hostname) }
                let os = w?.os ?? row.entry?.os ?? ""
                let arch = w?.arch ?? row.entry?.arch ?? ""
                if !os.isEmpty || !arch.isEmpty { Text("\(os)/\(arch)") }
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
            if let status, status.phase.isActive || status.phase == .failed {
                UpdateStatusProgressView(status: status)
            }
        }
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
