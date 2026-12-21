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
    @State private var deleting: ScopedSession?
    @State private var renaming: ScopedSession?
    @State private var renameDraft = ""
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
        .onChange(of: store.selectedSessionID) {
            collapsed.remove("\(store.selectedEndpointID)/\(store.selectedProjectID)")
        }
        .alert(
            "删除会话？", isPresented: .init(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), presenting: deleting
        ) { item in
            Button("删除", role: .destructive) { store.deleteSession(item.session.id, endpointID: item.endpointID) }
            Button("取消", role: .cancel) {}
        } message: {
            Text("将从控制层删除「\($0.session.title)」及其消息。")
        }
        .alert(
            "重命名会话",
            isPresented: .init(get: { renaming != nil }, set: { if !$0 { renaming = nil } }),
            presenting: renaming
        ) { item in
            TextField("输入新标题", text: $renameDraft)
            Button("保存") {
                store.renameSession(item.session.id, title: renameDraft, endpointID: item.endpointID)
                renaming = nil
            }
            .disabled(renameDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("取消", role: .cancel) { renaming = nil }
        } message: { _ in
            Text("手动重命名后，自动标题将不再覆盖该会话标题。")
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
        .contextMenu {
            Button("在当前工作区新建会话") { store.createNewSession() }
            if store.supportsSessionState {
                Button("新建纯聊天会话（不绑定项目）") { store.createChatOnlySession() }
            }
        }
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

    private var visibleProjects: [ScopedProject] {
        store.allVisibleProjects
    }

    @ViewBuilder private var projectsSection: some View {
        SidebarSectionHeader(
            title: "项目", expanded: $projectsExpanded, addTitle: "新建项目",
            addDisabled: !store.hasAnyConnectedEndpoint
        ) {
            store.editProject(new: true)
        }
        if projectsExpanded || !query.isEmpty {
            let q = query
            let projects = visibleProjects.compactMap { scoped -> (ScopedProject, [ScopedSession])? in
                let items = store.sessions(for: scoped.endpointID)
                    .filter { $0.projectId == scoped.project.id }
                    .map { ScopedSession(endpointID: scoped.endpointID, endpointName: scoped.endpointName, session: $0) }
                if q.isEmpty || scoped.project.name.localizedCaseInsensitiveContains(q) || scoped.endpointName.localizedCaseInsensitiveContains(q) {
                    return (scoped, items)
                }
                let matches = items.filter { $0.session.title.localizedCaseInsensitiveContains(q) }
                return matches.isEmpty ? nil : (scoped, matches)
            }
            if projects.isEmpty {
                Text(
                    !q.isEmpty
                        ? "没有匹配的项目" : store.isAnyEndpointConnecting ? "正在连接…" : store.hasAnyConnectedEndpoint ? "暂无项目" : "等待连接控制层"
                )
                    .font(.callout).foregroundStyle(.tertiary)
                    .padding(.leading, 8).frame(minHeight: 27)
            }
            ForEach(projects, id: \.0.id) { scoped, items in
                projectRow(scoped)
                if !query.isEmpty || !collapsed.contains(scoped.id) {
                    projectSessions(scoped, items: items)
                }
            }
        }
    }

    private func projectRow(_ scoped: ScopedProject) -> some View {
        let project = scoped.project
        let active = store.selectedEndpointID == scoped.endpointID && store.selectedProjectID == project.id
        let expanded = !collapsed.contains(scoped.id)
        let hovered = hoveredProject == scoped.id
        let showEndpointBadge = store.endpoints.count > 1
        return HStack(spacing: 0) {
            Button {
                if !active { store.focusProject(endpointID: scoped.endpointID, projectID: project.id) }
                withAnimation(.easeInOut(duration: 0.15)) {
                    if expanded { collapsed.insert(scoped.id) } else { collapsed.remove(scoped.id) }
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
                    if showEndpointBadge && !hovered {
                        Text(scoped.endpointName)
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .frame(maxWidth: 68, alignment: .trailing)
                    }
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
                    collapsed.remove(scoped.id)
                    store.focusProject(endpointID: scoped.endpointID, projectID: project.id, create: true)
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
                hoveredProject = scoped.id
            } else if hoveredProject == scoped.id {
                hoveredProject = nil
            }
        }
        .help(showEndpointBadge ? "\(project.name) · 控制层：\(scoped.endpointName)" : project.name)
        .contextMenu {
            Button("在此项目新建会话") { store.focusProject(endpointID: scoped.endpointID, projectID: project.id, create: true) }
            Button(expanded ? "折叠会话" : "展开会话") {
                if expanded { collapsed.insert(scoped.id) } else { collapsed.remove(scoped.id) }
            }
            Button("切换到此项目") { store.focusProject(endpointID: scoped.endpointID, projectID: project.id) }
        }
    }

    @ViewBuilder private func projectSessions(_ scoped: ScopedProject, items: [ScopedSession]) -> some View {
        if items.isEmpty {
            Text("暂无聊天").foregroundStyle(.tertiary)
                .font(.callout)
                .padding(.leading, 25).frame(minHeight: 27)
        } else {
            let selectedHidden =
                items.dropFirst(collapsedSessionLimit).contains {
                    $0.endpointID == store.selectedEndpointID && $0.session.id == store.selectedSessionID
                }
            let showAllHere =
                showAll.contains(scoped.id) || items.count <= collapsedSessionLimit || selectedHidden
            ForEach(showAllHere ? items : Array(items.prefix(collapsedSessionLimit))) { item in
                sessionRow(item, nested: true)
            }
            if items.count > collapsedSessionLimit && !selectedHidden {
                listToggleRow(
                    total: items.count, expanded: showAllHere, leading: 25
                ) {
                    if showAllHere { showAll.remove(scoped.id) } else { showAll.insert(scoped.id) }
                }
            }
        }
    }

    // MARK: 最近会话

    @ViewBuilder private var recentSection: some View {
        let recent = store.allRecentSessions(query: query)
        if !recent.isEmpty {
            SidebarSectionHeader(title: "最近会话", expanded: $recentExpanded)
            if recentExpanded {
                let visible = showAllRecent ? recent : Array(recent.prefix(recentLimit))
                ForEach(visible) { item in
                    sessionRow(item, nested: false)
                }
                if recent.count > recentLimit {
                    listToggleRow(total: recent.count, expanded: showAllRecent, leading: 6) {
                        showAllRecent.toggle()
                    }
                }
            }
        }
    }

    private func sessionRow(_ scoped: ScopedSession, nested: Bool) -> some View {
        let session = scoped.session
        let selected = scoped.endpointID == store.selectedEndpointID && session.id == store.selectedSessionID
        let hoverKey = scoped.id + (nested ? "#n" : "#r")
        let hovered = hoveredSession == hoverKey
        let running = selected ? store.isRunningTurn : !session.activeRunId.isEmpty
        return Button {
            store.focusSession(endpointID: scoped.endpointID, projectID: session.projectId, sessionID: session.id)
        } label: {
            HStack(spacing: 5) {
                if session.chatOnly {
                    Image(systemName: "bubble.left")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                } else if session.planPendingApproval {
                    Image(systemName: "map.fill")
                        .font(.system(size: 10))
                        .foregroundStyle(Color.accentColor)
                } else if !session.goalCondition.isEmpty && session.goalStatus == .met {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 10))
                        .foregroundStyle(.green)
                }
                Text(session.title)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
                if running { FourDotSpinner(size: 13) }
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
            if inside {
                hoveredSession = hoverKey
            } else if hoveredSession == hoverKey {
                hoveredSession = nil
            }
        }
        .help(
            "\(session.title) · \(session.messageCount) 条消息"
                + (store.endpoints.count > 1 ? " · \(scoped.endpointName)" : "")
                + (session.warmWorkerId.isEmpty ? "" : " · \(session.warmWorkerId)")
        )
        .contextMenu {
            Button("重命名…") {
                renameDraft = session.title
                renaming = scoped
            }
            if store.supportsSessionState(for: scoped.endpointID) {
                Button("复制会话") { store.duplicateSession(session.id, endpointID: scoped.endpointID) }
            }
            Divider()
            Button("删除会话…", role: .destructive) { deleting = scoped }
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
            // 只有齿轮图标 +「设置」文字本身可点击；右侧空白区域不打开设置。
            Button {
                openSettings()
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "gearshape")
                        .font(.system(size: 14))
                        .frame(width: 17)
                        .accessibilityHidden(true)
                    Text("设置")
                }
                .foregroundStyle(SidebarRowText.color(emphasized: settingsHovered))
                .padding(.horizontal, 8)
                .frame(minHeight: 32)
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(Color.primary.opacity(settingsHovered ? 0.06 : 0))
                )
                .contentShape(RoundedRectangle(cornerRadius: 7))
                .background(HoverTracker(hovering: $settingsHovered))
            }
            .buttonStyle(.plain)
            .help("设置（⌘,）")
            .accessibilityLabel("设置")
            Spacer(minLength: 0)
            updateBadge
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }

    /// 原来显示版本号的位置：后台发现新版后显示状态图标。
    /// 下载中 = 像时钟一样从 12 点顺时针扫过的蓝色进度盘；已下载就绪 = 绿色实心向下箭头；安装中 = 小转圈。
    @ViewBuilder private var updateBadge: some View {
        switch updater.backgroundUpdate {
        case .none:
            EmptyView()
        case .downloading(let version, let progress):
            let percent = Int((min(max(progress, 0), 1) * 100).rounded())
            Button {
                updater.installBackgroundUpdate()
            } label: {
                ClockDownloadProgressIcon(progress: progress)
                    .frame(width: 26, height: 26)
                    .contentShape(Rectangle())
                    .hoverFill(Circle(), opacity: 0.08)
            }
            .buttonStyle(.plain)
            .help(
                updater.installWhenStaged
                    ? "下载完成后将自动更新到 v\(version)（当前 \(percent)%）"
                    : "正在下载 v\(version)（\(percent)%）…"
            )
            .accessibilityLabel("正在下载 v\(version)，\(percent)%")
        case .ready(let version):
            Button {
                updater.installBackgroundUpdate()
            } label: {
                Image(systemName: "arrow.down.circle.fill")
                    .font(.system(size: 17, weight: .semibold))
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(.white, Color.green)
                    .frame(width: 26, height: 26)
                    .contentShape(Rectangle())
                    .hoverFill(Circle(), opacity: 0.08)
            }
            .buttonStyle(.plain)
            .help("新版本 v\(version) 已就绪，点击立即更新并重启")
            .accessibilityLabel("新版本 v\(version) 已就绪，点击更新")
        case .installing(let version):
            ProgressView()
                .controlSize(.mini)
                .frame(width: 26, height: 26)
                .help("正在安装 v\(version) 并重启…")
                .accessibilityLabel("正在安装 v\(version)")
        }
    }
}

/// 下载进度图标：淡灰表盘底 + 从 12 点方向开始顺时针扫过的蓝色扇形（像时钟指针扫过表盘）。
/// 进度接近 0（尚未收到数据）时，用一小段顺时针旋转的弧表示正在进行。
private struct ClockDownloadProgressIcon: View {
    let progress: Double
    @State private var spinning = false

    private var clamped: Double { min(max(progress, 0), 1) }

    var body: some View {
        ZStack {
            Circle()
                .fill(Color.secondary.opacity(0.18))
            Circle()
                .strokeBorder(Color.secondary.opacity(0.55), lineWidth: 1)
            if clamped < 0.02 {
                Circle()
                    .trim(from: 0, to: 0.22)
                    .stroke(Color.accentColor, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                    .padding(1.5)
                    .rotationEffect(.degrees(spinning ? 270 : -90))
                    .animation(.linear(duration: 1).repeatForever(autoreverses: false), value: spinning)
                    .onAppear { spinning = true }
            } else {
                ClockPieSector(progress: clamped)
                    .fill(Color.accentColor)
                    .padding(2.5)
            }
        }
        .frame(width: 17, height: 17)
        .animation(.linear(duration: 0.2), value: clamped)
        .accessibilityHidden(true)
    }
}

/// 从 12 点开始顺时针扫过 `progress` 比例的扇形。
private struct ClockPieSector: Shape {
    var progress: Double

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    func path(in rect: CGRect) -> Path {
        let center = CGPoint(x: rect.midX, y: rect.midY)
        let radius = min(rect.width, rect.height) / 2
        var p = Path()
        p.move(to: center)
        // SwiftUI 角度顺时针增大（y 轴向下）；-90° 即 12 点方向。
        p.addArc(
            center: center, radius: radius,
            startAngle: .degrees(-90),
            endAngle: .degrees(-90 + 360 * min(max(progress, 0), 1)),
            clockwise: false
        )
        p.closeSubpath()
        return p
    }
}
