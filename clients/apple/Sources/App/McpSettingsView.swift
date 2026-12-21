import SwiftUI

struct McpSettingsView: View {
    let endpointID: String
    @EnvironmentObject private var store: EndpointStore
    @State private var editing: McpServerSpecDTO?
    @State private var removing: McpServerSpecDTO?
    @State private var error: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("MCP 服务").font(.headline)
                Spacer()
                Text(store.currentEndpoint.baseURL).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                Button {
                    editing = McpServerSpecDTO()
                } label: {
                    Label("添加服务", systemImage: "plus")
                }
            }.padding()
            Divider()
            let servers = store.mcpServers(for: endpointID)
            if servers.isEmpty {
                ContentUnavailableView(
                    "暂无 MCP 服务", systemImage: "puzzlepiece.extension",
                    description: Text("可添加 HTTP 或标准输入输出（stdio）服务。")
                )
                .frame(maxHeight: .infinity)
            } else {
                List(servers) { server in
                    HStack(spacing: 12) {
                        Image(systemName: server.http == nil ? "terminal" : "network").font(.title2)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(server.name).fontWeight(.medium)
                            let prefix = McpValidation.normalizePrefix(server.name)
                            let kvCount = server.http != nil ? (server.http?.headers?.count ?? 0) : (server.stdio?.env?.count ?? 0)
                            let kvLabel = kvCount > 0 ? (server.http != nil ? " · \(kvCount) 个请求头" : " · \(kvCount) 个环境变量") : ""
                            Text((server.http == nil ? "stdio" : "HTTP") + " · mcp__\(prefix)__*" + kvLabel + (server.enabledByDefault == true ? " · 默认启用" : ""))
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button("编辑…") { editing = server }
                        Button(role: .destructive) {
                            removing = server
                        } label: {
                            Image(systemName: "trash")
                        }
                        .buttonStyle(.borderless).help("删除服务")
                    }.padding(.vertical, 5)
                }
            }
            Divider()
            Text(store.supportsProjectPolicy ? "服务库由当前控制层共享，敏感环境变量与 HTTP 请求头在控制层加密存储且不明文回显。请在「编辑工作区」选择启用的服务。" : "旧版控制端可能会向所有工作区下发服务，请升级后设置范围。")
                .font(.callout).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading).padding()
        }
        .disabled(store.isConnecting)
        .sheet(item: $editing) { server in
            McpEditor(endpointID: endpointID, server: server)
        }
        .alert(
            "删除 MCP 服务？", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { server in
            Button("取消", role: .cancel) {}
            Button("删除", role: .destructive) {
                Task {
                    do { try await store.deleteMcpServer(server.id, endpointID: endpointID) } catch {
                        self.error = error.localizedDescription
                    }
                }
            }
        } message: {
            Text("将从当前控制层删除「\($0.name)」，所有使用它的工作区都会受到影响。")
        }
        .alert("删除失败", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("好", role: .cancel) {}
        } message: {
            Text(error ?? "")
        }
    }
}

private struct McpKeyValueRow: Identifiable, Equatable {
    let id = UUID()
    var key: String
    var value: String
    var isSecret: Bool
    var preservedMasked: String?
}

private struct McpEditor: View {
    let endpointID: String
    @State var server: McpServerSpecDTO
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss
    @State private var http = true
    @State private var address = ""
    @State private var command = ""
    @State private var arguments = ""
    @State private var kvRows: [McpKeyValueRow] = []
    @State private var newKey = ""
    @State private var newValue = ""
    @State private var newIsSecret = false
    @State private var saving = false
    @State private var error: String?

    private var normalizedPrefix: String {
        McpValidation.normalizePrefix(server.name)
    }

    private var collisionWarning: String? {
        McpValidation.collisionError(name: server.name, editingID: server.id, existing: store.mcpServers(for: endpointID))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(server.id.isEmpty ? "添加 MCP 服务" : "编辑 MCP 服务").font(.headline)
            Form {
                Section("基本配置") {
                    TextField("服务名称", text: $server.name)
                    if !server.name.trimmed.isEmpty {
                        Text("规范化工具前缀：mcp__\(normalizedPrefix)__*")
                            .font(.caption.monospaced())
                            .foregroundStyle(collisionWarning == nil ? Color.secondary : Color.red)
                    }
                    if let warning = collisionWarning {
                        Label(warning, systemImage: "exclamationmark.triangle.fill")
                            .font(.caption).foregroundStyle(.red)
                    }
                    Picker("连接方式", selection: $http) {
                        Text("HTTP").tag(true)
                        Text("标准输入输出（stdio）").tag(false)
                    }.disabled(!server.id.isEmpty)
                    if http {
                        TextField("服务 URL", text: $address, prompt: Text("https://example.com/mcp"))
                    } else {
                        TextField("命令", text: $command)
                        TextField("参数", text: $arguments, prompt: Text("每行一个参数"), axis: .vertical)
                            .lineLimit(2...5).font(.callout.monospaced())
                    }
                    if store.supportsProjectPolicy {
                        Toggle("在继承默认设置的工作区启用", isOn: Binding(
                            get: { server.enabledByDefault == true }, set: { server.enabledByDefault = $0 }
                        ))
                    }
                }

                Section {
                    HStack(spacing: 6) {
                        TextField(http ? "请求头名（如 Authorization）" : "变量名（如 API_TOKEN）", text: $newKey)
                            .font(.callout.monospaced())
                            .onChange(of: newKey) { _, val in
                                if McpValidation.isSensitiveKey(val) {
                                    newIsSecret = true
                                }
                            }
                        if newIsSecret {
                            SecureField("敏感值（加密存储）", text: $newValue)
                                .font(.callout.monospaced())
                        } else {
                            TextField("值", text: $newValue)
                                .font(.callout.monospaced())
                        }
                        Toggle("敏感", isOn: $newIsSecret)
                            .toggleStyle(.checkbox)
                            .help("标记为敏感值，控制层加密存储且不在界面或日志中明文回显")
                        Button("添加") { addKVRow() }
                            .disabled(newKey.trimmed.isEmpty || newValue.isEmpty)
                    }
                    if kvRows.isEmpty {
                        Text(http ? "暂无自定义 HTTP 请求头" : "暂无自定义环境变量")
                            .font(.caption).foregroundStyle(.secondary)
                    } else {
                        ForEach($kvRows) { $row in
                            HStack(spacing: 8) {
                                Image(systemName: row.isSecret ? "lock.fill" : "tag")
                                    .foregroundStyle(row.isSecret ? .orange : .secondary)
                                    .font(.caption)
                                Text(row.key).font(.callout.monospaced()).fontWeight(.medium)
                                Spacer()
                                if row.isSecret {
                                    if let masked = row.preservedMasked, row.value.isEmpty {
                                        Text("已保存（\(masked)）")
                                            .font(.caption.monospaced()).foregroundStyle(.secondary)
                                    }
                                    SecureField(row.preservedMasked != nil ? "留空保持原值" : "输入新值", text: $row.value)
                                        .font(.caption.monospaced())
                                        .frame(width: 150)
                                } else {
                                    TextField("值", text: $row.value)
                                        .font(.caption.monospaced())
                                        .frame(width: 180)
                                }
                                Button(role: .destructive) {
                                    kvRows.removeAll { $0.id == row.id }
                                } label: {
                                    Image(systemName: "minus.circle")
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                    }
                } header: {
                    Text(http ? "HTTP 请求头（Headers）" : "环境变量（Env）")
                } footer: {
                    Text("包含 token/secret/key/auth/cookie 等名称的字段会自动按敏感值加密并脱敏展示。修改 HTTP 服务域名后需重新填写敏感请求头。")
                }
            }.formStyle(.grouped)
            if let error { Text(error).foregroundStyle(.red).font(.callout).textSelection(.enabled) }
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("保存") { save() }.keyboardShortcut(.defaultAction)
                    .disabled(
                        server.name.trimmed.isEmpty
                        || collisionWarning != nil
                        || (http ? !address.isServiceURL : command.trimmed.isEmpty)
                    )
            }
        }
        .padding(20).frame(width: 600, height: 560)
        .disabled(saving)
        .onAppear {
            http = server.stdio == nil
            address = server.http?.url ?? ""
            command = server.stdio?.command ?? ""
            arguments = server.stdio?.args?.joined(separator: "\n") ?? ""
            loadKVRows()
        }
    }

    private func loadKVRows() {
        kvRows = []
        if http {
            let secretSet = Set(server.http?.secretHeaderKeys ?? [])
            for (k, v) in (server.http?.headers ?? [:]).sorted(by: { $0.key < $1.key }) {
                let isSec = secretSet.contains(k) || McpValidation.isSensitiveKey(k)
                kvRows.append(McpKeyValueRow(
                    key: k,
                    value: isSec ? "" : v,
                    isSecret: isSec,
                    preservedMasked: isSec ? (v.isEmpty ? "已脱敏" : v) : nil
                ))
            }
        } else {
            let secretSet = Set(server.stdio?.secretEnvKeys ?? [])
            for (k, v) in (server.stdio?.env ?? [:]).sorted(by: { $0.key < $1.key }) {
                let isSec = secretSet.contains(k) || McpValidation.isSensitiveKey(k)
                kvRows.append(McpKeyValueRow(
                    key: k,
                    value: isSec ? "" : v,
                    isSecret: isSec,
                    preservedMasked: isSec ? (v.isEmpty ? "已脱敏" : v) : nil
                ))
            }
        }
    }

    private func addKVRow() {
        let k = newKey.trimmed
        guard !k.isEmpty, !newValue.isEmpty else { return }
        let isSec = newIsSecret || McpValidation.isSensitiveKey(k)
        kvRows.removeAll { $0.key == k }
        kvRows.append(McpKeyValueRow(key: k, value: newValue, isSecret: isSec, preservedMasked: nil))
        newKey = ""
        newValue = ""
        newIsSecret = false
    }

    private func save() {
        if !newKey.trimmed.isEmpty && !newValue.isEmpty {
            addKVRow()
        }
        server.name = server.name.trimmed
        var map: [String: String] = [:]
        var secretKeys: [String] = []
        var preserveKeys: [String] = []
        for row in kvRows {
            let k = row.key.trimmed
            guard !k.isEmpty else { continue }
            if row.isSecret {
                secretKeys.append(k)
                if row.value.isEmpty && row.preservedMasked != nil {
                    preserveKeys.append(k)
                } else {
                    map[k] = row.value
                }
            } else {
                map[k] = row.value
            }
        }
        if http {
            server.http = HttpMcpDTO(
                url: address.trimmed,
                headers: map,
                secretHeaderKeys: secretKeys.isEmpty ? nil : secretKeys
            )
            server.stdio = nil
        } else {
            let args = arguments.isEmpty ? [] : arguments.components(separatedBy: "\n")
            server.stdio = StdioMcpDTO(
                command: command.trimmed,
                args: args,
                env: map,
                secretEnvKeys: secretKeys.isEmpty ? nil : secretKeys
            )
            server.http = nil
        }
        saving = true
        error = nil
        Task {
            defer { saving = false }
            do {
                try await store.saveMcpServer(server, preserveSecretKeys: preserveKeys, endpointID: endpointID)
                dismiss()
            } catch { self.error = error.localizedDescription }
        }
    }
}
