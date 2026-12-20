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
            if store.mcpServers.isEmpty {
                ContentUnavailableView(
                    "暂无 MCP 服务", systemImage: "puzzlepiece.extension",
                    description: Text("可添加 HTTP 或标准输入输出（stdio）服务。")
                )
                .frame(maxHeight: .infinity)
            } else {
                List(store.mcpServers) { server in
                    HStack(spacing: 12) {
                        Image(systemName: server.http == nil ? "terminal" : "network").font(.title2)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(server.name).fontWeight(.medium)
                            Text((server.http == nil ? "stdio" : "HTTP") + (server.enabledByDefault == true ? " · 默认启用" : "")).font(.caption).foregroundStyle(.secondary)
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
            Text(store.supportsProjectPolicy ? "服务库由当前控制层共享。请在「编辑工作区」选择服务。勾选默认启用会影响所有继承默认设置的工作区。" : "旧版控制端可能会向所有工作区下发服务，请升级后设置范围。")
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

private struct McpEditor: View {
    let endpointID: String
    @State var server: McpServerSpecDTO
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss
    @State private var http = true
    @State private var address = ""
    @State private var command = ""
    @State private var arguments = ""
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading) {
            Text(server.id.isEmpty ? "添加 MCP 服务" : "编辑 MCP 服务").font(.headline)
            Form {
                TextField("服务名称", text: $server.name)
                Picker("连接方式", selection: $http) {
                    Text("HTTP").tag(true)
                    Text("标准输入输出（stdio）").tag(false)
                }.disabled(!server.id.isEmpty)
                if http {
                    TextField("服务 URL", text: $address, prompt: Text("https://example.com/mcp"))
                } else {
                    TextField("命令", text: $command)
                    TextField("参数", text: $arguments, prompt: Text("每行一个参数"), axis: .vertical)
                        .lineLimit(3...6).font(.callout.monospaced())
                }
                if store.supportsProjectPolicy {
                    Toggle("在继承默认设置的工作区启用", isOn: Binding(
                        get: { server.enabledByDefault == true }, set: { server.enabledByDefault = $0 }
                    ))
                }
                Text("配置保存在控制层。请勿在地址或命令参数中填写密钥。").font(.caption).foregroundStyle(.secondary)
            }.formStyle(.grouped)
            if let error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("保存") { save() }.keyboardShortcut(.defaultAction)
                    .disabled(server.name.trimmed.isEmpty || (http ? !address.isServiceURL : command.trimmed.isEmpty))
            }
        }
        .padding(20).frame(width: 520, height: 440)
        .disabled(saving)
        .onAppear {
            http = server.stdio == nil
            address = server.http?.url ?? ""
            command = server.stdio?.command ?? ""
            arguments = server.stdio?.args?.joined(separator: "\n") ?? ""
        }
    }

    private func save() {
        server.name = server.name.trimmed
        if http {
            server.http = HttpMcpDTO(url: address.trimmed, headers: server.http?.headers)
        } else {
            let args = arguments.isEmpty ? [] : arguments.components(separatedBy: "\n")
            server.stdio = StdioMcpDTO(command: command.trimmed, args: args, env: server.stdio?.env)
        }
        saving = true
        Task {
            defer { saving = false }
            do {
                try await store.saveMcpServer(server, endpointID: endpointID)
                dismiss()
            } catch { self.error = error.localizedDescription }
        }
    }
}
