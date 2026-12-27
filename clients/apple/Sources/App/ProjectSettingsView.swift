import SwiftUI

struct ProjectSettingsView: View {
    @EnvironmentObject private var store: EndpointStore

    private enum McpMode { case inherit, selected, off }

    @State private var selectedScopedID: String?
    @State private var isCreatingNew = false
    @State private var originalEndpointID = ""
    @State private var originalProject = ProjectDTO()

    @State private var targetEndpointID = ""
    @State private var targetWorkerID = ""
    @State private var name = ""
    @State private var repoURL = ""
    @State private var branch = "main"
    @State private var gitUsername = ""
    @State private var gitSecret = ""
    @State private var mcpMode: McpMode = .inherit
    @State private var selectedServers: Set<String> = []

    @State private var saving = false
    @State private var refreshing = false
    @State private var notice: String?
    @State private var error: String?
    @State private var confirmingDelete = false

    private var allProjects: [ScopedProject] {
        store.allVisibleProjects
    }

    private var selectedScopedProject: ScopedProject? {
        guard let id = selectedScopedID else { return nil }
        return allProjects.first(where: { $0.id == id })
    }

    private var currentWorkers: [WorkerNodeInfoDTO] {
        store.workers(for: targetEndpointID)
    }

    private var currentMcpServers: [McpServerSpecDTO] {
        store.mcpServers(for: targetEndpointID)
    }

    private var mcpSelection: Set<String>? {
        switch mcpMode {
        case .inherit: return nil
        case .selected: return selectedServers
        case .off: return []
        }
    }

    var body: some View {
        HStack(spacing: 0) {
            sidebarList
                .frame(width: 248)
            Divider()
            detailPane
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .onAppear {
            if selectedScopedID == nil && !isCreatingNew {
                if let active = allProjects.first(where: {
                    $0.endpointID == store.selectedEndpointID && $0.project.id == store.selectedProjectID
                }) {
                    selectProject(active)
                } else if let first = allProjects.first {
                    selectProject(first)
                } else {
                    startNewProject()
                }
            }
        }
        .alert("删除项目？", isPresented: $confirmingDelete) {
            Button("删除", role: .destructive) { deleteSelectedProject() }
            Button("取消", role: .cancel) {}
        } message: {
            Text("将从控制层「\(store.endpointName(for: originalEndpointID))」彻底删除项目「\(originalProject.name)」及其关联的会话、任务记录、记忆、项目技能与工作流（若项目仍有运行中的任务、工作流或启用的定时规则/团队看板，请先停止后再删除）。")
        }
    }

    // MARK: - Left Project List

    private var sidebarList: some View {
        VStack(spacing: 0) {
            HStack {
                Text("项目列表")
                    .font(.headline)
                Spacer()
                Button {
                    refreshAll()
                } label: {
                    if refreshing {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "arrow.clockwise")
                    }
                }
                .buttonStyle(.borderless)
                .help("刷新所有控制层的项目与节点")
                .disabled(refreshing)

                Button {
                    startNewProject()
                } label: {
                    Image(systemName: "plus")
                }
                .buttonStyle(.borderless)
                .help("新建项目")
                .disabled(!store.hasAnyConnectedEndpoint)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)

            Divider()

            if allProjects.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "folder")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                    Text(store.hasAnyConnectedEndpoint ? "暂无项目" : "尚未连接控制层")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    if store.hasAnyConnectedEndpoint {
                        Button("新建项目") { startNewProject() }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.small)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding()
            } else {
                List(selection: Binding(
                    get: { isCreatingNew ? nil : selectedScopedID },
                    set: { newID in
                        if let newID, let item = allProjects.first(where: { $0.id == newID }) {
                            selectProject(item)
                        }
                    }
                )) {
                    ForEach(allProjects) { item in
                        let worker = store.targetWorkerID(endpointID: item.endpointID, projectID: item.project.id)
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Image(systemName: "folder")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Text(item.project.name)
                                    .fontWeight(.medium)
                                    .lineLimit(1)
                            }
                            HStack(spacing: 6) {
                                Text(item.endpointName)
                                    .lineLimit(1)
                                Text("·")
                                Text(worker.isEmpty ? "自动调度" : worker)
                                    .lineLimit(1)
                            }
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 2)
                        .tag(item.id)
                    }
                }
                .listStyle(.sidebar)
            }
        }
    }

    // MARK: - Right Project Editor

    private var detailPane: some View {
        VStack(spacing: 0) {
            Form {
                Section("运行环境（控制层与工作节点）") {
                    Picker("控制层", selection: $targetEndpointID) {
                        ForEach(store.endpoints) { ep in
                            let status = store.isEndpointConnected(ep.id)
                                ? ""
                                : (store.isEndpointConnecting(ep.id) ? "（连接中）" : "（未连接）")
                            Text(ep.name + status).tag(ep.id)
                        }
                    }
                    .onChange(of: targetEndpointID) {
                        let workers = store.workers(for: targetEndpointID)
                        if !targetWorkerID.isEmpty && !workers.contains(where: { $0.workerId == targetWorkerID }) {
                            targetWorkerID = ""
                        }
                        if isCreatingNew || targetEndpointID != originalEndpointID {
                            selectedServers = Set(store.mcpServers(for: targetEndpointID).filter { $0.enabledByDefault == true }.map(\.id))
                        }
                        Task { await store.refreshWorkers(endpointID: targetEndpointID) }
                    }

                    if !isCreatingNew && !originalEndpointID.isEmpty && targetEndpointID != originalEndpointID {
                        Label(
                            "保存后将在「\(store.endpointName(for: targetEndpointID))」创建同名项目配置；原控制层的历史会话会保留。",
                            systemImage: "arrow.triangle.swap"
                        )
                        .font(.caption)
                        .foregroundStyle(.orange)
                    }

                    if !store.isEndpointConnected(targetEndpointID) {
                        HStack {
                            Label("该控制层当前未连接", systemImage: "network.slash")
                                .font(.caption)
                                .foregroundStyle(.orange)
                            Spacer()
                            Button("重新连接") {
                                Task { await store.connectEndpoint(targetEndpointID, focus: false) }
                            }
                            .controlSize(.small)
                        }
                    }

                    HStack {
                        Picker("工作节点", selection: $targetWorkerID) {
                            Text("自动调度").tag("")
                            if !targetWorkerID.isEmpty && !currentWorkers.contains(where: { $0.workerId == targetWorkerID }) {
                                Text("\(targetWorkerID)（未上报/离线）").tag(targetWorkerID)
                            }
                            ForEach(currentWorkers) { worker in
                                let stateText = worker.online ? "在线" : "离线"
                                let hostPart = worker.hostname.isEmpty ? "" : " · \(worker.hostname)"
                                Text("\(worker.workerId)\(hostPart)（\(stateText)）").tag(worker.workerId)
                            }
                        }
                        Button {
                            Task { await store.refreshWorkers(endpointID: targetEndpointID) }
                        } label: {
                            Image(systemName: "arrow.clockwise")
                        }
                        .buttonStyle(.borderless)
                        .help("刷新该控制层的工作节点列表")
                        .disabled(!store.isEndpointConnected(targetEndpointID))
                    }

                    Text("工作节点按项目独立生效：自动调度由控制层分配给可用节点；指定节点后，该项目提交的任务、快照与 Git 操作都将路由到该节点。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Section("基本信息") {
                    TextField("项目名称", text: $name)
                    TextField("Git 仓库", text: $repoURL, prompt: Text("留空使用临时工作区"))
                    TextField("默认分支", text: $branch)
                }

                Section("仓库凭据（可选）") {
                    TextField("用户名", text: $gitUsername)
                    SecureField("Token 或 SSH 私钥", text: $gitSecret, prompt: Text("留空保留原凭据"))
                }

                Section("MCP 服务") {
                    if store.supportsProjectPolicy(for: targetEndpointID) {
                        Picker("启用范围", selection: $mcpMode) {
                            Text("继承默认").tag(McpMode.inherit)
                            Text("指定服务").tag(McpMode.selected)
                            Text("全部关闭").tag(McpMode.off)
                        }
                        .pickerStyle(.segmented)

                        if mcpMode == .selected {
                            ForEach(currentMcpServers) { server in
                                Toggle(server.name, isOn: Binding(
                                    get: { selectedServers.contains(server.id) },
                                    set: { if $0 { selectedServers.insert(server.id) } else { selectedServers.remove(server.id) } }
                                ))
                            }
                            ForEach(selectedServers.subtracting(currentMcpServers.map(\.id)).sorted(), id: \.self) { id in
                                LabeledContent("已失效 · \(id)") {
                                    Button("移除") { selectedServers.remove(id) }
                                }
                            }
                            if selectedServers.isEmpty {
                                Text("未勾选服务，保存后将全部关闭。可在「设置 → MCP」添加服务。")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        } else if mcpMode == .inherit {
                            let names = currentMcpServers.filter { $0.enabledByDefault == true }.map(\.name)
                            Text(names.isEmpty ? "服务库没有默认启用的服务" : names.joined(separator: "、"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        Text("目标控制层未连接或不支持项目级 MCP 策略（需要 API v1.3+）。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                if let error {
                    Section {
                        Label(error, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.red)
                            .textSelection(.enabled)
                    }
                }
                if let notice {
                    Section {
                        Label(notice, systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                    }
                }
            }
            .formStyle(.grouped)

            Divider()

            HStack {
                if !isCreatingNew && !originalProject.id.isEmpty {
                    Button("删除项目…", role: .destructive) {
                        confirmingDelete = true
                    }
                    .disabled(saving || !store.isEndpointConnected(originalEndpointID))
                }
                Spacer()
                Button(isCreatingNew ? "创建项目" : "保存项目设置") {
                    saveCurrentProject()
                }
                .buttonStyle(.borderedProminent)
                .disabled(
                    saving
                        || !store.isEndpointConnected(targetEndpointID)
                        || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
        }
    }

    // MARK: - Actions

    private func selectProject(_ item: ScopedProject) {
        isCreatingNew = false
        selectedScopedID = item.id
        originalEndpointID = item.endpointID
        originalProject = item.project
        targetEndpointID = item.endpointID
        targetWorkerID = store.targetWorkerID(endpointID: item.endpointID, projectID: item.project.id)
        name = item.project.name
        repoURL = item.project.defaultRepoUrl
        branch = item.project.defaultBranch.isEmpty ? "main" : item.project.defaultBranch
        gitUsername = item.project.gitUsername
        gitSecret = ""
        if let sel = item.project.mcpSelection {
            selectedServers = sel
            mcpMode = sel.isEmpty ? .off : .selected
        } else {
            selectedServers = Set(store.mcpServers(for: item.endpointID).filter { $0.enabledByDefault == true }.map(\.id))
            mcpMode = .inherit
        }
        error = nil
        notice = nil
    }

    private func startNewProject() {
        isCreatingNew = true
        selectedScopedID = nil
        originalEndpointID = ""
        originalProject = ProjectDTO()
        let defaultEp = store.endpoints.first(where: { $0.id == store.selectedEndpointID && store.isEndpointConnected($0.id) })
            ?? store.endpoints.first(where: { store.isEndpointConnected($0.id) })
            ?? store.endpoints.first
        targetEndpointID = defaultEp?.id ?? store.selectedEndpointID
        targetWorkerID = ""
        name = ""
        repoURL = ""
        branch = "main"
        gitUsername = ""
        gitSecret = ""
        mcpMode = .inherit
        selectedServers = Set(store.mcpServers(for: targetEndpointID).filter { $0.enabledByDefault == true }.map(\.id))
        error = nil
        notice = nil
    }

    private func saveCurrentProject() {
        saving = true
        error = nil
        notice = nil

        var project = isCreatingNew ? ProjectDTO() : originalProject
        let supportsPolicy = store.supportsProjectPolicy(for: targetEndpointID)
        let mcpChanged = supportsPolicy && (isCreatingNew || mcpSelection != originalProject.mcpSelection || targetEndpointID != originalEndpointID)
        if mcpChanged {
            project.mcpSelection = mcpSelection
        }
        project.name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        project.defaultRepoUrl = repoURL.trimmingCharacters(in: .whitespacesAndNewlines)
        project.defaultBranch = branch.trimmingCharacters(in: .whitespacesAndNewlines)
        project.gitUsername = gitUsername.trimmingCharacters(in: .whitespacesAndNewlines)

        let fromEp = originalEndpointID
        let toEp = targetEndpointID
        let worker = targetWorkerID
        let secret = gitSecret
        let creating = isCreatingNew

        Task {
            defer { saving = false }
            do {
                let saved: ProjectDTO
                if creating || fromEp.isEmpty || fromEp == toEp {
                    saved = try await store.saveProject(
                        project,
                        endpointID: toEp,
                        gitSecret: secret,
                        mcpChanged: mcpChanged,
                        targetWorkerID: worker,
                        focusAfterSave: false
                    )
                } else {
                    saved = try await store.migrateProject(
                        project,
                        fromEndpointID: fromEp,
                        toEndpointID: toEp,
                        gitSecret: secret,
                        mcpChanged: mcpChanged,
                        targetWorkerID: worker
                    )
                }
                let scoped = ScopedProject(
                    endpointID: toEp,
                    endpointName: store.endpointName(for: toEp),
                    project: saved
                )
                selectProject(scoped)
                notice = creating
                    ? "已创建项目「\(saved.name)」"
                    : (fromEp != toEp
                        ? "已将项目配置同步到「\(store.endpointName(for: toEp))」并保存工作节点设置"
                        : "已保存项目「\(saved.name)」设置")
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func deleteSelectedProject() {
        let epID = originalEndpointID
        let projID = originalProject.id
        guard !epID.isEmpty, !projID.isEmpty else { return }
        saving = true
        error = nil
        notice = nil
        Task {
            defer { saving = false }
            do {
                try await store.deleteProject(endpointID: epID, projectID: projID)
                if let first = store.allVisibleProjects.first {
                    selectProject(first)
                } else {
                    startNewProject()
                }
                notice = "已删除项目"
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func refreshAll() {
        refreshing = true
        Task {
            defer { refreshing = false }
            await store.connectAllEndpoints()
        }
    }
}
