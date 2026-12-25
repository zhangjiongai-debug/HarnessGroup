import SwiftUI

struct AddRemoteEndpointSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss
    var editing: EndpointConfig?
    @State private var name = ""
    @State private var url = ""
    @State private var error: String?
    @State private var saving = false
    @State private var originalDirectory: ControlDirectory?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(editing == nil ? "添加控制层" : "编辑控制层").font(.headline)
                Spacer()
                if editing == nil {
                    Menu("填入地址") {
                        Button("本机控制层 · 127.0.0.1:8080") {
                            name = "本机控制层"
                            url = "http://127.0.0.1:8080"
                        }
                        let legacy = store.legacyEndpoints
                        if !legacy.isEmpty {
                            Section("从旧版本机列表导入") {
                                ForEach(legacy) { ep in
                                    Button("\(ep.name) · \(ep.baseURL)") { name = ep.name; url = ep.baseURL }
                                }
                            }
                        }
                    }.fixedSize()
                }
            }
            Text("保存到 \(store.directory.address)，使用该目录的客户端都会看到此配置。")
                .font(.callout).foregroundStyle(.secondary)
            TextField("显示名称（选填）", text: $name).textFieldStyle(.roundedBorder)
            TextField("https://harness.example.com", text: $url).textFieldStyle(.roundedBorder)
            if let error { Text(error).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(editing == nil ? "添加并连接" : "保存") {
                    guard originalDirectory == store.directory, store.directoryReady else {
                        error = "目录已变更或尚未连接，请重新打开。"
                        return
                    }
                    saving = true
                    Task {
                        defer { saving = false }
                        do {
                            try await store.performDirectoryRequest(.save(id: editing?.id, name: name, url: url))
                            dismiss()
                        } catch { self.error = error.localizedDescription }
                    }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(ControlDirectory.normalized(url) == nil || store.directoryBusy)
            }
        }
        .onAppear {
            originalDirectory = store.directory
            name = editing?.name ?? ""
            url = editing?.baseURL ?? ""
        }
        .disabled(saving)
        .interactiveDismissDisabled(saving)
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
    @State private var targetWorkerID = ""

    private var selection: Set<String>? {
        switch mcpMode {
        case .inherit: return nil
        case .selected: return selectedServers
        case .off: return []
        }
    }

    private var currentWorkers: [WorkerNodeInfoDTO] {
        store.workers(for: endpointID)
    }

    private var currentMcpServers: [McpServerSpecDTO] {
        store.mcpServers(for: endpointID)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(store.newProject ? "新建项目" : "编辑项目", systemImage: "folder")
                .font(.headline)
            Form {
                Section("运行环境") {
                    if store.newProject || store.endpoints.count > 1 {
                        Picker("控制层", selection: $endpointID) {
                            ForEach(store.endpoints) { ep in
                                Text(ep.name + (store.isEndpointConnected(ep.id) ? "" : "（未连接）")).tag(ep.id)
                            }
                        }
                        .disabled(!store.newProject)
                        .onChange(of: endpointID) {
                            targetWorkerID = ""
                            selectedServers = Set(store.mcpServers(for: endpointID).filter { $0.enabledByDefault == true }.map(\.id))
                        }
                    }
                    Picker("工作节点", selection: $targetWorkerID) {
                        Text("自动调度").tag("")
                        if !targetWorkerID.isEmpty && !currentWorkers.contains(where: { $0.workerId == targetWorkerID }) {
                            Text("\(targetWorkerID)（离线）").tag(targetWorkerID)
                        }
                        ForEach(currentWorkers) { worker in
                            Text(worker.workerId + (worker.online ? "" : "（离线）")).tag(worker.workerId)
                        }
                    }
                }
                Section {
                    TextField("项目名称", text: $name)
                    TextField("Git 仓库", text: $repoURL, prompt: Text("留空使用临时工作区"))
                    TextField("默认分支", text: $branch)
                }
                Section("仓库凭据（可选）") {
                    TextField("用户名", text: $gitUsername)
                    SecureField("Token 或 SSH 私钥", text: $gitSecret, prompt: Text("留空保留原凭据"))
                }
                Section("MCP 服务") {
                    if store.supportsProjectPolicy(for: endpointID) {
                        Picker("启用范围", selection: $mcpMode) {
                            Text("继承默认").tag(McpMode.inherit)
                            Text("指定服务").tag(McpMode.selected)
                            Text("全部关闭").tag(McpMode.off)
                        }.pickerStyle(.segmented)
                        if mcpMode == .selected {
                            ForEach(currentMcpServers) { server in
                                Toggle(server.name, isOn: Binding(
                                    get: { selectedServers.contains(server.id) },
                                    set: { if $0 { selectedServers.insert(server.id) } else { selectedServers.remove(server.id) } }
                                ))
                            }
                            ForEach(selectedServers.subtracting(currentMcpServers.map(\.id)).sorted(), id: \.self) { id in
                                LabeledContent("已失效 · \(id)") { Button("移除") { selectedServers.remove(id) } }
                            }
                            if selectedServers.isEmpty {
                                Text("未勾选服务，保存后将全部关闭。可在「设置 → MCP」添加服务。").foregroundStyle(.secondary)
                            }
                        } else if mcpMode == .inherit {
                            let names = currentMcpServers.filter { $0.enabledByDefault == true }.map(\.name)
                            Text(names.isEmpty ? "服务库没有默认启用的服务" : names.joined(separator: "、")).foregroundStyle(.secondary)
                        }
                        Text("仅影响本项目的新运行。只读和计划模式不会启动外部服务。").font(.caption).foregroundStyle(.secondary)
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
                    let mcpChanged = store.supportsProjectPolicy(for: endpointID) && selection != original.mcpSelection
                    if mcpChanged { project.mcpSelection = selection }
                    project.name = name
                    project.defaultRepoUrl = repoURL
                    project.defaultBranch = branch
                    project.gitUsername = gitUsername
                    Task {
                        defer { saving = false }
                        do {
                            try await store.saveProject(
                                project,
                                endpointID: endpointID,
                                gitSecret: gitSecret,
                                mcpChanged: mcpChanged,
                                targetWorkerID: targetWorkerID
                            )
                            dismiss()
                        } catch {
                            self.error = error.localizedDescription
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(saving || !store.isEndpointConnected(endpointID) || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 560, height: 640)
        .onAppear {
            if store.isEndpointConnected(store.selectedEndpointID) {
                endpointID = store.selectedEndpointID
            } else {
                endpointID = store.endpoints.first(where: { store.isEndpointConnected($0.id) })?.id ?? store.selectedEndpointID
            }
            selectedServers = Set(store.mcpServers(for: endpointID).filter { $0.enabledByDefault == true }.map(\.id))
            if !store.newProject, let cur = store.currentProject {
                populate(from: cur)
                targetWorkerID = store.targetWorkerID(endpointID: endpointID, projectID: cur.id)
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
