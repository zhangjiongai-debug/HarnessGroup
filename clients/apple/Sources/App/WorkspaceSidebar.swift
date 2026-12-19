import SwiftUI

struct WorkspaceSidebar: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var updater: AppUpdater
    @Environment(\.openSettings) private var openSettings
    @AppStorage("sidebar.recentCount") private var recentCount = 5
    @State private var search = ""
    @State private var collapsed: Set<String> = []
    @State private var showAll: Set<String> = []
    @State private var deleting: SessionSummaryDTO?
    @State private var hoveredProject: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Button {
                store.createNewSession()
            } label: {
                HStack {
                    Label("新建会话", systemImage: "square.and.pencil")
                    Spacer()
                    Text("⌘N").foregroundStyle(.secondary).font(.caption)
                }
            }
            .buttonStyle(HoverRow())
            .disabled(!store.isConnected || store.isConnecting)
            HStack {
                Image(systemName: "magnifyingglass")
                TextField("搜索工作区和会话", text: $search)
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
            HStack {
                Text("工作区").font(.callout.weight(.medium))
                Spacer()
                Button {
                    store.editProject(new: true)
                } label: {
                    Image(systemName: "folder.badge.plus")
                }
                .buttonStyle(.plain).help("新建工作区").disabled(!store.isConnected)
            }
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10).padding(.top, 10)
            workspaceList
            Divider()
            HStack {
                Button {
                    openSettings()
                } label: {
                    Label("设置", systemImage: "gearshape")
                }
                .help("设置（⌘,）")
                Spacer()
                Button {
                    updater.openSheetAndCheckForUpdates()
                } label: {
                    Text("v\(updater.currentVersion.shortVersion)").font(.callout).foregroundStyle(.secondary)
                }
                .help("检查版本更新")
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 9).padding(.vertical, 5)
        }
        .padding(10)
        // Needed on the sidebar column AND on the split view: each owns a system toggle.
        .modifier(UseCustomSidebarToggle())
        .onChange(of: store.selectedEndpointID) {
            search = ""
            collapsed = []
            showAll = []
        }
        .onChange(of: store.selectedSessionID) {
            collapsed.remove(store.selectedProjectID)
            search = ""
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

    private var workspaceList: some View {
        let grouped = Dictionary(grouping: store.sessions, by: \.projectId)
        let query = search.trimmingCharacters(in: .whitespacesAndNewlines)
        let results = store.projects.compactMap { project -> (ProjectDTO, [SessionSummaryDTO])? in
            let items = grouped[project.id] ?? []
            if query.isEmpty || project.name.localizedCaseInsensitiveContains(query) { return (project, items) }
            let matches = items.filter { $0.title.localizedCaseInsensitiveContains(query) }
            return matches.isEmpty ? nil : (project, matches)
        }
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 3) {
                if results.isEmpty {
                    Text(
                        !query.isEmpty ? "没有匹配的结果" : store.isConnecting ? "正在连接…" : store.isConnected ? "暂无工作区" : "等待连接控制层"
                    )
                    .font(.callout).foregroundStyle(.secondary).padding(10)
                }
                ForEach(results, id: \.0.id) { project, items in
                    let expanded = !query.isEmpty || !collapsed.contains(project.id)
                    HStack(spacing: 0) {
                        Button {
                            if expanded { collapsed.insert(project.id) } else { collapsed.remove(project.id) }
                        } label: {
                            HStack {
                                Image(systemName: expanded ? "folder.fill" : "folder")
                                Text(project.name).lineLimit(1)
                                Spacer()
                                if hoveredProject != project.id {
                                    Image(systemName: expanded ? "chevron.down" : "chevron.right").font(.caption2)
                                }
                            }
                            .foregroundStyle(store.selectedProjectID == project.id ? Color.primary : .secondary)
                        }
                        .buttonStyle(HoverRow())
                        if hoveredProject == project.id {
                            Button {
                                store.selectProject(project.id, create: true)
                            } label: {
                                Image(systemName: "square.and.pencil").frame(width: 28, height: 28).contentShape(
                                    Rectangle())
                            }
                            .buttonStyle(.plain).help("在此工作区新建会话")
                        }
                    }
                    .onHover { inside in
                        if inside {
                            hoveredProject = project.id
                        } else if hoveredProject == project.id {
                            hoveredProject = nil
                        }
                    }
                    .contextMenu {
                        Button("在此工作区新建会话") { store.selectProject(project.id, create: true) }
                        Button("切换到此工作区") { store.selectProject(project.id) }
                    }
                    if expanded {
                        let more = query.isEmpty && items.count > recentCount
                        let all =
                            !more || showAll.contains(project.id)
                            || items.dropFirst(recentCount).contains { $0.id == store.selectedSessionID }
                        ForEach(items.prefix(all ? items.count : recentCount)) { session in
                            sessionRow(session)
                        }
                        if items.isEmpty {
                            Button("新建会话") { store.selectProject(project.id, create: true) }
                                .buttonStyle(.plain).font(.callout).foregroundStyle(.secondary).padding(.leading, 35)
                        } else if more && !items.dropFirst(recentCount).contains(where: { $0.id == store.selectedSessionID }) {
                            Button(all ? "收起" : "更多会话（\(items.count - recentCount)）") {
                                if all { showAll.remove(project.id) } else { showAll.insert(project.id) }
                            }
                            .buttonStyle(.plain).font(.callout).foregroundStyle(.secondary).padding(.leading, 35)
                        }
                    }
                }
            }
        }
    }

    private func sessionRow(_ session: SessionSummaryDTO) -> some View {
        let selected = session.id == store.selectedSessionID
        return Button {
            if session.projectId != store.selectedProjectID || store.selectedSessionID.isEmpty {
                store.selectProject(session.projectId, session: session.id)
            } else if !selected {
                Task { await store.selectSession(session.id) }
            }
        } label: {
            HStack(spacing: 5) {
                Text(session.title).lineLimit(1)
                Spacer(minLength: 2)
                if selected ? store.isRunningTurn : !session.activeRunId.isEmpty {
                    ProgressView().controlSize(.mini)
                } else if session.updatedAtUnixMs > 0 {
                    let date = Date(timeIntervalSince1970: Double(session.updatedAtUnixMs) / 1000)
                    Text(
                        date,
                        format: Calendar.current.isDateInToday(date) ? .dateTime.hour().minute() : .dateTime.month().day()
                    )
                    .font(.caption2).foregroundStyle(.secondary)
                }
            }.padding(.leading, 24)
        }
        .buttonStyle(HoverRow(selected: selected))
        .help(
            "\(session.title) · \(session.messageCount) 条消息"
                + (session.warmWorkerId.isEmpty ? "" : " · \(session.warmWorkerId)")
        )
        .contextMenu {
            Button("删除会话…", role: .destructive) { deleting = session }
        }
    }
}
