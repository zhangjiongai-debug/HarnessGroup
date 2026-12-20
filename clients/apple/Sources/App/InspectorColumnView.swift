import SwiftUI

enum InspectorTab: String, CaseIterable {
    case overview = "工作区"
    case tasks = "待办"
    case changes = "变更"
    case artifacts = "产物"
    case memory = "记忆"
    case skills = "技能"

    var icon: String {
        switch self {
        case .overview: "square.grid.2x2"
        case .tasks: "checklist"
        case .changes: "arrow.triangle.branch"
        case .artifacts: "arrow.down.doc"
        case .memory: "brain"
        case .skills: "bolt"
        }
    }
}

struct InspectorColumnView: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var tab: InspectorTab
    @State private var newMemSlug = ""
    @State private var newMemName = ""
    @State private var newMemBody = ""
    @State private var newSkillName = ""
    @State private var newSkillDesc = ""
    @State private var newSkillMd = ""
    @State private var saving = false
    @State private var saveError: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 3) {
                ForEach(InspectorTab.allCases, id: \.self) { item in
                    Button {
                        tab = item
                    } label: {
                        VStack(spacing: 4) {
                            Image(systemName: item.icon).font(.system(size: 14)).frame(height: 18)
                            Text(item.rawValue).font(.system(size: 11, weight: .medium))
                        }
                        .frame(maxWidth: .infinity, minHeight: 46)
                        .foregroundStyle(tab == item ? Color.accentColor : .secondary)
                        .background(
                            Color.accentColor.opacity(tab == item ? 0.10 : 0), in: RoundedRectangle(cornerRadius: 9)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).help(item.rawValue).accessibilityAddTraits(tab == item ? .isSelected : [])
                }
            }.padding(9)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if !store.isConnected {
                        Label("等待连接控制层", systemImage: "network.slash").foregroundStyle(.secondary)
                    } else {
                        switch tab {
                        case .overview: overview
                        case .tasks: todosSection
                        case .changes: changesSection
                        case .artifacts:
                            ArtifactsView().id("\(store.selectedEndpointID)/\(store.selectedSessionID)")
                        case .memory: memoriesSection
                        case .skills: skillsSection
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
            }
            .id(tab)
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .alert("保存失败", isPresented: Binding(get: { saveError != nil }, set: { if !$0 { saveError = nil } })) {
            Button("好", role: .cancel) {}
        } message: {
            Text(saveError ?? "")
        }
    }

    @ViewBuilder private var overview: some View {
        if let project = store.currentProject {
            HStack {
                Label(project.name, systemImage: "folder").font(.headline).lineLimit(2)
                Spacer()
                Button {
                    store.editProject(new: false)
                } label: {
                    Image(systemName: "pencil")
                }
                .buttonStyle(.plain).help("编辑工作区")
            }
            if project.defaultRepoUrl.isEmpty {
                Label("临时工作区", systemImage: "shippingbox").foregroundStyle(.secondary)
                Text("每轮结束后清理。可继续读取的文件见「产物」。").font(.caption).foregroundStyle(.secondary)
            } else {
                Text(project.defaultRepoUrl).font(.callout).textSelection(.enabled).foregroundStyle(.secondary)
                Label(project.defaultBranch, systemImage: "arrow.triangle.branch").font(.callout)
            }
            Divider()
        }
        Text("当前会话").font(.headline)
        let detail = store.activeSessionDetail
        let completed = detail?.todos.filter { $0.status == .completed }.count ?? 0
        VStack(spacing: 2) {
            link(.artifacts, "下载与续用")
            link(.tasks, "\(completed) / \(detail?.todos.count ?? 0)")
            link(.changes, "\(Set(detail?.fileChanges.map(\.path) ?? []).count) 个文件")
        }
        Divider()
        Text("工作区配置").font(.headline)
        VStack(spacing: 2) {
            link(.memory, "\(store.memories.count) 条")
            link(.skills, "\(store.skills.count) 个")
            let enabled = store.currentProject?.enabledServers(store.mcpServers) ?? []
            DisclosureGroup("MCP 服务（\(enabled.count)）") {
                VStack(alignment: .leading, spacing: 8) {
                    Button("选择工作区服务…") { store.editProject(new: false) }
                    if !store.supportsProjectPolicy {
                        Text("旧版控制端，无法确认启用范围")
                    } else if enabled.isEmpty {
                        Text("当前未启用服务").foregroundStyle(.secondary)
                    } else {
                        Text("当前会话最近一次工具发现").font(.caption).foregroundStyle(.secondary)
                        ForEach(enabled) { server in
                            Text(server.name).fontWeight(.medium)
                            if let status = detail?.mcpDiscovery?.servers?.first(where: { $0.serverId == server.id }) {
                                if let error = status.error, !error.isEmpty {
                                    Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.orange)
                                } else if let tools = status.tools, !tools.isEmpty {
                                    Text(tools.joined(separator: "\n")).font(.caption.monospaced()).textSelection(.enabled)
                                } else {
                                    Text("已连接，未发现工具").foregroundStyle(.secondary)
                                }
                            } else {
                                Text("暂无发现记录").foregroundStyle(.secondary)
                            }
                        }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            .font(.callout).padding(9)
        }
    }

    private func link(_ item: InspectorTab, _ value: String) -> some View {
        Button {
            tab = item
        } label: {
            HStack {
                Label(item.rawValue, systemImage: item.icon)
                Spacer()
                Text(value).monospacedDigit().foregroundStyle(.secondary)
                Image(systemName: "chevron.right").font(.caption).foregroundStyle(.tertiary)
            }
        }.buttonStyle(HoverRow())
    }

    @ViewBuilder
    private var todosSection: some View {
        let todos = store.activeSessionDetail?.todos ?? []
        if todos.isEmpty {
            Text("当前会话暂无待办事项")
                .font(.callout)
                .foregroundStyle(.secondary)
        } else {
            ForEach(todos) { item in
                HStack(alignment: .top, spacing: 8) {
                    Image(
                        systemName: item.status == .completed
                            ? "checkmark.circle.fill" : (item.status == .inProgress ? "clock.fill" : "circle")
                    )
                    .foregroundStyle(item.status == .completed ? .green : (item.status == .inProgress ? .blue : .secondary))
                    Text(item.content)
                        .font(.callout)
                        .strikethrough(item.status == .completed)
                }
            }
        }

        if let usages = store.activeSessionDetail?.usageRecords, !usages.isEmpty {
            Divider().padding(.vertical, 6)
            let totalIn = usages.reduce(Int64(0)) { $0 + $1.usage.inputTokens }
            let totalOut = usages.reduce(Int64(0)) { $0 + $1.usage.outputTokens }
            Text("历史 Token 累计（含辅助）: 输入 \(totalIn) · 输出 \(totalOut)")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var changesSection: some View {
        let changes = store.activeSessionDetail?.fileChanges ?? []
        let gitDiff = store.activeSessionDetail?.latestDiffPatch ?? ""
        if changes.isEmpty && gitDiff.isEmpty {
            Text("暂无文件修改记录")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        ForEach(changes) { ch in
            DisclosureGroup("\(ch.path) (\(ch.changeKind))") {
                ScrollView(.horizontal) {
                    Text(ch.unifiedDiff)
                        .font(.callout.monospaced())
                        .textSelection(.enabled)
                }
            }
            .font(.callout.weight(.medium))
        }
        if !gitDiff.isEmpty {
            Divider()
            Text("Git 工作区未推送补丁")
                .font(.callout.weight(.semibold))
            ScrollView(.horizontal) {
                Text(gitDiff)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
            }
        }
    }

    @ViewBuilder
    private var memoriesSection: some View {
        Text("项目记忆会随任务发送到计算节点。")
            .font(.callout)
            .foregroundStyle(.secondary)

        ForEach(store.memories) { m in
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(m.name)
                        .font(.callout.weight(.semibold))
                    Text("v\(m.version)")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button(role: .destructive) {
                        store.deleteMemory(slug: m.slug)
                    } label: {
                        Image(systemName: "trash")
                            .font(.callout)
                    }
                    .buttonStyle(.borderless)
                }
                Text(m.body)
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
        }

        Divider()
        Text("新增项目记忆").font(.callout.weight(.semibold))
        TextField("标识 Slug (如 coding-style)", text: $newMemSlug)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("标题", text: $newMemName)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("记忆内容", text: $newMemBody, axis: .vertical)
            .lineLimit(3...8)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        Button("保存记忆") {
            let slug = newMemSlug.isEmpty ? UUID().uuidString.prefix(8).lowercased() : newMemSlug
            let memory = MemoryItemDTO(slug: slug, name: newMemName.isEmpty ? slug : newMemName, body: newMemBody)
            let pid = store.selectedProjectID
            saving = true
            Task {
                defer { saving = false }
                do {
                    try await store.saveMemory(memory, projectID: pid)
                    newMemSlug = ""
                    newMemName = ""
                    newMemBody = ""
                } catch { saveError = error.localizedDescription }
            }
        }
        .disabled(saving || newMemBody.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    @ViewBuilder
    private var skillsSection: some View {
        Text("执行任务时，技能会自动加载到沙箱中。")
            .font(.callout)
            .foregroundStyle(.secondary)

        ForEach(store.skills) { sk in
            VStack(alignment: .leading, spacing: 3) {
                Text(sk.name).font(.callout.weight(.semibold))
                Text(sk.description).font(.callout).foregroundStyle(.secondary)
            }
            .padding(8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
        }

        Divider()
        Text("新增技能包").font(.callout.weight(.semibold))
        TextField("技能名称 (如 deploy-check)", text: $newSkillName)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("简短描述", text: $newSkillDesc)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextEditor(text: $newSkillMd)
            .font(.callout.monospaced())
            .frame(height: 80)
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.primary.opacity(0.12)))
        Button("添加技能") {
            let skill = SkillBundleDTO(scope: "project", name: newSkillName, description: newSkillDesc, skillMd: newSkillMd)
            let pid = store.selectedProjectID
            saving = true
            Task {
                defer { saving = false }
                do {
                    try await store.saveSkill(skill, projectID: pid)
                    newSkillName = ""
                    newSkillDesc = ""
                    newSkillMd = ""
                } catch { saveError = error.localizedDescription }
            }
        }
        .disabled(saving || newSkillName.isEmpty || newSkillMd.isEmpty)
    }


}
