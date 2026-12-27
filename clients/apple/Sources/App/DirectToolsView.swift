import AppKit
import SwiftUI

struct ActivePortForwardItem: Identifiable {
    let id = UUID()
    let workerId: String
    let localPort: UInt16
    let remotePort: UInt16
    let forwarder: QuicPortForwarder
    var activeConnections: Int = 0
}

/// Endpoint-scoped manager that keeps QUIC port forwards and PTY sessions alive across inspector tab switches.
@MainActor
final class DirectToolsManager: ObservableObject {
    @Published var localPortText: String = "13000"
    @Published var remotePortText: String = "3000"
    @Published var forwards: [ActivePortForwardItem] = []
    @Published var forwardError: String?

    @Published var ptyCwd: String = ""
    @Published var ptySession: QuicPtySession?
    @Published var ptyOutput: String = ""
    @Published var ptyStatus: String = "未连接"
    @Published var ptyError: String?
    private var ptyReadTask: Task<Void, Never>?

    func startPortForward(worker: QuicDirectInfoDTO, client: HarnessConnectClient, sessionID: String) async {
        forwardError = nil
        guard let lPort = UInt16(localPortText.trimmingCharacters(in: .whitespacesAndNewlines)), lPort > 0 else {
            forwardError = "请输入有效的本地端口（1–65535）"
            return
        }
        guard let rPort = UInt16(remotePortText.trimmingCharacters(in: .whitespacesAndNewlines)), rPort > 0 else {
            forwardError = "请输入有效的节点端口（1–65535）"
            return
        }
        if forwards.contains(where: { $0.localPort == lPort }) {
            forwardError = "本地端口 \(lPort) 已经在映射中"
            return
        }
        do {
            let fwd = try QuicPortForwarder(
                fetchTicket: {
                    guard let direct = try await client.fetchDirectInfo(
                        sessionID: sessionID, workerID: worker.workerId, capability: "port_forward"
                    ).direct else { throw QuicDirectError.signalingUnavailable }
                    return direct
                },
                localPort: lPort,
                remoteHost: "127.0.0.1",
                remotePort: rPort,
                onStatsChanged: { [weak self] count in
                    Task { @MainActor [weak self] in
                        guard let self else { return }
                        if let idx = self.forwards.firstIndex(where: { $0.localPort == lPort }) {
                            self.forwards[idx].activeConnections = count
                        }
                    }
                }
            )
            try await fwd.start()
            forwards.append(ActivePortForwardItem(
                workerId: worker.workerId,
                localPort: lPort,
                remotePort: rPort,
                forwarder: fwd
            ))
        } catch {
            forwardError = "开启端口映射失败：\(error.localizedDescription)"
        }
    }

    func stopPortForward(_ id: UUID) {
        if let idx = forwards.firstIndex(where: { $0.id == id }) {
            forwards[idx].forwarder.stop()
            forwards.remove(at: idx)
        }
    }

    func connectPty(worker: QuicDirectInfoDTO, client: HarnessConnectClient, sessionID: String) async {
        ptyError = nil
        disconnectPty()
        ptyStatus = "正在连接…"
        do {
            guard let direct = try await client.fetchDirectInfo(
                sessionID: sessionID, workerID: worker.workerId, capability: "pty"
            ).direct else { throw QuicDirectError.signalingUnavailable }
            let session = try await QuicPtySession.open(
                info: direct,
                cwd: ptyCwd.trimmingCharacters(in: .whitespacesAndNewlines),
                cols: 100,
                rows: 28
            )
            ptySession = session
            ptyStatus = "QUIC 直连 (\(session.shell))"
            ptyOutput = "[已直连 \(worker.hostname.isEmpty ? worker.workerId : worker.hostname) · \(session.cwd)]\n"
            ptyReadTask = Task { [weak self] in
                do {
                    for try await event in session.outputStream() {
                        if Task.isCancelled { break }
                        guard let self else { break }
                        switch event {
                        case .data(let raw):
                            let text = Self.stripAnsi(String(decoding: raw, as: UTF8.self))
                            self.appendPtyOutput(text)
                        case .exited(let code):
                            self.appendPtyOutput("\n[进程已退出，退出码 \(code)]\n")
                            self.ptyStatus = "已退出 (\(code))"
                            self.ptySession = nil
                        }
                    }
                } catch {
                    if !Task.isCancelled, let self {
                        self.ptyError = error.localizedDescription
                        self.ptyStatus = "连接中断"
                        self.ptySession = nil
                    }
                }
            }
        } catch {
            ptyError = error.localizedDescription
            ptyStatus = "连接失败"
        }
    }

    func disconnectPty() {
        ptyReadTask?.cancel()
        ptyReadTask = nil
        ptySession?.close()
        ptySession = nil
        ptyStatus = "未连接"
    }

    func disconnectAll() {
        disconnectPty()
        for item in forwards {
            item.forwarder.stop()
        }
        forwards.removeAll()
    }

    func sendPtyLine(_ line: String) {
        guard let session = ptySession else { return }
        Task {
            do {
                try await session.sendText(line + "\n")
            } catch {
                ptyError = error.localizedDescription
            }
        }
    }

    func sendInterrupt() {
        Task { try? await ptySession?.sendInput(Data([0x03])) }
    }

    private func appendPtyOutput(_ chunk: String) {
        ptyOutput += chunk
        let maxChars = 40_000
        if ptyOutput.count > maxChars {
            ptyOutput = String(ptyOutput.suffix(maxChars))
        }
    }

    private static func stripAnsi(_ input: String) -> String {
        let cleaned = input.replacingOccurrences(of: "\r\n", with: "\n")
        let pattern = #"\u{001B}(?:\[[0-9;?]*[ -/]*[@-~]|\][^\u{0007}\u{001B}]*(?:\u{0007}|\u{001B}\\))"#
        return cleaned.replacingOccurrences(of: pattern, with: "", options: .regularExpression)
    }
}

/// Inspector tab for Scenario 3: QUIC Direct Port Forwarding + Interactive PTY Terminal.
struct DirectToolsView: View {
    @EnvironmentObject var store: EndpointStore

    var body: some View {
        DirectToolsContentView(manager: store.directToolsManager(for: store.selectedEndpointID))
    }
}

private struct DirectToolsContentView: View {
    @EnvironmentObject var store: EndpointStore
    @ObservedObject var manager: DirectToolsManager

    @State private var workers: [QuicDirectInfoDTO] = []
    @State private var selectedWorkerID: String = ""
    @State private var loading = false
    @State private var statusMessage: String?
    @State private var ptyInput: String = ""

    private var selectedWorker: QuicDirectInfoDTO? {
        workers.first(where: { $0.workerId == selectedWorkerID }) ?? workers.first
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                workerHeaderSection
                Divider()
                portForwardSection
                Divider()
                ptyTerminalSection
            }
            .padding(12)
        }
        .task(id: "\(store.selectedEndpointID)/\(store.selectedSessionID)") {
            await refreshDirectWorkers()
        }
    }

    // MARK: - Worker Discovery Header

    private var workerHeaderSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label("QUIC 直连节点", systemImage: "bolt.horizontal.circle.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                Spacer()
                Button {
                    Task { await refreshDirectWorkers() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.caption)
                }
                .buttonStyle(.borderless)
                .disabled(loading)
                .help("刷新支持 QUIC 直连的工作节点")
            }

            if loading && workers.isEmpty {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text("正在查询直连节点…").font(.caption).foregroundStyle(.secondary)
                }
            } else if workers.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(statusMessage ?? "当前没有开启 QUIC 直连的在线工作节点。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text("请确认工作节点已更新并启用 QUIC 直连，且客户端与节点在同一局域网或可达网络中。")
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
            } else {
                Picker("工作节点", selection: $selectedWorkerID) {
                    ForEach(workers) { w in
                        Text("\(w.hostname.isEmpty ? w.workerId : w.hostname) (\(w.os)/\(w.arch))")
                            .tag(w.workerId)
                    }
                }
                .pickerStyle(.menu)
                .controlSize(.small)

                if let w = selectedWorker {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("地址：\(w.addrs.joined(separator: ", "))")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                        Text("协议：\(w.alpn) · 证书指纹：\(String(w.certSha256.prefix(16)))…")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
    }

    // MARK: - Scenario 3A: Local Port Forwarding

    private var portForwardSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label("远程 Dev Server 本地端口映射", systemImage: "network")
                .font(.subheadline.weight(.semibold))

            Text("将工作节点 127.0.0.1 的开发服务端口通过 QUIC 隧道映射到本机 127.0.0.1，直接在本地浏览器访问。")
                .font(.caption2)
                .foregroundStyle(.secondary)

            HStack(spacing: 6) {
                TextField("本地端口", text: $manager.localPortText)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.small)
                    .frame(width: 78)
                Image(systemName: "arrow.right")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                TextField("节点端口", text: $manager.remotePortText)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.small)
                    .frame(width: 78)
                Button("开启映射") {
                    guard let worker = selectedWorker, let client = store.activeClient else { return }
                    let sid = store.selectedSessionID
                    Task { await manager.startPortForward(worker: worker, client: client, sessionID: sid) }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(selectedWorker == nil)
            }

            if let err = manager.forwardError, !err.isEmpty {
                Text(err)
                    .font(.caption2)
                    .foregroundStyle(.red)
            }

            if !manager.forwards.isEmpty {
                VStack(spacing: 6) {
                    ForEach(manager.forwards) { item in
                        HStack(spacing: 8) {
                            Circle()
                                .fill(Color.green)
                                .frame(width: 6, height: 6)
                            VStack(alignment: .leading, spacing: 1) {
                                Text("127.0.0.1:\(item.localPort) → 节点 :\(item.remotePort)")
                                    .font(.caption.monospaced())
                                Text("活跃连接：\(item.activeConnections)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("打开") {
                                openLocalForwardedPort(item.localPort)
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.mini)
                            Button("停止") {
                                manager.stopPortForward(item.id)
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.mini)
                            .tint(.red)
                        }
                        .padding(8)
                        .background(Color(nsColor: .controlBackgroundColor))
                        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    }
                }
            }
        }
    }

    // MARK: - Scenario 3B: Interactive PTY Terminal

    private var ptyTerminalSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label("交互式 PTY 终端", systemImage: "terminal")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Text(manager.ptyStatus)
                    .font(.caption2)
                    .foregroundStyle(manager.ptySession != nil ? .green : .secondary)
            }

            HStack(spacing: 6) {
                TextField("初始工作目录（可选，留空默认主目录）", text: $manager.ptyCwd)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.small)
                    .disabled(manager.ptySession != nil)
                if manager.ptySession == nil {
                    Button("连接终端") {
                        guard let worker = selectedWorker, let client = store.activeClient else { return }
                        let sid = store.selectedSessionID
                        Task { await manager.connectPty(worker: worker, client: client, sessionID: sid) }
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(selectedWorker == nil)
                } else {
                    Button("断开") {
                        manager.disconnectPty()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .tint(.red)
                }
            }

            if let err = manager.ptyError, !err.isEmpty {
                Text(err)
                    .font(.caption2)
                    .foregroundStyle(.red)
            }

            ScrollViewReader { proxy in
                ScrollView {
                    Text(manager.ptyOutput.isEmpty ? "点击「连接终端」通过 QUIC 直连打开工作节点的交互式 Shell。" : manager.ptyOutput)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(manager.ptyOutput.isEmpty ? Color.secondary : Color.green.opacity(0.92))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .padding(8)
                        .id("ptyBottom")
                }
                .frame(height: 240)
                .background(Color.black.opacity(0.88))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(Color.primary.opacity(0.15), lineWidth: 1)
                )
                .onChange(of: manager.ptyOutput) { _, _ in
                    proxy.scrollTo("ptyBottom", anchor: .bottom)
                }
            }

            HStack(spacing: 6) {
                TextField("输入命令后按回车发送…", text: $ptyInput)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.small)
                    .font(.system(size: 12, design: .monospaced))
                    .disabled(manager.ptySession == nil)
                    .onSubmit {
                        sendPtyLine()
                    }
                Button("发送") {
                    sendPtyLine()
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(manager.ptySession == nil)
                Button("Ctrl+C") {
                    manager.sendInterrupt()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(manager.ptySession == nil)
                Button("清屏") {
                    manager.ptyOutput = ""
                }
                .buttonStyle(.borderless)
                .controlSize(.small)
            }
        }
    }

    // MARK: - Actions

    private func refreshDirectWorkers() async {
        guard let client = store.activeClient else {
            workers = []
            statusMessage = "未连接到控制层"
            return
        }
        loading = true
        defer { loading = false }
        do {
            let resp = try await client.fetchDirectInfo(
                sessionID: store.selectedSessionID,
                workerID: store.targetWorkerID
            )
            var list = resp.workers ?? []
            if let direct = resp.direct, !list.contains(where: { $0.workerId == direct.workerId }) {
                list.insert(direct, at: 0)
            }
            workers = list
            if let direct = resp.direct {
                selectedWorkerID = direct.workerId
            } else if !list.contains(where: { $0.workerId == selectedWorkerID }) {
                selectedWorkerID = list.first?.workerId ?? ""
            }
            statusMessage = list.isEmpty ? (resp.reason ?? "没有支持 QUIC 直连的工作节点") : nil
        } catch {
            workers = []
            statusMessage = error.localizedDescription
        }
    }

    private func openLocalForwardedPort(_ port: UInt16) {
        var comps = URLComponents()
        comps.scheme = "http"
        comps.host = "127.0.0.1"
        comps.port = Int(port)
        if let url = comps.url {
            NSWorkspace.shared.open(url)
        }
    }

    private func sendPtyLine() {
        let line = ptyInput
        ptyInput = ""
        manager.sendPtyLine(line)
    }
}
