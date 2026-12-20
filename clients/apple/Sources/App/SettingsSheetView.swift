import SwiftUI

struct AddRemoteEndpointSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var url = ""

    private var validURL: Bool {
        let input = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parts = URLComponents(string: input),
            ["https", "http"].contains(parts.scheme), parts.host?.isEmpty == false,
            parts.password == nil, parts.user == nil, parts.query == nil, parts.fragment == nil
        else { return false }
        return true
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("添加控制层")
                .font(.headline)
            TextField("显示名称（选填）", text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("https://harness.example.com", text: $url)
                .textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("连接并添加") {
                    store.addRemoteControlPlane(name: name, url: url)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(!validURL)
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}

struct ProjectEditorSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var error: String?
    @State private var saving = false
    @State private var name: String = ""
    @State private var repoURL: String = ""
    @State private var branch: String = "main"
    @State private var gitUsername: String = ""
    @State private var gitSecret: String = ""
    private enum McpMode { case inherit, selected, off }
    @State private var mcpMode: McpMode = .inherit
    @State private var selectedServers: Set<String> = []
    @State private var original: ProjectDTO = ProjectDTO()
    @State private var endpointID = ""

    private var selection: Set<String>? {
        switch mcpMode {
        case .inherit: return nil
        case .selected: return selectedServers
        case .off: return []
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(store.newProject ? "新建工作区" : "编辑工作区", systemImage: "folder")
                .font(.headline)
            Form {
                Section {
                    TextField("工作区名称", text: $name)
                    TextField("Git 仓库", text: $repoURL, prompt: Text("留空使用临时工作区"))
                    TextField("默认分支", text: $branch)
                }
                Section("仓库凭据（可选）") {
                    TextField("用户名", text: $gitUsername)
                    SecureField("Token 或 SSH 私钥", text: $gitSecret, prompt: Text("留空保留原凭据"))
                }
                Section("MCP 服务") {
                    if store.supportsProjectPolicy {
                        Picker("启用范围", selection: $mcpMode) {
                            Text("继承默认").tag(McpMode.inherit)
                            Text("指定服务").tag(McpMode.selected)
                            Text("全部关闭").tag(McpMode.off)
                        }.pickerStyle(.segmented)
                        if mcpMode == .selected {
                            ForEach(store.mcpServers) { server in
                                Toggle(server.name, isOn: Binding(
                                    get: { selectedServers.contains(server.id) },
                                    set: { if $0 { selectedServers.insert(server.id) } else { selectedServers.remove(server.id) } }
                                ))
                            }
                            ForEach(selectedServers.subtracting(store.mcpServers.map(\.id)).sorted(), id: \.self) { id in
                                LabeledContent("已失效 · \(id)") { Button("移除") { selectedServers.remove(id) } }
                            }
                            if selectedServers.isEmpty {
                                Text("未勾选服务，保存后将全部关闭。可在「设置 → MCP」添加服务。").foregroundStyle(.secondary)
                            }
                        } else if mcpMode == .inherit {
                            let names = store.mcpServers.filter { $0.enabledByDefault == true }.map(\.name)
                            Text(names.isEmpty ? "服务库没有默认启用的服务" : names.joined(separator: "、")).foregroundStyle(.secondary)
                        }
                        Text("仅影响本工作区的新运行。只读和计划模式不会启动外部服务。").font(.caption).foregroundStyle(.secondary)
                    } else {
                        Text("请升级控制端至 API v1.3 或更高版本以选择服务。")
                    }
                }
            }.formStyle(.grouped)
            if let error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("保存") {
                    saving = true
                    var project = original
                    let mcpChanged = store.supportsProjectPolicy && selection != original.mcpSelection
                    if mcpChanged { project.mcpSelection = selection }
                    project.name = name
                    project.defaultRepoUrl = repoURL
                    project.defaultBranch = branch
                    project.gitUsername = gitUsername
                    Task {
                        defer { saving = false }
                        do {
                            try await store.saveProject(project, gitSecret: gitSecret, mcpChanged: mcpChanged)
                            dismiss()
                        } catch {
                            self.error = error.localizedDescription
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(saving || endpointID != store.selectedEndpointID || !store.isConnected || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 560, height: 600)
        .onAppear {
            endpointID = store.selectedEndpointID
            selectedServers = Set(store.mcpServers.filter { $0.enabledByDefault == true }.map(\.id))
            if !store.newProject, let cur = store.currentProject {
                populate(from: cur)
            }
        }
    }

    private func populate(from p: ProjectDTO) {
        original = p
        if let selection = p.mcpSelection {
            selectedServers = selection
            mcpMode = selection.isEmpty ? .off : .selected
        }
        name = p.name
        repoURL = p.defaultRepoUrl
        branch = p.defaultBranch.isEmpty ? "main" : p.defaultBranch
        gitUsername = p.gitUsername
    }
}
