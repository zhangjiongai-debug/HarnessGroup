import SwiftUI

struct MainWorkbenchView: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        NavigationSplitView {
            SidebarColumnView()
                .navigationSplitViewColumnWidth(min: 240, ideal: 270, max: 340)
        } detail: {
            HSplitView {
                ChatWorkbenchColumn()
                    .frame(minWidth: 520, maxWidth: .infinity, maxHeight: .infinity)

                if store.showInspector {
                    InspectorColumnView()
                        .frame(minWidth: 300, idealWidth: 340, maxWidth: 440, maxHeight: .infinity)
                }
            }
        }
        .sheet(isPresented: $store.showSettingsSheet) {
            SettingsSheetView()
                .environmentObject(store)
        }
        .sheet(isPresented: $store.showAddEndpointSheet) {
            AddRemoteEndpointSheet()
                .environmentObject(store)
        }
        .sheet(isPresented: $store.showProjectEditorSheet) {
            ProjectEditorSheet()
                .environmentObject(store)
        }
    }
}

// MARK: - Left Sidebar (Multi-Endpoint Federation + Projects + Sessions)

private struct SidebarColumnView: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // 1. Endpoint Switcher
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("工作端点")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button {
                        store.showAddEndpointSheet = true
                    } label: {
                        Image(systemName: "plus.circle")
                    }
                    .buttonStyle(.borderless)
                    .help("添加远程控制层地址")
                }

                ForEach(store.endpoints) { ep in
                    HStack(spacing: 8) {
                        Image(systemName: ep.isLocal ? "laptopcomputer" : "server.rack")
                            .foregroundStyle(store.selectedEndpointID == ep.id ? Color.accentColor : .secondary)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(ep.name)
                                .font(.subheadline.weight(store.selectedEndpointID == ep.id ? .semibold : .regular))
                                .lineLimit(1)
                            Text(ep.isLocal ? "本机 Rust harnessd 直连" : ep.baseURL)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        Spacer()
                        if store.selectedEndpointID == ep.id {
                            Circle()
                                .fill(store.systemInfo != nil ? Color.green : Color.orange)
                                .frame(width: 7, height: 7)
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
                    .background(
                        RoundedRectangle(cornerRadius: 7)
                            .fill(store.selectedEndpointID == ep.id ? Color.accentColor.opacity(0.12) : Color.clear)
                    )
                    .contentShape(Rectangle())
                    .onTapGesture {
                        store.selectEndpoint(ep.id)
                    }
                    .contextMenu {
                        if !ep.isLocal {
                            Button("移除控制层端点", role: .destructive) {
                                store.removeRemoteEndpoint(ep.id)
                            }
                        }
                    }
                }
            }
            .padding(12)

            Divider()

            // 2. Project Picker
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("项目工作区")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    Spacer()
                    if store.currentEndpoint.isLocal {
                        Button {
                            store.chooseLocalDirectoryForCurrentProject()
                        } label: {
                            Image(systemName: "folder.badge.gearshape")
                        }
                        .buttonStyle(.borderless)
                        .help("选择本机代码目录")
                    }
                    Button {
                        store.showProjectEditorSheet = true
                    } label: {
                        Image(systemName: "slider.horizontal.3")
                    }
                    .buttonStyle(.borderless)
                    .help("编辑或新建项目")
                }

                Picker("项目", selection: Binding(
                    get: { store.selectedProjectID },
                    set: { store.selectProject($0) }
                )) {
                    ForEach(store.projects) { p in
                        Text(p.name).tag(p.id)
                    }
                }
                .labelsHidden()

                if let proj = store.currentProject {
                    let subtitle = !proj.localDirPath.isEmpty
                        ? proj.localDirPath
                        : (!proj.defaultRepoUrl.isEmpty ? proj.defaultRepoUrl : "临时空白沙箱工作区")
                    Text(subtitle)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            .padding(12)

            Divider()

            // 3. Sessions List
            HStack {
                Text("会话列表")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Button {
                    store.createNewSession()
                } label: {
                    Label("新建", systemImage: "square.and.pencil")
                        .font(.caption)
                }
                .buttonStyle(.borderless)
            }
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .padding(.bottom, 4)

            List(store.sessions, selection: Binding(
                get: { store.selectedSessionID },
                set: { id in
                    if let id, !id.isEmpty {
                        Task { await store.selectSession(id) }
                    }
                }
            )) { sess in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(sess.title)
                            .font(.body)
                            .lineLimit(1)
                        HStack(spacing: 6) {
                            Text("\(sess.messageCount) 条消息")
                            if !sess.warmWorkerId.isEmpty {
                                Text("· 节点 \(sess.warmWorkerId)")
                            }
                        }
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if !sess.activeRunId.isEmpty {
                        ProgressView()
                            .controlSize(.small)
                    }
                }
                .tag(sess.id)
                .contextMenu {
                    Button("删除会话", role: .destructive) {
                        store.deleteSession(sess.id)
                    }
                }
            }
            .listStyle(.sidebar)

            Divider()

            // Bottom quick settings bar
            HStack {
                Button {
                    store.showSettingsSheet = true
                } label: {
                    Label("模型与集群配置", systemImage: "gearshape")
                        .font(.caption)
                }
                .buttonStyle(.borderless)

                Spacer()

                Button {
                    Task { await store.connectToSelectedEndpoint() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.borderless)
                .help("刷新端点状态")
            }
            .padding(10)
        }
    }
}

// MARK: - Center Chat & Composer Column

private struct ChatWorkbenchColumn: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        VStack(spacing: 0) {
            // Top Status Header
            HStack(spacing: 10) {
                Label(
                    store.currentEndpoint.isLocal ? "本机直连模式" : "远程控制层集群",
                    systemImage: store.currentEndpoint.isLocal ? "bolt.horizontal.circle.fill" : "network"
                )
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(store.currentEndpoint.isLocal ? .teal : .blue)

                if let sys = store.systemInfo {
                    Text("API \(sys.apiVersion) · \(sys.os)/\(sys.arch)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if !store.currentEndpoint.isLocal {
                        Text("在线 Worker: \(sys.onlineWorkers)")
                            .font(.caption.weight(.medium))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(sys.onlineWorkers > 0 ? Color.green.opacity(0.15) : Color.orange.opacity(0.15)))
                    }
                }

                Spacer()

                if store.isRunningTurn {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.small)
                        Text(store.runStatusDetail.isEmpty ? store.runStatus.badgeText : store.runStatusDetail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Button {
                    withAnimation(.easeInOut(duration: 0.15)) {
                        store.showInspector.toggle()
                    }
                } label: {
                    Image(systemName: "sidebar.right")
                }
                .buttonStyle(.borderless)
                .help("显示/隐藏右侧检查器")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(.bar)

            Divider()

            if let err = store.connectionError {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(err)
                        .font(.caption)
                        .textSelection(.enabled)
                    Spacer()
                    Button("重试") {
                        Task { await store.connectToSelectedEndpoint() }
                    }
                    .controlSize(.small)
                }
                .padding(10)
                .background(Color.orange.opacity(0.12))
            }

            // Messages ScrollView
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 14) {
                        let msgs = store.activeSessionDetail?.messages ?? []
                        if msgs.isEmpty && store.liveDraft == nil {
                            EmptySessionPlaceholderView()
                        }

                        ForEach(msgs) { msg in
                            MessageBubbleView(message: msg)
                                .id(msg.id)
                        }

                        if let draft = store.liveDraft {
                            LiveDraftBubbleView(draft: draft)
                                .id("live-draft")
                        }

                        ForEach(store.pendingInterrupts) { req in
                            ApprovalCardView(request: req)
                                .id(req.id)
                        }
                    }
                    .padding(18)
                }
                .onChange(of: store.activeSessionDetail?.messages.count) { _, _ in
                    if let lastID = store.activeSessionDetail?.messages.last?.id {
                        withAnimation { proxy.scrollTo(lastID, anchor: .bottom) }
                    }
                }
                .onChange(of: store.liveDraft?.text) { _, _ in
                    proxy.scrollTo("live-draft", anchor: .bottom)
                }
            }

            Divider()

            // Composer Bar
            ComposerBarView()
        }
    }
}

private struct EmptySessionPlaceholderView: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: store.currentEndpoint.isLocal ? "laptopcomputer.and.arrow.down" : "point.3.connected.trianglepath.dotted")
                .font(.system(size: 38))
                .foregroundStyle(.secondary)
            Text(store.currentEndpoint.isLocal ? "本机无状态 Rust 工作层已就绪" : "已连接 Go 无状态控制层集群")
                .font(.headline)
            Text(store.currentEndpoint.isLocal
                 ? "任务将直接发往本机 harnessd 守护进程并在 macOS Seatbelt 终端沙箱内原地执行，不绕道控制层。"
                 : "任务将由控制层装配项目记忆、技能包、MCP 与内存态模型密钥后，通过反向双向隧道调度至远程无状态 Worker 执行。")
                .font(.caption)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 460)

            let currentProf = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID })
            if currentProf?.hasApiKey != true {
                Button("先配置大模型 API Key…") {
                    store.showSettingsSheet = true
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 64)
    }
}

private struct MessageBubbleView: View {
    let message: ChatMessageDTO

    var body: some View {
        let isUser = message.role == "user"
        let hasOnlyToolResults = isUser && message.blocks.allSatisfy { $0.toolResult != nil }

        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: hasOnlyToolResults ? "wrench.and.screwdriver" : (isUser ? "person.circle.fill" : "sparkles"))
                    .foregroundStyle(hasOnlyToolResults ? .orange : (isUser ? .blue : .purple))
                Text(hasOnlyToolResults ? "工具执行结果" : (isUser ? (message.synthetic ? "系统注入" : "用户") : "Harness 智能体"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }

            ForEach(Array(message.blocks.enumerated()), id: \.offset) { _, block in
                if let thinking = block.thinking, !thinking.isEmpty {
                    DisclosureGroup("思考过程 (\(thinking.count) 字)") {
                        Text(thinking)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.top, 4)
                    }
                    .font(.caption)
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
                }

                if let text = block.text, !text.isEmpty {
                    Text(text)
                        .font(.body)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }

                if let tu = block.toolUse {
                    VStack(alignment: .leading, spacing: 4) {
                        Label("调用工具: \(tu.name)", systemImage: "terminal")
                            .font(.caption.weight(.semibold))
                        Text(tu.inputJson)
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .lineLimit(6)
                            .textSelection(.enabled)
                    }
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.purple.opacity(0.07)))
                }

                if let tr = block.toolResult {
                    DisclosureGroup {
                        ScrollView(.horizontal) {
                            Text(tr.content)
                                .font(.caption2.monospaced())
                                .textSelection(.enabled)
                                .padding(.top, 4)
                        }
                    } label: {
                        HStack {
                            Image(systemName: tr.isError ? "xmark.octagon.fill" : "checkmark.circle.fill")
                                .foregroundStyle(tr.isError ? .red : .green)
                            Text(tr.content.components(separatedBy: "\n").first ?? "输出")
                                .font(.caption.monospaced())
                                .lineLimit(1)
                        }
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(tr.isError ? Color.red.opacity(0.08) : Color.secondary.opacity(0.07)))
                }
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(isUser && !hasOnlyToolResults ? Color.accentColor.opacity(0.09) : Color(nsColor: .controlBackgroundColor))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(Color.primary.opacity(0.06), lineWidth: 1)
        )
    }
}

private struct LiveDraftBubbleView: View {
    let draft: LiveStreamingDraft

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                ProgressView().controlSize(.mini)
                Text("智能体流式输出中…")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.purple)
            }
            if !draft.thinking.isEmpty {
                Text(draft.thinking)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
            }
            if !draft.text.isEmpty {
                Text(draft.text)
                    .font(.body)
                    .textSelection(.enabled)
            }
            ForEach(draft.activeTools) { tool in
                VStack(alignment: .leading, spacing: 2) {
                    Label("正在生成工具参数: \(tool.name)", systemImage: "hammer")
                        .font(.caption.weight(.semibold))
                    if !tool.args.isEmpty {
                        Text(tool.args)
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .lineLimit(4)
                    }
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.purple.opacity(0.08)))
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color(nsColor: .controlBackgroundColor)))
    }
}

private struct ApprovalCardView: View {
    @EnvironmentObject private var store: EndpointStore
    let request: InterruptRequestDTO

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: "hand.raised.fill")
                    .foregroundStyle(.orange)
                Text("需要人工审批: \(request.toolName)")
                    .font(.subheadline.weight(.bold))
                Spacer()
            }
            Text(request.reason)
                .font(.caption)
                .foregroundStyle(.secondary)

            Text(request.inputJson)
                .font(.caption.monospaced())
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.black.opacity(0.05)))
                .textSelection(.enabled)

            HStack(spacing: 8) {
                Button("允许一次") {
                    store.resolveInterrupt(request, decision: .allowOnce)
                }
                .buttonStyle(.borderedProminent)

                if !request.suggestedPrefix.isEmpty {
                    Button("始终允许 `\(request.suggestedPrefix)`") {
                        store.resolveInterrupt(request, decision: .allowPrefix, prefix: request.suggestedPrefix)
                    }
                    .buttonStyle(.bordered)
                }

                Button("本轮全部允许") {
                    store.resolveInterrupt(request, decision: .allowAlways)
                }
                .buttonStyle(.bordered)

                Spacer()

                Button("拒绝", role: .destructive) {
                    store.resolveInterrupt(request, decision: .deny)
                }
                .buttonStyle(.bordered)
            }
            .controlSize(.small)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.orange.opacity(0.12)))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.orange.opacity(0.45), lineWidth: 1))
    }
}

private struct ComposerBarView: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            // Controls row
            HStack(spacing: 12) {
                Picker("模型", selection: $store.selectedModelProfileID) {
                    ForEach(store.modelProfiles) { p in
                        Text("\(p.name) (\(p.model))\(p.hasApiKey ? "" : " · 未设密钥")")
                            .tag(p.id)
                    }
                }
                .frame(maxWidth: 260)
                .controlSize(.small)

                Picker("权限", selection: $store.permissionMode) {
                    ForEach(PermissionModeDTO.allCases) { mode in
                        Text(mode.displayName).tag(mode)
                    }
                }
                .frame(width: 175)
                .controlSize(.small)

                Toggle("Seatbelt 沙箱", isOn: $store.sandboxEnabled)
                    .toggleStyle(.checkbox)
                    .font(.caption)

                if store.sandboxEnabled {
                    Toggle("放行网络", isOn: $store.sandboxAllowNetwork)
                        .toggleStyle(.checkbox)
                        .font(.caption)
                }

                if !store.currentEndpoint.isLocal {
                    Picker("计算节点", selection: $store.targetWorkerID) {
                        Text("自动调度最优 Worker").tag("")
                        ForEach(store.workers) { w in
                            Text("\(w.workerId) (\(w.os)/\(w.arch))").tag(w.workerId)
                        }
                    }
                    .frame(maxWidth: 230)
                    .controlSize(.small)
                }

                Spacer()
            }

            HStack(alignment: .bottom, spacing: 10) {
                TextEditor(text: $store.composerText)
                    .font(.body)
                    .frame(minHeight: 54, maxHeight: 110)
                    .padding(6)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color(nsColor: .textBackgroundColor)))
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.primary.opacity(0.12), lineWidth: 1))

                if store.isRunningTurn {
                    Button(role: .destructive) {
                        store.stopActiveRun()
                    } label: {
                        Label("停止", systemImage: "stop.fill")
                            .frame(height: 36)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                } else {
                    Button {
                        store.sendTurn()
                    } label: {
                        Label("发送", systemImage: "paperplane.fill")
                            .frame(height: 36)
                    }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.return, modifiers: .command)
                    .disabled(store.composerText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !store.isConnected)
                }
            }
        }
        .padding(12)
        .background(.bar)
    }
}

// MARK: - Right Inspector Column

private struct InspectorColumnView: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var tab: Int = 0
    @State private var newMemSlug = ""
    @State private var newMemName = ""
    @State private var newMemBody = ""
    @State private var newSkillName = ""
    @State private var newSkillDesc = ""
    @State private var newSkillMd = ""

    var body: some View {
        VStack(spacing: 0) {
            Picker("检查器", selection: $tab) {
                Text("待办").tag(0)
                Text("变更").tag(1)
                Text("记忆").tag(2)
                Text("技能").tag(3)
                if !store.currentEndpoint.isLocal {
                    Text("节点").tag(4)
                }
            }
            .pickerStyle(.segmented)
            .padding(10)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    switch tab {
                    case 0:
                        todosSection
                    case 1:
                        changesSection
                    case 2:
                        memoriesSection
                    case 3:
                        skillsSection
                    case 4:
                        workersSection
                    default:
                        EmptyView()
                    }
                }
                .padding(12)
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
    }

    @ViewBuilder
    private var todosSection: some View {
        let todos = store.activeSessionDetail?.todos ?? []
        if todos.isEmpty {
            Text("当前会话暂无待办事项")
                .font(.caption)
                .foregroundStyle(.secondary)
        } else {
            ForEach(todos) { item in
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: item.status == .completed ? "checkmark.circle.fill" : (item.status == .inProgress ? "clock.fill" : "circle"))
                        .foregroundStyle(item.status == .completed ? .green : (item.status == .inProgress ? .blue : .secondary))
                    Text(item.content)
                        .font(.caption)
                        .strikethrough(item.status == .completed)
                }
            }
        }

        if let usages = store.activeSessionDetail?.usageRecords, !usages.isEmpty {
            Divider().padding(.vertical, 6)
            let totalIn = usages.reduce(Int64(0)) { $0 + $1.usage.inputTokens }
            let totalOut = usages.reduce(Int64(0)) { $0 + $1.usage.outputTokens }
            Text("Token 累计: 输入 \(totalIn) · 输出 \(totalOut)")
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var changesSection: some View {
        let changes = store.activeSessionDetail?.fileChanges ?? []
        let gitDiff = store.activeSessionDetail?.latestDiffPatch ?? ""
        if changes.isEmpty && gitDiff.isEmpty {
            Text("暂无文件修改记录")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        ForEach(changes) { ch in
            DisclosureGroup("\(ch.path) (\(ch.changeKind))") {
                ScrollView(.horizontal) {
                    Text(ch.unifiedDiff)
                        .font(.caption2.monospaced())
                        .textSelection(.enabled)
                }
            }
            .font(.caption.weight(.medium))
        }
        if !gitDiff.isEmpty {
            Divider()
            Text("Git 工作区未推送补丁")
                .font(.caption.weight(.semibold))
            ScrollView(.horizontal) {
                Text(gitDiff)
                    .font(.caption2.monospaced())
                    .textSelection(.enabled)
            }
        }
    }

    @ViewBuilder
    private var memoriesSection: some View {
        Text("项目记忆（随每次任务下发给无状态工作层）")
            .font(.caption2)
            .foregroundStyle(.secondary)

        ForEach(store.memories) { m in
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(m.name)
                        .font(.caption.weight(.semibold))
                    Text("v\(m.version)")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button(role: .destructive) {
                        store.deleteMemory(slug: m.slug)
                    } label: {
                        Image(systemName: "trash")
                            .font(.caption2)
                    }
                    .buttonStyle(.borderless)
                }
                Text(m.body)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
        }

        Divider()
        Text("新增项目记忆").font(.caption.weight(.semibold))
        TextField("标识 Slug (如 coding-style)", text: $newMemSlug)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("标题", text: $newMemName)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("记忆内容", text: $newMemBody)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        Button("保存记忆") {
            let slug = newMemSlug.isEmpty ? UUID().uuidString.prefix(8).lowercased() : newMemSlug
            store.addMemory(slug: String(slug), name: newMemName.isEmpty ? String(slug) : newMemName, type: "project", body: newMemBody)
            newMemSlug = ""; newMemName = ""; newMemBody = ""
        }
        .controlSize(.small)
        .disabled(newMemBody.trimmingCharacters(in: .whitespaces).isEmpty)
    }

    @ViewBuilder
    private var skillsSection: some View {
        Text("技能包（下发任务时自动物化至沙箱）")
            .font(.caption2)
            .foregroundStyle(.secondary)

        ForEach(store.skills) { sk in
            VStack(alignment: .leading, spacing: 3) {
                Text(sk.name).font(.caption.weight(.semibold))
                Text(sk.description).font(.caption2).foregroundStyle(.secondary)
            }
            .padding(8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
        }

        Divider()
        Text("新增技能包").font(.caption.weight(.semibold))
        TextField("技能名称 (如 deploy-check)", text: $newSkillName)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextField("简短描述", text: $newSkillDesc)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
        TextEditor(text: $newSkillMd)
            .font(.caption.monospaced())
            .frame(height: 80)
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.primary.opacity(0.12)))
        Button("添加技能") {
            store.addSkill(name: newSkillName, description: newSkillDesc, skillMd: newSkillMd)
            newSkillName = ""; newSkillDesc = ""; newSkillMd = ""
        }
        .controlSize(.small)
        .disabled(newSkillName.isEmpty || newSkillMd.isEmpty)
    }

    @ViewBuilder
    private var workersSection: some View {
        HStack {
            Text("在线无状态工作层节点")
                .font(.caption.weight(.semibold))
            Spacer()
            Button("刷新") {
                Task { await store.reloadCatalogData() }
            }
            .controlSize(.mini)
        }
        if store.workers.isEmpty {
            Text("暂无在线 Worker。可在终端运行:\n`./bin/harnessd worker --control-url \(store.currentEndpoint.baseURL)`")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
        }
        ForEach(store.workers) { w in
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Circle().fill(w.online ? Color.green : Color.gray).frame(width: 7, height: 7)
                    Text(w.workerId).font(.caption.weight(.semibold))
                    Spacer()
                    Text("槽位 \(w.activeRuns)/\(w.maxConcurrency)")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                Text("\(w.hostname) · \(w.os)/\(w.arch)")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                if !w.labels.isEmpty {
                    let tags = w.labels.map { "\($0.key)=\($0.value)" }.sorted().joined(separator: ", ")
                    Text(tags)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.blue)
                }
            }
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
        }
    }
}
