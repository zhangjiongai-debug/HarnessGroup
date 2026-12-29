import SwiftUI

enum InspectorTab: String, CaseIterable {
    case overview = "工作区"
    case approvals = "审批"
    case activity = "活动"
    case tasks = "任务"
    case workflows = "工作流"
    case schedules = "定时"
    case team = "团队"
    case changes = "变更"
    case artifacts = "产物"
    case direct = "中转"
    case memory = "记忆"
    case skills = "技能"
    case mcp = "MCP"
    case browser = "浏览器"

    static let topTabs = allCases

    var icon: String {
        switch self {
        case .overview: "square.grid.2x2"
        case .approvals: "hand.raised"
        case .activity: "list.bullet.rectangle"
        case .tasks: "checklist"
        case .workflows: "flowchart"
        case .schedules: "clock"
        case .team: "person.2"
        case .changes: "arrow.triangle.branch"
        case .artifacts: "arrow.down.doc"
        case .direct: "arrow.left.arrow.right.circle"
        case .memory: "brain"
        case .skills: "bolt"
        case .mcp: "puzzlepiece.extension"
        case .browser: "globe"
        }
    }
}

struct InspectorColumnView: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var tab: InspectorTab
    @State private var activityFilter: ActivityCategoryDTO? = nil
    @State private var acpAudits: [AcpAuditRecordDTO] = []
    @State private var loadingAcpAudits = false

    var body: some View {
        VStack(spacing: 0) {
            if store.isConnected, !store.isChatOnly, let project = store.currentProject {
                Text(project.name)
                    .font(.body)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .help(project.name)
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 3), count: 5), spacing: 3) {
                ForEach(InspectorTab.topTabs, id: \.self) { item in
                    Button {
                        tab = item
                    } label: {
                        VStack(spacing: 4) {
                            ZStack(alignment: .topTrailing) {
                                Image(systemName: item.icon).font(.system(size: 14)).frame(height: 18)
                                if item == .approvals && !store.allPendingInterrupts.isEmpty {
                                    Text("\(store.allPendingInterrupts.count)")
                                        .font(.system(size: 9, weight: .bold))
                                        .foregroundStyle(.white)
                                        .padding(.horizontal, 4)
                                        .background(Color.orange, in: Capsule())
                                        .offset(x: 10, y: -4)
                                } else if item == .tasks {
                                    let pendingTodos = store.activeSessionDetail?.todos.filter { $0.status != .completed }.count ?? 0
                                    let runningTasks = store.backgroundTasks.filter { $0.status == "running" }.count
                                    let taskBadge = pendingTodos + runningTasks
                                    if taskBadge > 0 {
                                        Text("\(taskBadge)")
                                            .font(.system(size: 9, weight: .bold))
                                            .foregroundStyle(.white)
                                            .padding(.horizontal, 4)
                                            .background(Color.accentColor, in: Capsule())
                                            .offset(x: 10, y: -4)
                                    }
                                }
                            }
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
            if store.isConnected && tab == .browser {
                BrowserPanelView(frames: store.browserFrames, docked: true)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .id(tab)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        if !store.isConnected {
                            Label("等待连接控制层", systemImage: "network.slash").foregroundStyle(.secondary)
                        } else {
                            switch tab {
                            case .overview: overview
                            case .approvals:
                                boardPanel
                                Divider()
                                approvalsSection
                            case .team, .schedules, .workflows: boardPanel
                            case .activity: activitySection
                            case .tasks:
                                boardPanel
                                Divider()
                                Text("后台任务").font(.headline)
                                let runningSubagents = store.backgroundTasks.filter { $0.kind == "subagent" && $0.status == "running" }.count
                                let otherTasks = store.backgroundTasks.filter { $0.kind != "subagent" }
                                if runningSubagents > 0 {
                                    HStack(spacing: 8) {
                                        ProgressView().controlSize(.small)
                                        Text("正在运行 \(runningSubagents) 个子任务")
                                            .font(.callout)
                                            .foregroundStyle(.secondary)
                                        Spacer()
                                    }
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 8)
                                    .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
                                }
                                if runningSubagents == 0 && otherTasks.isEmpty {
                                    Text("暂无后台任务").foregroundStyle(.secondary)
                                }
                                ForEach(otherTasks) { BackgroundTaskCard(task: $0) }
                                Divider()
                                todosSection
                            case .changes: changesSection
                            case .artifacts:
                                ArtifactsView().id("\(store.selectedEndpointID)/\(store.selectedSessionID)")
                            case .direct:
                                DirectToolsView().id("\(store.selectedEndpointID)/\(store.selectedProjectID)")
                            case .memory: memoriesSection
                            case .skills: SkillsPanelView()
                            case .mcp: mcpSection
                            case .browser: EmptyView()
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(16)
                }
                .id(tab)
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
    }

    @ViewBuilder private var overview: some View {
        if store.isChatOnly {
            VStack(alignment: .leading, spacing: 8) {
                Label("纯聊天模式（未绑定项目）", systemImage: "bubble.left.fill")
                    .font(.headline)
                Text("当前会话不向模型提供工具、不克隆仓库、不载入项目规则、技能、记忆或 MCP 服务。会话空闲时可随时绑定项目并保留对话记录。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                let visible = SidebarCatalog.visibleProjects(store.projects)
                if !visible.isEmpty {
                    Menu("绑定到项目…") {
                        ForEach(visible) { p in
                            Button(p.name) {
                                store.bindCurrentSession(toProjectID: p.id, chatOnly: false)
                            }
                        }
                    }
                    .disabled(store.isRunningTurn || store.submitting)
                }
            }
            .padding(10)
            .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
            Divider()
        } else if let project = store.currentProject, !project.defaultRepoUrl.isEmpty {
            Text(project.defaultRepoUrl).font(.callout).textSelection(.enabled).foregroundStyle(.secondary)
            Label(project.defaultBranch, systemImage: "arrow.triangle.branch").font(.callout)
            Divider()
        }
        Text("选择上方功能查看对应配置与状态")
            .font(.callout)
            .foregroundStyle(.secondary)
    }

    @ViewBuilder private var mcpSection: some View {
        let enabled = store.currentProject?.enabledServers(store.mcpServers) ?? []
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("MCP 服务（\(enabled.count)）").font(.headline)
                Spacer()
                if !store.isChatOnly {
                    Button("选择工作区服务…") { store.editProject(new: false) }
                        .controlSize(.small)
                }
            }
            if store.isChatOnly {
                Text("当前为纯聊天会话，不加载项目或全局 MCP 服务。绑定项目后即可启用。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
            } else if !store.supportsProjectPolicy {
                Text("旧版控制端，无法确认启用范围")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else if enabled.isEmpty {
                Text("当前未启用服务")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                Text("当前会话工具发现与连接状态")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                ForEach(enabled) { server in
                    let status = store.activeSessionDetail?.mcpDiscovery?.servers?.first(where: { $0.serverId == server.id })
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 6) {
                            Text(server.name).font(.callout.weight(.medium))
                            Spacer()
                            mcpStateBadge(status)
                            if !store.activeRunID.isEmpty,
                               status?.state == .failed || status?.state == .disconnected || (status?.error?.isEmpty == false) {
                                Button("重试") {
                                    store.retryMcpServer(server.id)
                                }
                                .controlSize(.mini)
                            }
                        }
                        if let status {
                            if status.state == .connecting {
                                HStack(spacing: 6) {
                                    ProgressView().controlSize(.mini)
                                    Text("正在连接并发现工具…").font(.caption).foregroundStyle(.secondary)
                                }
                            } else if let error = status.error, !error.isEmpty {
                                Label(error, systemImage: "exclamationmark.triangle").font(.caption).foregroundStyle(.orange)
                            } else if let tools = status.tools, !tools.isEmpty {
                                Text(tools.joined(separator: "\n")).font(.caption.monospaced()).textSelection(.enabled)
                            } else {
                                Text("已连接，未发现工具").font(.caption).foregroundStyle(.secondary)
                            }
                        } else {
                            Text("暂无发现记录").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func mcpStateBadge(_ status: McpServerStatusDTO?) -> some View {
        let state = status?.state
        if state == .connecting {
            Text("连接中").font(.caption2).foregroundStyle(.blue)
        } else if state == .failed || (status?.error?.isEmpty == false) {
            Text("失败").font(.caption2).foregroundStyle(.orange)
        } else if state == .connected || status != nil {
            Text("已连接").font(.caption2).foregroundStyle(.green)
        } else {
            Text("未连接").font(.caption2).foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var boardPanel: some View {
        CollaborationPanel(tab: tab).id("\(store.selectedEndpointID)/\(store.selectedProjectID)/\(tab.rawValue)")
    }

    @ViewBuilder
    private var approvalsSection: some View {
        HStack {
            Text("待审批队列").font(.headline)
            Spacer()
            Button {
                Task { await store.refreshPendingInterrupts() }
            } label: {
                Image(systemName: "arrow.clockwise")
            }
            .buttonStyle(.plain).help("刷新待审批列表")
        }

        if store.pendingInterrupts.isEmpty {
            Text("当前会话暂无待审批项").font(.callout).foregroundStyle(.secondary)
        } else {
            ForEach(store.pendingInterrupts) { req in
                ApprovalCardView(request: req)
            }
        }

        if !store.otherSessionPendingInterrupts.isEmpty {
            Divider()
            Label("其他会话待审批（\(store.otherSessionPendingInterrupts.count)）", systemImage: "bell.badge.fill")
                .font(.headline).foregroundStyle(.orange)
            ForEach(store.otherSessionPendingInterrupts) { req in
                HStack(spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        let sessTitle = store.sessions.first(where: { $0.id == req.sessionId })?.title ?? req.sessionId
                        Text(sessTitle).font(.callout.weight(.medium)).lineLimit(1)
                        Text("\(req.toolName) · \(req.reason)").font(.caption).foregroundStyle(.secondary).lineLimit(2)
                    }
                    Spacer()
                    Button("切换") {
                        store.focusSessionResolvingProject(req.sessionId)
                    }
                    .controlSize(.small)
                }
                .padding(8)
                .background(Color.orange.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
            }
        }

        Divider()
        let grants = store.activeSessionDetail?.sessionGrants ?? []
        HStack {
            Text("本会话已授予（\(grants.count)）").font(.headline)
            Spacer()
            if !grants.isEmpty {
                Button("全部撤销", role: .destructive) {
                    store.revokeSessionGrant(revokeAll: true)
                }
                .controlSize(.small)
            }
        }
        if grants.isEmpty {
            Text("当前会话尚未授予持久化工具或命令前缀权限。").font(.caption).foregroundStyle(.secondary)
        } else {
            ForEach(grants) { g in
                HStack(spacing: 8) {
                    Image(systemName: g.kind == .commandPrefix ? "terminal" : "checkmark.seal")
                        .foregroundStyle(.blue)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(g.value).font(.callout.monospaced())
                        Text(g.kind == .commandPrefix ? "命令前缀授权（本会话）" : "工具授权（本会话）")
                            .font(.caption2).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("撤销", role: .destructive) {
                        store.revokeSessionGrant(g.id)
                    }
                    .controlSize(.small)
                }
                .padding(8)
                .background(Color.secondary.opacity(0.07), in: RoundedRectangle(cornerRadius: 8))
            }
        }

        Divider()
        DisclosureGroup("生效的拒绝规则参考") {
            VStack(alignment: .leading, spacing: 6) {
                if !store.deniedCommandPrefixes.isEmpty {
                    Text("自定义禁止命令前缀").font(.caption.weight(.semibold))
                    ForEach(store.deniedCommandPrefixes, id: \.self) { p in
                        Text("• \(p)").font(.caption.monospaced()).foregroundStyle(.red)
                    }
                    Divider()
                }
                Text("内置强制禁止命令").font(.caption.weight(.semibold))
                ForEach(PermissionRuleValidator.builtinForbiddenCommands, id: \.self) { c in
                    Text("• \(c)").font(.caption.monospaced()).foregroundStyle(.secondary)
                }
            }
            .padding(.top, 4)
        }
        .font(.callout)
    }

    @ViewBuilder
    private var activitySection: some View {
        let detail = store.activeSessionDetail
        let usage = ConversationUsage(detail)
        let allLogs = detail?.activityLogs ?? []
        let filteredLogs = activityFilter == nil ? allLogs : allLogs.filter { $0.category == activityFilter }

        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text("活动日志").font(.headline)
                Spacer()
                Button {
                    store.exportDiagnosticsBundle()
                } label: {
                    HStack(spacing: 4) {
                        if store.exportingDiagnostics {
                            ProgressView().controlSize(.mini)
                        } else {
                            Image(systemName: "arrow.down.doc")
                        }
                        Text(store.exportingDiagnostics ? "导出中…" : "导出诊断日志…")
                    }
                }
                .controlSize(.small)
                .disabled(!store.isConnected || store.exportingDiagnostics)
                .help("下载当前（或最近一次）会话的控制端、工作端与客户端日志压缩包")
            }
            Text("汇总钩子、压缩、后台、记忆、委派、目标、标题与辅助调用事件")
                .font(.caption).foregroundStyle(.secondary)
            if let notice = store.diagnosticsExportNotice, !notice.isEmpty {
                Text(notice)
                    .font(.caption)
                    .foregroundStyle(notice.hasPrefix("导出诊断日志失败") ? Color.red : Color.secondary)
                    .textSelection(.enabled)
                    .padding(7)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 6))
            }

            // Configured hooks summary (aligned with HarnessStudio ActivityPanel)
            let hooks = store.currentProject?.defaultPolicy?.hooks ?? []
            Text(
                hooks.isEmpty
                    ? "已配置钩子：无"
                    : "已配置钩子：" + hooks.map { "\($0.stage ?? "HOOK"):\($0.matcher ?? "*")" }.joined(separator: "  ")
            )
            .font(.caption2.monospaced())
            .foregroundStyle(.secondary)

            // ACP Delegation Audit Log (X02)
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("外部智能体审计（ACP）").font(.subheadline.weight(.semibold))
                    Spacer()
                    Button {
                        Task { await loadAcpAudits() }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                    }
                    .buttonStyle(.borderless)
                    .disabled(loadingAcpAudits)
                    .help("刷新 ACP 审计记录")
                }
                if acpAudits.isEmpty {
                    Text("暂无外部智能体委派记录").font(.caption).foregroundStyle(.secondary)
                } else {
                    ForEach(acpAudits.prefix(15)) { rec in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack {
                                Text("acp:\(rec.agent)").font(.caption.weight(.medium))
                                Text(rec.stopReason)
                                    .font(.caption2)
                                    .foregroundStyle(rec.error?.isEmpty == false ? Color.red : Color.secondary)
                                Spacer()
                                Text("\(max(0, rec.durationMs / 1000))s")
                                    .font(.caption2.monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }
                            Text("会话 \(rec.acpSessionID) · 工具 \(rec.toolCalls) 次 · 改动 \(rec.filesChanged.count) 个文件" + ((rec.worktree ?? "").isEmpty ? "" : " · 工作树 \(rec.worktree!)"))
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            if let err = rec.error, !err.isEmpty {
                                Text(err).font(.caption2).foregroundStyle(.red).lineLimit(2)
                            }
                        }
                        .padding(6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 6))
                    }
                }
            }
            .task(id: "\(store.selectedEndpointID)-\(store.selectedProjectID)-\(store.selectedSessionID)-\(allLogs.count)") {
                await loadAcpAudits()
            }

            // Cumulative Usage Breakdown & G3 Physical Request / Cache Reconciliation (S13 / G3)
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("会话用量明细（含压缩前历史）").font(.subheadline.weight(.semibold))
                    Spacer()
                    Text("\(SidebarCatalog.tokenText(usage.totalHistoryTokens)) tokens")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                if usage.categoryBreakdown.isEmpty {
                    Text("尚无模型调用记录").font(.caption).foregroundStyle(.secondary)
                } else {
                    Text("物理请求 \(usage.totalPhysicalAttempts) 次 · 缓存命中 \(SidebarCatalog.tokenText(usage.totalCacheReadTokens)) · 未缓存输入 \(SidebarCatalog.tokenText(usage.totalUncachedInputTokens)) · 未报告 \(SidebarCatalog.tokenText(usage.totalCacheUnreportedInputTokens))")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                    ForEach(usage.categoryBreakdown) { item in
                        HStack(spacing: 6) {
                            Text(item.label)
                                .font(.caption.weight(.medium))
                                .frame(width: 68, alignment: .leading)
                            Text(item.physicalAttempts > item.callCount
                                ? "\(item.callCount) 次/\(item.physicalAttempts) 物理"
                                : "\(item.callCount) 次")
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.secondary)
                            Spacer()
                            Text("入 \(SidebarCatalog.tokenText(item.inputTokens)) / 出 \(SidebarCatalog.tokenText(item.outputTokens))")
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                    }
                    if !usage.runReconciliations.isEmpty {
                        Divider().padding(.vertical, 2)
                        Text("按 Run 物理请求与缓存对账").font(.caption.weight(.semibold))
                        ForEach(usage.runReconciliations.prefix(8)) { run in
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(run.runId.count > 12 ? String(run.runId.prefix(12)) : run.runId)
                                        .font(.caption2.monospaced().weight(.medium))
                                    Text("逻辑 \(run.logicalRounds) 轮 · 物理 \(run.physicalAttempts) 次")
                                        .font(.caption2.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                    Spacer()
                                    Text(run.categories.joined(separator: "/"))
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                                Text("缓存命中 \(SidebarCatalog.tokenText(run.cacheReadTokens)) · 未缓存输入 \(SidebarCatalog.tokenText(run.uncachedInputTokens)) · 未报告 \(SidebarCatalog.tokenText(run.cacheUnreportedInputTokens))")
                                    .font(.caption2.monospacedDigit())
                                    .foregroundStyle(.secondary)
                                if !run.retryReasons.isEmpty {
                                    Text("重试原因：\(run.retryReasons.joined(separator: "；"))")
                                        .font(.caption2)
                                        .foregroundStyle(.orange)
                                        .lineLimit(2)
                                }
                            }
                            .padding(6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 6))
                        }
                    }
                }
            }
            .padding(9)
            .background(Color.secondary.opacity(0.07), in: RoundedRectangle(cornerRadius: 8))

            // Category filter pills
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 5) {
                    activityFilterChip(title: "全部", category: nil)
                    ForEach([
                        ActivityCategoryDTO.compaction,
                        .background,
                        .memory,
                        .subagent,
                        .hook,
                        .goal,
                        .title,
                        .mcp,
                        .session,
                    ], id: \.self) { cat in
                        activityFilterChip(title: cat.displayName, category: cat)
                    }
                }
            }

            Divider()

            if filteredLogs.isEmpty {
                Text(allLogs.isEmpty ? "当前会话暂无活动记录" : "该分类下暂无记录")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(filteredLogs.reversed()) { entry in
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 6) {
                            Text(entry.source.isEmpty ? entry.category.displayName : entry.source)
                                .font(.caption.bold())
                                .foregroundStyle(Color.accentColor)
                            if !entry.runId.isEmpty {
                                Text(String(entry.runId.prefix(8)))
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(.tertiary)
                            }
                            Spacer()
                            if entry.createdAtUnixMs > 0 {
                                Text(entry.createdDate, format: .dateTime.hour().minute().second())
                                    .font(.caption2.monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Text(entry.summary)
                            .font(.caption)
                            .textSelection(.enabled)
                        if !entry.detail.isEmpty {
                            Text(entry.detail)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(3)
                                .textSelection(.enabled)
                        }
                    }
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
                }
            }
        }
    }

    private func activityFilterChip(title: String, category: ActivityCategoryDTO?) -> some View {
        let selected = activityFilter == category
        return Button {
            activityFilter = category
        } label: {
            Text(title)
                .font(.caption2.weight(selected ? .semibold : .regular))
                .foregroundStyle(selected ? Color.white : Color.secondary)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(
                    Capsule().fill(selected ? Color.accentColor : Color.secondary.opacity(0.12))
                )
        }
        .buttonStyle(.plain)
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
                TodoProgressRow(
                    item: item, running: store.compactStartedAt == nil && (store.isRunningTurn || store.submitting),
                    run: store.runStatus, inspector: true
                ).font(.callout)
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
        ChangesPanelView()
    }

    @ViewBuilder
    private var memoriesSection: some View {
        MemoryPanelView()
    }

    private func loadAcpAudits() async {
        guard let client = store.activeClient else {
            acpAudits = []
            return
        }
        let pid = store.selectedProjectID
        let sid = store.selectedSessionID
        loadingAcpAudits = true
        defer { loadingAcpAudits = false }
        if let list = try? await client.listAcpAudit(
            projectID: pid,
            sessionID: sid,
            limit: 50
        ), store.activeClient === client, pid == store.selectedProjectID, sid == store.selectedSessionID {
            acpAudits = list
        }
    }

}
