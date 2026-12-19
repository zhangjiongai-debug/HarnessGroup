import SwiftUI

/// 左栏工作区名/会话名的文字色：平时略灰，选中或鼠标划过时更亮（与 HarnessStudio 一致）。
enum SidebarRowText {
    static func color(emphasized: Bool) -> Color {
        emphasized ? .primary : Color.primary.opacity(0.62)
    }
}

/// 左栏行：无底色按钮，鼠标划过时显示浅灰底。
private struct SidebarRowButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .hoverFill(RoundedRectangle(cornerRadius: 7), opacity: 0.06)
            .opacity(configuration.isPressed ? 0.65 : 1)
    }
}

/// 分组标题（「项目」/「最近会话」）：点击折叠/展开；右侧操作图标只在鼠标放在这一行上时显示。
private struct SidebarSectionHeader: View {
    let title: String
    @Binding var expanded: Bool
    var addTitle: String? = nil
    var addDisabled = false
    var addAction: (() -> Void)? = nil
    @State private var hovered = false

    var body: some View {
        HStack(spacing: 0) {
            Button {
                withAnimation(.easeInOut(duration: 0.15)) { expanded.toggle() }
            } label: {
                Text(title)
                    .font(.headline)
                    .foregroundStyle(.secondary)
                    .padding(.leading, 6)
                    .frame(maxWidth: .infinity, minHeight: 24, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(expanded ? "已展开" : "已折叠")
            if let addAction, let addTitle, hovered {
                Button(action: addAction) {
                    Image(systemName: "plus")
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(addTitle)
                .accessibilityLabel(addTitle)
                .disabled(addDisabled)
            }
        }
        .background(Color.primary.opacity(hovered ? 0.08 : 0), in: RoundedRectangle(cornerRadius: 5))
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .padding(.horizontal, 2)
    }
}

/// 「新会话」按钮的气泡图标：带小尾巴的圆圈加号（与 HarnessStudio 一致）。
private struct NewSessionBubbleIcon: View {
    var body: some View {
        ZStack {
            Path { path in
                path.addArc(
                    center: CGPoint(x: 7, y: 7), radius: 5.6,
                    startAngle: .degrees(155), endAngle: .degrees(465), clockwise: false)
                path.addLine(to: CGPoint(x: 2, y: 12.5))
            }
            .stroke(style: StrokeStyle(lineWidth: 1.25, lineCap: .round))
            Image(systemName: "plus")
                .font(.system(size: 7, weight: .bold))
        }
        .frame(width: 14, height: 14)
        .accessibilityHidden(true)
    }
}

private struct OpenFolderIcon: Shape {
    func path(in rect: CGRect) -> Path {
        // Draw only the visible rear edge and the forward-tilted flap.
        Path { p in
            p.move(to: CGPoint(x: 1, y: 11))
            p.addLine(to: CGPoint(x: 1, y: 2))
            p.addQuadCurve(to: CGPoint(x: 2.5, y: 0.8), control: CGPoint(x: 1, y: 0.8))
            p.addLine(to: CGPoint(x: 5.5, y: 0.8))
            p.addLine(to: CGPoint(x: 7.5, y: 2.5))
            p.addLine(to: CGPoint(x: 12.5, y: 2.5))
            p.addQuadCurve(to: CGPoint(x: 14, y: 4), control: CGPoint(x: 14, y: 2.5))
            p.addLine(to: CGPoint(x: 14, y: 5))
            p.move(to: CGPoint(x: 1, y: 11))
            p.addLine(to: CGPoint(x: 3.5, y: 6))
            p.addQuadCurve(to: CGPoint(x: 5, y: 5), control: CGPoint(x: 4, y: 5))
            p.addLine(to: CGPoint(x: 15, y: 5))
            p.addQuadCurve(to: CGPoint(x: 15.4, y: 6.2), control: CGPoint(x: 16, y: 5))
            p.addLine(to: CGPoint(x: 13, y: 11.2))
            p.addQuadCurve(to: CGPoint(x: 11.5, y: 12), control: CGPoint(x: 12.6, y: 12))
            p.addLine(to: CGPoint(x: 2, y: 12))
            p.addQuadCurve(to: CGPoint(x: 1, y: 11), control: CGPoint(x: 1, y: 12))
        }
        .applying(CGAffineTransform(scaleX: rect.width / 16, y: rect.height / 13))
    }
}

struct WorkspaceSidebar: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var updater: AppUpdater
    @Environment(\.openSettings) private var openSettings
    @AppStorage("sidebar.projectsExpanded") private var projectsExpanded = true
    @AppStorage("sidebar.recentExpanded") private var recentExpanded = true
    @State private var search = ""
    @State private var collapsed: Set<String> = []
    @State private var showAll: Set<String> = []
    @State private var showAllRecent = false
    @State private var deleting: SessionSummaryDTO?
    @State private var hoveredProject: String?
    @State private var hoveredSession: String?
    @State private var settingsHovered = false

    private let collapsedSessionLimit = 5
    private let recentLimit = 10

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    newSessionButton
                        .padding(.vertical, 4)
                    searchField
                        .padding(.bottom, 4)
                    projectsSection
                        .padding(.top, 8)
                    recentSection
                        .padding(.top, 10)
                }
                .padding(.horizontal, 8)
                .padding(.top, 4)
                .padding(.bottom, 8)
            }
            settingsFooter
        }
        // Needed on the sidebar column AND on the split view: each owns a system toggle.
        .modifier(UseCustomSidebarToggle())
        .onChange(of: store.selectedEndpointID) {
            search = ""
            collapsed = []
            showAll = []
            showAllRecent = false
        }
        .onChange(of: store.selectedSessionID) {
            collapsed.remove(store.selectedProjectID)
        }
        .alert(
            "删除会话？", isPresented: .init(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), presenting: deleting
        ) { item in
            Button("删除", role: .destructive) { store.deleteSession(item.id) }
            Button("取消", role: .cancel) {}
        } message: {
            Text("将从控制层删除「\($0.title)」及其消息。")
        }
    }

    // MARK: 新会话

    private var newSessionButton: some View {
        Button {
            store.createNewSession()
        } label: {
            HStack(spacing: 6) {
                NewSessionBubbleIcon()
                Text("新会话")
                    .font(.system(size: 14, weight: .semibold))
            }
            .foregroundStyle(.primary)
            .frame(maxWidth: .infinity, minHeight: 38)
            .background(.primary.opacity(0.15), in: RoundedRectangle(cornerRadius: 10))
            .overlay {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(.primary.opacity(0.2), lineWidth: 0.5)
            }
            .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain)
        .help("新建会话（⌘N）")
        .disabled(!store.isConnected || store.isConnecting)
    }

    private var searchField: some View {
        HStack {
            Image(systemName: "magnifyingglass")
            TextField("搜索项目和会话", text: $search)
                .textFieldStyle(.plain)
            if !search.isEmpty {
                Button {
                    search = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                }
                .help("清除搜索").buttonStyle(.plain)
            }
        }
        .padding(8)
        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 9))
        .padding(.horizontal, 3)
    }

    private var query: String { search.trimmingCharacters(in: .whitespacesAndNewlines) }

    // MARK: 项目

    private var visibleProjects: [ProjectDTO] {
        SidebarCatalog.visibleProjects(store.projects)
    }

    @ViewBuilder private var projectsSection: some View {
        SidebarSectionHeader(
            title: "项目", expanded: $projectsExpanded, addTitle: "新建项目",
            addDisabled: !store.isConnected
        ) {
            store.editProject(new: true)
        }
        if projectsExpanded || !query.isEmpty {
            let grouped = Dictionary(grouping: store.sessions, by: \.projectId)
            let q = query
            let projects = visibleProjects.compactMap { project -> (ProjectDTO, [SessionSummaryDTO])? in
                let items = grouped[project.id] ?? []
                if q.isEmpty || project.name.localizedCaseInsensitiveContains(q) { return (project, items) }
                let matches = items.filter { $0.title.localizedCaseInsensitiveContains(q) }
                return matches.isEmpty ? nil : (project, matches)
            }
            if projects.isEmpty {
                Text(
                    !q.isEmpty
                        ? "没有匹配的项目" : store.isConnecting ? "正在连接…" : store.isConnected ? "暂无项目" : "等待连接控制层"
                )
                    .font(.callout).foregroundStyle(.tertiary)
                    .padding(.leading, 8).frame(minHeight: 27)
            }
            ForEach(projects, id: \.0.id) { project, items in
                projectRow(project)
                if !query.isEmpty || !collapsed.contains(project.id) {
                    projectSessions(project, items: items)
                }
            }
        }
    }

    private func projectRow(_ project: ProjectDTO) -> some View {
        let active = store.selectedProjectID == project.id
        let expanded = !collapsed.contains(project.id)
        let hovered = hoveredProject == project.id
        let busy = (store.sessions.first { $0.projectId == project.id && !$0.activeRunId.isEmpty }) != nil
        return HStack(spacing: 0) {
            Button {
                if !active { store.selectProject(project.id) }
                withAnimation(.easeInOut(duration: 0.15)) {
                    if expanded { collapsed.insert(project.id) } else { collapsed.remove(project.id) }
                }
            } label: {
                HStack(spacing: 8) {
                    Group {
                        if expanded {
                            OpenFolderIcon()
                                .stroke(style: StrokeStyle(lineWidth: 1.1, lineCap: .round, lineJoin: .round))
                                .frame(width: 16, height: 13)
                        } else {
                            Image(systemName: "folder").font(.system(size: 14))
                        }
                    }
                    .frame(width: 17)
                        .accessibilityHidden(true)
                    Text(project.name)
                        .fontWeight(active ? .semibold : .regular)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if busy { ProgressView().controlSize(.small) }
                }
                .foregroundStyle(SidebarRowText.color(emphasized: active || hovered))
                .padding(.leading, 8)
                .padding(.trailing, 8)
                .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(expanded ? "已展开" : "已折叠")
            if hovered {
                Button {
                    collapsed.remove(project.id)
                    store.selectProject(project.id, create: true)
                } label: {
                    Image(systemName: "square.and.pencil")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .frame(width: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("在此项目新建会话")
                .accessibilityLabel("新建会话")
            }
        }
        .padding(.trailing, 4)
        .background {
            if active {
                RoundedRectangle(cornerRadius: 9).fill(.primary.opacity(0.08))
            }
        }
        .contentShape(Rectangle())
        .onHover { inside in
            if inside {
                hoveredProject = project.id
            } else if hoveredProject == project.id {
                hoveredProject = nil
            }
        }
        .contextMenu {
            Button("在此项目新建会话") { store.selectProject(project.id, create: true) }
            Button(expanded ? "折叠会话" : "展开会话") {
                if expanded { collapsed.insert(project.id) } else { collapsed.remove(project.id) }
            }
            Button("切换到此项目") { store.selectProject(project.id) }
        }
    }

    @ViewBuilder private func projectSessions(_ project: ProjectDTO, items: [SessionSummaryDTO]) -> some View {
        if items.isEmpty {
            Text("暂无聊天").foregroundStyle(.tertiary)
                .font(.callout)
                .padding(.leading, 25).frame(minHeight: 27)
        } else {
            let selectedHidden =
                items.dropFirst(collapsedSessionLimit).contains { $0.id == store.selectedSessionID }
            let showAllHere =
                showAll.contains(project.id) || items.count <= collapsedSessionLimit || selectedHidden
            ForEach(showAllHere ? items : Array(items.prefix(collapsedSessionLimit))) { session in
                sessionRow(session, nested: true)
            }
            if items.count > collapsedSessionLimit && !selectedHidden {
                listToggleRow(
                    total: items.count, expanded: showAllHere, leading: 25
                ) {
                    if showAllHere { showAll.remove(project.id) } else { showAll.insert(project.id) }
                }
            }
        }
    }

    // MARK: 最近会话

    @ViewBuilder private var recentSection: some View {
        let recent = SidebarCatalog.recentSessions(store.sessions, query: query)
        if !recent.isEmpty {
            SidebarSectionHeader(title: "最近会话", expanded: $recentExpanded)
            if recentExpanded {
                let visible = showAllRecent ? recent : Array(recent.prefix(recentLimit))
                ForEach(visible) { session in
                    sessionRow(session, nested: false)
                }
                if recent.count > recentLimit {
                    listToggleRow(total: recent.count, expanded: showAllRecent, leading: 6) {
                        showAllRecent.toggle()
                    }
                }
            }
        }
    }

    private func sessionRow(_ session: SessionSummaryDTO, nested: Bool) -> some View {
        let selected = session.id == store.selectedSessionID
        let hovered = hoveredSession == session.id + (nested ? "#n" : "#r")
        let running = selected ? store.isRunningTurn : !session.activeRunId.isEmpty
        return Button {
            if session.projectId != store.selectedProjectID || store.selectedSessionID.isEmpty {
                store.selectProject(session.projectId, session: session.id)
            } else if !selected {
                Task { await store.selectSession(session.id) }
            }
        } label: {
            HStack {
                Text(session.title)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
                if running { ProgressView().controlSize(.small) }
            }
            .foregroundStyle(SidebarRowText.color(emphasized: selected || hovered))
            .padding(.leading, nested ? 25 : 6)
            .padding(.trailing, 8)
            .frame(maxWidth: .infinity, minHeight: 27, alignment: .leading)
            .contentShape(Rectangle())
            .background {
                if selected {
                    RoundedRectangle(cornerRadius: 7).fill(.primary.opacity(0.08))
                } else if hovered {
                    RoundedRectangle(cornerRadius: 7).fill(.primary.opacity(0.05))
                }
            }
        }
        .buttonStyle(.plain)
        .onHover { inside in
            let key = session.id + (nested ? "#n" : "#r")
            if inside {
                hoveredSession = key
            } else if hoveredSession == key {
                hoveredSession = nil
            }
        }
        .help(
            "\(session.title) · \(session.messageCount) 条消息"
                + (session.warmWorkerId.isEmpty ? "" : " · \(session.warmWorkerId)")
        )
        .contextMenu {
            Button("删除会话…", role: .destructive) { deleting = session }
        }
    }

    /// 「…」/「收起」行：折叠时只显示深灰底的省略号，展开后显示「收起」（与 HarnessStudio 一致）。
    private func listToggleRow(total: Int, expanded: Bool, leading: CGFloat, toggle: @escaping () -> Void) -> some View {
        Button {
            withAnimation(.easeInOut(duration: 0.15)) { toggle() }
        } label: {
            HStack(spacing: 5) {
                if expanded {
                    Image(systemName: "chevron.up")
                        .font(.system(size: 10, weight: .semibold))
                        .frame(width: 12)
                    Text("收起")
                        .font(.callout)
                    Spacer(minLength: 0)
                } else {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(width: 26, height: 16)
                        .background(RoundedRectangle(cornerRadius: 5).fill(Color.gray.opacity(0.3)))
                    Spacer(minLength: 0)
                }
            }
            .foregroundStyle(.secondary)
            .padding(.leading, leading)
            .padding(.trailing, 8)
            .frame(minHeight: 24)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(expanded ? "收起会话列表" : "显示全部 \(total) 个会话")
    }

    // MARK: 底部设置

    private var settingsFooter: some View {
        HStack(spacing: 4) {
            Button {
                openSettings()
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "gearshape")
                        .font(.system(size: 14))
                        .frame(width: 17)
                        .accessibilityHidden(true)
                    Text("设置")
                    Spacer(minLength: 0)
                }
                .foregroundStyle(SidebarRowText.color(emphasized: settingsHovered))
                .padding(.horizontal, 8)
                .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                .contentShape(Rectangle())
                .background(HoverTracker(hovering: $settingsHovered))
            }
            .buttonStyle(.plain)
            .help("设置（⌘,）")
            updateBadge
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }

    /// 原来显示版本号的位置：后台已发现并下载好新版客户端时显示一个小图标，点击立即更新。
    @ViewBuilder private var updateBadge: some View {
        if let version = updater.backgroundUpdateVersion {
            Button {
                updater.installBackgroundUpdate()
            } label: {
                Group {
                    if updater.backgroundInstalling {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "arrow.down.circle.fill")
                            .font(.system(size: 16, weight: .medium))
                            .foregroundStyle(Color.accentColor)
                    }
                }
                .frame(width: 26, height: 26)
                .contentShape(Rectangle())
                .hoverFill(Circle(), opacity: 0.08)
            }
            .buttonStyle(.plain)
            .disabled(updater.backgroundInstalling)
            .help(
                updater.backgroundUpdateReady
                    ? "发现新版本 v\(version)，点击立即更新"
                    : "发现新版本 v\(version)，正在后台下载，点击后下载完成即更新"
            )
            .accessibilityLabel("更新到 v\(version)")
        }
    }
}
