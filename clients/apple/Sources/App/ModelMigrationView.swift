import SwiftUI

struct ModelMigrationView: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    private static let customTag = "__custom_control_url__"

    @State private var selectedSourceTag: String = ""
    @State private var customURL: String = "http://127.0.0.1:8080"
    @State private var preview: LegacyControlModelsPreviewDTO?
    @State private var loadingPreview = false
    @State private var migrating = false
    @State private var errorMessage: String?
    @State private var migrationReport: String?
    @State private var confirming = false

    private var targetControlURL: String {
        if selectedSourceTag == Self.customTag {
            return customURL.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return store.endpoint(for: selectedSourceTag)?.baseURL ?? ""
    }

    private var targetControlDisplayName: String {
        if selectedSourceTag == Self.customTag {
            return targetControlURL
        }
        if let ep = store.endpoint(for: selectedSourceTag) {
            return "\(ep.name)（\(ep.baseURL)）"
        }
        return targetControlURL
    }

    private var validSourceURL: Bool {
        ControlDirectory.normalized(targetControlURL) != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("从控制端迁移模型配置到 Server").font(.title2.bold())
                    Text("将指定控制端 SQLite 中的全部模型配置（含 API 密钥、余额凭据与 ChatGPT 登录凭证）迁移并加密保存到 harness-server（\(store.directory.address)）的 SQLite 数据库。")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer()
            }

            GroupBox("源控制端") {
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 10) {
                        Picker("选择控制端", selection: $selectedSourceTag) {
                            ForEach(store.endpoints) { ep in
                                let suffix = store.isEndpointConnected(ep.id) ? "" : "（未连接）"
                                Text("\(ep.name) · \(ep.baseURL)\(suffix)").tag(ep.id)
                            }
                            if !store.endpoints.isEmpty { Divider() }
                            Text("手动输入控制端地址…").tag(Self.customTag)
                        }
                        .onChange(of: selectedSourceTag) { _, _ in
                            migrationReport = nil
                            errorMessage = nil
                            preview = nil
                            if selectedSourceTag != Self.customTag {
                                Task { await loadPreview() }
                            }
                        }

                        Button {
                            Task { await loadPreview() }
                        } label: {
                            Label("读取模型列表", systemImage: "arrow.clockwise")
                        }
                        .disabled(!validSourceURL || loadingPreview || migrating)
                    }

                    if selectedSourceTag == Self.customTag {
                        HStack(spacing: 8) {
                            TextField("http://127.0.0.1:8080", text: $customURL)
                                .textFieldStyle(.roundedBorder)
                                .font(.callout.monospaced())
                                .onSubmit {
                                    if validSourceURL { Task { await loadPreview() } }
                                }
                            if !validSourceURL && !customURL.trimmed.isEmpty {
                                Text("请输入合法 HTTP(S) 地址").font(.caption).foregroundStyle(.orange)
                            }
                        }
                    }
                }
                .padding(4)
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    if let migrationReport {
                        Label(migrationReport, systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                            .font(.callout.weight(.medium))
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color.green.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
                    }

                    if let errorMessage {
                        Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.red)
                            .font(.callout)
                            .textSelection(.enabled)
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color.red.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
                    }

                    if loadingPreview {
                        HStack(spacing: 8) {
                            ProgressView().controlSize(.small)
                            Text("正在读取控制端 SQLite 中的模型配置…").foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 20)
                    } else if let preview {
                        if !preview.supported {
                            Label(
                                "该控制端版本较旧，尚未提供加密密钥导出接口：现在迁移会同步模型参数，建议先升级该控制端后再迁移以一并迁移 API 密钥和 ChatGPT 登录凭证。",
                                systemImage: "info.circle.fill"
                            )
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color.orange.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
                        }

                        if preview.profiles.isEmpty {
                            Text(preview.hasLegacyTable ? "该控制端的 SQLite 中没有历史模型配置数据。" : "该控制端已是新版内存模式，本地 SQLite 中无历史模型表。")
                                .foregroundStyle(.secondary)
                                .padding(.vertical, 20)
                        } else {
                            let credCount = preview.profiles.filter { $0.hasApiKey || $0.hasBilling || $0.hasOAuth }.count
                            Text("共读取到 \(preview.profiles.count) 个模型配置（其中 \(credCount) 个包含密钥或登录凭据）")
                                .font(.headline)

                            ForEach(preview.profiles) { item in
                                HStack(alignment: .top, spacing: 10) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 6) {
                                            Text(item.profile.name).fontWeight(.semibold)
                                            Text(item.profile.model)
                                                .font(.callout.monospaced())
                                                .foregroundStyle(.secondary)
                                            if item.profile.isDefault {
                                                badge("默认", color: .accentColor)
                                            }
                                        }
                                        Text("\(item.profile.kind.displayName)  ·  \(item.profile.baseUrl)")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                            .truncationMode(.middle)
                                    }
                                    Spacer()
                                    HStack(spacing: 6) {
                                        if item.hasApiKey { badge("API 密钥", color: .green) }
                                        if item.hasBilling { badge("余额凭据", color: .blue) }
                                        if item.hasOAuth { badge("ChatGPT 凭证", color: .purple) }
                                        if !item.hasApiKey && !item.hasBilling && !item.hasOAuth {
                                            badge("无密钥", color: .secondary)
                                        }
                                    }
                                }
                                .padding(10)
                                .background(Color.primary.opacity(0.04), in: RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    } else if validSourceURL {
                        Text("点击「读取模型列表」查看该控制端 SQLite 中的可迁移模型配置。")
                            .foregroundStyle(.secondary)
                            .padding(.vertical, 20)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.trailing, 4)
            }

            Divider()

            HStack {
                if migrating {
                    ProgressView().controlSize(.small)
                    Text("正在迁移到 harness-server 并同步控制端…").foregroundStyle(.secondary)
                }
                Spacer()
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(migrating)
                Button("全部迁移到 Server") {
                    confirming = true
                }
                .buttonStyle(.borderedProminent)
                .disabled(migrating || loadingPreview || !validSourceURL || (preview?.profiles.isEmpty ?? true))
            }
        }
        .padding(20)
        .frame(width: 700, height: 540)
        .interactiveDismissDisabled(migrating)
        .onAppear {
            if !store.selectedEndpointID.isEmpty && store.endpoint(for: store.selectedEndpointID) != nil {
                selectedSourceTag = store.selectedEndpointID
            } else if let first = store.endpoints.first {
                selectedSourceTag = first.id
            } else {
                selectedSourceTag = Self.customTag
            }
            if validSourceURL {
                Task { await loadPreview() }
            }
        }
        .alert("确认迁移全部模型配置？", isPresented: $confirming) {
            Button("取消", role: .cancel) {}
            Button("确认迁移") { Task { await runMigration() } }
        } message: {
            let count = preview?.profiles.count ?? 0
            Text("将把「\(targetControlDisplayName)」的 \(count) 个模型配置全部迁移到 harness-server（\(store.directory.address)）的 SQLite 数据库中（按模型 ID 更新/新增，不会删除 Server 上其他已有模型）。")
        }
    }

    @ViewBuilder
    private func badge(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(color.opacity(0.14), in: Capsule())
    }

    private func loadPreview() async {
        guard validSourceURL, !loadingPreview else { return }
        loadingPreview = true
        errorMessage = nil
        defer { loadingPreview = false }
        do {
            preview = try await store.previewControlLegacyModels(controlURL: targetControlURL)
        } catch {
            preview = nil
            errorMessage = "读取控制端模型失败：\(error.localizedDescription)"
        }
    }

    private func runMigration() async {
        guard validSourceURL, !migrating else { return }
        migrating = true
        errorMessage = nil
        migrationReport = nil
        defer { migrating = false }
        do {
            let (result, includesSecrets) = try await store.migrateControlModelsToServer(controlURL: targetControlURL)
            if includesSecrets {
                migrationReport = "迁移完成：已将 \(result.migratedCount) 个模型配置（含 \(result.credentialsCount) 个带密钥/凭据的模型）写入 harness-server，并同步至在线控制端。"
            } else {
                migrationReport = "已迁移 \(result.migratedCount) 个模型配置参数到 harness-server（源控制端为旧版本，密钥需升级该控制端后重新迁移或手动填写）。"
            }
        } catch {
            errorMessage = "迁移失败：\(error.localizedDescription)"
        }
    }
}
