import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct GitHubAppSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    let endpointID: String

    @State private var status = GitHubAppStatusDTO()
    @State private var appID = ""
    @State private var appSlug = ""
    @State private var installationID = ""
    @State private var privateKeyPEM = ""
    @State private var pendingInstallState = ""
    @State private var loading = false
    @State private var busyAction: String?
    @State private var infoMessage: String?
    @State private var errorMessage: String?

    var body: some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: 6) {
                    Text("GitHub App 一次授权，控制面自动静默换发 1 小时短期 Installation Token 下发给工作面内存使用，无需反复登录。")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    statusSummaryRow
                }
                if let info = infoMessage {
                    Label(info, systemImage: "checkmark.circle.fill")
                        .font(.callout)
                        .foregroundStyle(.green)
                }
                if let err = errorMessage {
                    Label(err, systemImage: "exclamationmark.triangle.fill")
                        .font(.callout)
                        .foregroundStyle(.orange)
                        .textSelection(.enabled)
                }
            } header: {
                Text("连接状态")
            }

            Section {
                TextField("App ID", text: $appID, prompt: Text("例如 123456"))
                TextField("App Slug（可选，留空自动识别）", text: $appSlug, prompt: Text("例如 my-harness-bot"))
                TextField("Installation ID（可选，安装后自动识别）", text: $installationID, prompt: Text("留空则自动发现"))

                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("RSA 私钥（.pem，仅发送并加密存储在控制面）")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("选择 .pem 文件…") { pickPEMFile() }
                            .controlSize(.small)
                    }
                    TextEditor(text: $privateKeyPEM)
                        .font(.system(.caption, design: .monospaced))
                        .frame(minHeight: 72, maxHeight: 110)
                        .overlay(
                            RoundedRectangle(cornerRadius: 6)
                                .stroke(Color.secondary.opacity(0.25), lineWidth: 1)
                        )
                    if status.configured && privateKeyPEM.isEmpty {
                        Text("控制面已加密保存私钥；如需更新私钥可重新粘贴或选择新 .pem 文件。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                HStack(spacing: 10) {
                    Button(busyAction == "save" ? "正在保存…" : "保存配置") {
                        Task { await saveConfiguration() }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(busyAction != nil || appID.trimmingCharacters(in: .whitespaces).isEmpty)

                    if status.configured {
                        Button(busyAction == "install" ? "正在打开…" : "在 GitHub 安装并授权") {
                            Task { await startInstallInBrowser() }
                        }
                        .disabled(busyAction != nil)

                        if !pendingInstallState.isEmpty || status.installationId.isEmpty {
                            Button(busyAction == "complete" ? "正在检测…" : "已完成安装，立即检测") {
                                Task { await completeInstall() }
                            }
                            .disabled(busyAction != nil)
                        }
                    }
                }
            } header: {
                Text("GitHub App 配置")
            }

            if status.configured {
                Section("已授权范围与操作") {
                    if !status.accountLogin.isEmpty {
                        LabeledContent("授权账号", value: status.accountLogin)
                    }
                    if !status.installationId.isEmpty {
                        LabeledContent("Installation ID", value: status.installationId)
                    }
                    if !status.repositorySelection.isEmpty {
                        LabeledContent("仓库范围", value: status.repositorySelection == "all" ? "全部仓库" : "指定仓库")
                    }
                    if !status.repositories.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("已授权仓库（\(status.repositories.count)）").font(.callout).foregroundStyle(.secondary)
                            ForEach(status.repositories.prefix(10), id: \.self) { repo in
                                Text("• \(repo)").font(.caption.monospaced())
                            }
                            if status.repositories.count > 10 {
                                Text("… 共 \(status.repositories.count) 个仓库").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    if status.tokenValid && status.tokenExpiresAtUnixMs > 0 {
                        let expDate = Date(timeIntervalSince1970: Double(status.tokenExpiresAtUnixMs) / 1000)
                        LabeledContent("当前短期 Token 有效期至") {
                            Text(expDate, style: .time).monospacedDigit()
                        }
                    }

                    HStack(spacing: 10) {
                        Button(busyAction == "test" ? "正在验证…" : "验证连接 / 刷新 Token") {
                            Task { await testConnection() }
                        }
                        .disabled(busyAction != nil)

                        Spacer()

                        Button("断开授权", role: .destructive) {
                            Task { await disconnect() }
                        }
                        .disabled(busyAction != nil)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .task(id: endpointID) { await loadStatus() }
    }

    @ViewBuilder
    private var statusSummaryRow: some View {
        if loading {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text("正在查询 GitHub App 状态…").font(.callout).foregroundStyle(.secondary)
            }
        } else if !status.configured {
            Label("尚未配置 GitHub App", systemImage: "circle.dashed")
                .font(.callout.weight(.medium))
                .foregroundStyle(.secondary)
        } else if status.installationId.isEmpty {
            Label("已保存 App（\(status.appSlug.isEmpty ? status.appId : status.appSlug)），尚未安装授权", systemImage: "exclamationmark.circle.fill")
                .font(.callout.weight(.medium))
                .foregroundStyle(.orange)
        } else if status.tokenValid {
            Label("已授权并可用（\(status.appSlug.isEmpty ? status.appId : status.appSlug) → \(status.accountLogin.isEmpty ? "Installation #\(status.installationId)" : status.accountLogin)）", systemImage: "checkmark.seal.fill")
                .font(.callout.weight(.medium))
                .foregroundStyle(.green)
        } else {
            Label("已安装（Installation #\(status.installationId)），派发任务时将自动签发短期 Token", systemImage: "checkmark.circle")
                .font(.callout.weight(.medium))
                .foregroundStyle(.blue)
        }
    }

    private var rpcClient: HarnessConnectClient {
        store.client(for: endpointID) ?? HarnessConnectClient(baseURL: store.endpoint(for: endpointID)?.baseURL ?? store.currentEndpoint.baseURL)
    }

    private func pickPEMFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.data, .plainText]
        panel.allowsMultipleSelection = false
        panel.message = "选择 GitHub App 下载的 RSA 私钥 (.pem) 文件"
        if panel.runModal() == .OK, let url = panel.url, let content = try? String(contentsOf: url, encoding: .utf8) {
            privateKeyPEM = content
        }
    }

    private func applyStatus(_ s: GitHubAppStatusDTO) {
        status = s
        if !s.appId.isEmpty { appID = s.appId }
        if !s.appSlug.isEmpty { appSlug = s.appSlug }
        if !s.installationId.isEmpty { installationID = s.installationId }
        if !s.lastError.isEmpty { errorMessage = s.lastError }
    }

    private func loadStatus() async {
        loading = true
        errorMessage = nil
        defer { loading = false }
        do {
            let s = try await rpcClient.getGitHubAppStatus()
            applyStatus(s)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func saveConfiguration() async {
        busyAction = "save"
        infoMessage = nil
        errorMessage = nil
        defer { busyAction = nil }
        do {
            let s = try await rpcClient.configureGitHubApp(
                appID: appID.trimmingCharacters(in: .whitespacesAndNewlines),
                privateKeyPEM: privateKeyPEM.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : privateKeyPEM,
                appSlug: appSlug.trimmingCharacters(in: .whitespacesAndNewlines),
                installationID: installationID.trimmingCharacters(in: .whitespacesAndNewlines)
            )
            privateKeyPEM = "" // Never retain raw PEM in client memory after sending to control plane
            applyStatus(s)
            infoMessage = s.installationId.isEmpty
                ? "配置已加密保存到控制面。接下来请点击「在 GitHub 安装并授权」。"
                : "配置已保存，且已自动发现 Installation #\(s.installationId) 并验证通过。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func startInstallInBrowser() async {
        busyAction = "install"
        infoMessage = nil
        errorMessage = nil
        defer { busyAction = nil }
        do {
            let (url, state) = try await rpcClient.startGitHubAppInstall()
            pendingInstallState = state
            NSWorkspace.shared.open(url)
            infoMessage = "已在浏览器中打开 GitHub 安装页面。完成安装授权后，回到这里点击「已完成安装，立即检测」。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func completeInstall() async {
        busyAction = "complete"
        infoMessage = nil
        errorMessage = nil
        defer { busyAction = nil }
        do {
            let s = try await rpcClient.completeGitHubAppInstall(
                state: pendingInstallState,
                installationID: installationID.trimmingCharacters(in: .whitespacesAndNewlines)
            )
            pendingInstallState = ""
            applyStatus(s)
            infoMessage = "授权完成！后续任务将由控制面自动签发短期 Token 并内存传递，无需再次登录。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func testConnection() async {
        busyAction = "test"
        infoMessage = nil
        errorMessage = nil
        defer { busyAction = nil }
        do {
            let s = try await rpcClient.testGitHubAppConnection()
            applyStatus(s)
            infoMessage = "连接正常，已成功刷新 1 小时短期 Installation Token。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func disconnect() async {
        busyAction = "disconnect"
        infoMessage = nil
        errorMessage = nil
        defer { busyAction = nil }
        do {
            _ = try await rpcClient.disconnectGitHubApp()
            status = GitHubAppStatusDTO()
            appID = ""
            appSlug = ""
            installationID = ""
            privateKeyPEM = ""
            pendingInstallState = ""
            infoMessage = "已清除控制面上的 GitHub App 私钥与授权信息。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
