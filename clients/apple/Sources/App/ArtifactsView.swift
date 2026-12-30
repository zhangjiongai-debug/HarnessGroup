import SwiftUI

struct ArtifactsView: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var files: [ArtifactDTO] = []
    @State private var error: String?
    @State private var loading = true
    @State private var refresh = UUID()

    private var projectLimit: String {
        let configured = Int64(store.currentProject?.defaultPolicy?.maxArtifactBytes ?? "") ?? 0
        let bytes = configured > 0 ? min(configured, 2 << 30) : 512 << 20
        if bytes % (1 << 20) == 0 { return "\(bytes >> 20) MiB" }
        return "\(bytes) 字节"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("会话产物").font(.headline)
                Spacer()
                Button { refresh = UUID() } label: { Image(systemName: "arrow.clockwise") }
                    .buttonStyle(.plain).help("刷新列表")
            }
            if store.currentProject?.defaultRepoUrl.isEmpty == true {
                Text("临时工作区每轮结束后清理。编辑工具写入的普通文件和 outputs/ 内的交付文件会上传。隐藏文件、链接和常见密钥文件除外。")
                    .font(.callout).foregroundStyle(.secondary)
            }
            Text("项目单文件上限 \(projectLimit)，默认保留 7 天。复制引用到对话中，可在到期前继续读取。下载中断后，选回同一目录即可续传。")
                .font(.callout).foregroundStyle(.secondary)
            if let error {
                Text(error).foregroundStyle(.red)
            } else if loading {
                ProgressView().controlSize(.small)
            } else if files.isEmpty {
                Text("暂无可续用文件").foregroundStyle(.secondary)
            }
            if let client = store.activeClient {
                ForEach(files) { item in
                    Divider()
                    ArtifactRow(
                        client: client,
                        sessionID: store.selectedSessionID,
                        preferredWorkerID: store.targetWorkerID,
                        quicDirectEnabled: store.isQuicDirectEnabled(for: store.selectedEndpointID),
                        item: item
                    ) { refresh = UUID() }
                }
            }
        }
        .task(id: "\(store.activeSessionDetail?.summary?.updatedAtUnixMs ?? 0)/\(store.activeRunID)/\(refresh)") {
            guard let client = store.activeClient, !store.selectedSessionID.isEmpty else {
                loading = false
                return
            }
            do {
                let items = try await client.listArtifacts(sessionID: store.selectedSessionID)
                try Task.checkCancellation()
                files = items
                error = nil
            } catch let failure {
                guard !Task.isCancelled else { return }
                error = failure.localizedDescription
            }
            loading = false
        }
    }
}

private struct ArtifactRow: View {
    @EnvironmentObject private var store: EndpointStore
    let client: HarnessConnectClient
    let sessionID: String
    let preferredWorkerID: String
    let quicDirectEnabled: Bool
    let item: ArtifactDTO
    let refresh: () -> Void
    @State private var extending = false
    @State private var download: Task<Void, Never>?
    @State private var destination: URL?
    @State private var received: Int64 = 0
    @State private var transportMode: String = ""
    @State private var status: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(item.filename).font(.callout.weight(.medium)).textSelection(.enabled)
            Text("\(ByteCountFormatter.string(fromByteCount: item.sizeBytes, countStyle: .file)) · Run \(item.runId.prefix(8))")
                .help("Run \(item.runId)\nSHA-256 \(item.sha256)")
            Text("\(item.expiry.formatted(date: .abbreviated, time: .shortened)) 到期")
                .foregroundStyle(.secondary)
            if download != nil {
                HStack(spacing: 6) {
                    ProgressView(value: Double(received), total: Double(max(1, item.sizeBytes)))
                    if !transportMode.isEmpty {
                        let isDirect = transportMode == "nat_punch" || transportMode == "quic"
                        let label = transportMode == "nat_punch" ? "NAT 打洞直连" : (transportMode == "quic" ? "QUIC 直连" : "Control 中转")
                        Text(label)
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(isDirect ? Color.green : Color.secondary)
                    }
                }
            }
            HStack {
                Button("复制引用") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(item.reference, forType: .string)
                }.help(item.reference)
                Button("延长 7 天") {
                    extending = true
                    Task { @MainActor in
                        defer { extending = false }
                        do {
                            _ = try await client.extendArtifact(item)
                            refresh()
                        } catch {
                            status = error.localizedDescription
                        }
                    }
                }.disabled(extending)
                Spacer()
                if let download {
                    Button("暂停") { download.cancel() }
                } else {
                    Button(destination == nil ? "下载…" : "续传") { start() }
                }
            }.controlSize(.small)
            if let status { Text(status).textSelection(.enabled) }
        }
        .font(.caption)
        .onDisappear { download?.cancel() }
    }

    private func start() {
        if destination == nil {
            let panel = NSSavePanel()
            panel.nameFieldStringValue = (item.filename as NSString).lastPathComponent
            guard panel.runModal() == .OK else { return }
            destination = panel.url
        }
        guard let destination else { return }
        status = nil
        transportMode = ""
        download = Task { @MainActor in
            defer {
                download = nil
                transportMode = ""
                store.activeArtifactTransportMode = ""
            }
            do {
                try await client.downloadArtifact(
                    item,
                    to: destination,
                    sessionID: sessionID,
                    preferredWorkerID: preferredWorkerID,
                    quicDirectEnabled: quicDirectEnabled,
                    onTransport: { mode in
                        await MainActor.run {
                            transportMode = mode
                            store.activeArtifactTransportMode = mode
                        }
                    }
                ) { bytes in
                    await MainActor.run { received = bytes }
                }
                let via = transportMode == "nat_punch" ? "（NAT 打洞直连）" : (transportMode == "quic" ? "（QUIC 直连）" : "（Control 中转）")
                status = "已校验并保存至 \(destination.path)\(via)"
                self.destination = nil
            } catch {
                status = Task.isCancelled ? "已暂停" : error.localizedDescription
                if !Task.isCancelled { self.destination = nil }
            }
        }
    }
}
