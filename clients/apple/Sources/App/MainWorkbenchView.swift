import AppKit
import SwiftUI

struct MainWorkbenchView: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var updater: AppUpdater
    @State private var tab: InspectorTab = .overview
    @State private var showModelPicker = false
    @State private var details = false
    @State private var columns: NavigationSplitViewVisibility = .all
    @AppStorage("inspector.width") private var width = 326.0
    @GestureState private var drag: CGFloat = 0

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            WorkspaceSidebar()
                .navigationSplitViewColumnWidth(min: 210, ideal: 252, max: 360)
        } detail: {
            GeometryReader { geo in
                let maxWidth = max(274, min(540, geo.size.width - 400))
                let current = min(max(width, 274), maxWidth)
                HStack(spacing: 0) {
                    ChatWorkbenchColumn(showModelPicker: $showModelPicker, details: details)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    if store.showInspector {
                        Divider()
                            .overlay {
                                Color.clear.frame(width: 8).contentShape(Rectangle())
                                    .onHover { inside in
                                        if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() }
                                    }
                                    .gesture(
                                        DragGesture(minimumDistance: 1, coordinateSpace: .global)
                                            .updating($drag) { value, state, _ in state = value.translation.width }
                                            .onEnded { width = min(max(current - $0.translation.width, 274), maxWidth) })
                            }
                            .zIndex(1)
                        InspectorColumnView(tab: $tab)
                            .id([store.selectedEndpointID, store.selectedProjectID])
                            .frame(width: min(max(current - drag, 274), maxWidth))
                            .transition(.move(edge: .trailing).combined(with: .opacity))
                    }
                }
            }
            .navigationTitle(store.activeSessionDetail?.summary?.title ?? "HarnessGroup")
            .toolbar {
                if #available(macOS 15.0, *) {
                    ToolbarItem(placement: .navigation) {
                        Button {
                            withAnimation { columns = columns == .detailOnly ? .all : .detailOnly }
                        } label: {
                            Label("显示或隐藏侧边栏", systemImage: "sidebar.left")
                        }
                        .keyboardShortcut("s", modifiers: [.command, .control])
                        .help("显示或隐藏侧边栏（⌃⌘S）")
                    }
                }
                ToolbarItemGroup(placement: .primaryAction) {
                    if let detail = store.activeSessionDetail,
                        !detail.fileChanges.isEmpty || !detail.latestDiffPatch.isEmpty
                    {
                        Button {
                            open(.changes)
                        } label: {
                            Label("查看变更", systemImage: "arrow.triangle.branch")
                        }
                        .help("查看变更")
                    }
                    Button {
                        open(.workers)
                    } label: {
                        HStack(spacing: 5) {
                            Circle().fill(store.nodeColor).frame(width: 7, height: 7)
                            Text(store.nodeStatus).font(.callout)
                        }
                    }
                    .help("查看计算节点")
                    Button {
                        details.toggle()
                    } label: {
                        Label(details ? "返回对话" : "查看轨迹", systemImage: "clock.arrow.circlepath")
                            .foregroundStyle(details ? Color.accentColor : .primary)
                    }
                    .help(details ? "返回对话" : "查看完整执行轨迹")
                    Button {
                        withAnimation(.easeInOut(duration: 0.16)) { store.showInspector.toggle() }
                    } label: {
                        Label("检查器", systemImage: "sidebar.right")
                    }
                    .help("显示或隐藏检查器（⌥⌘I）")
                }
            }
        }
        .modifier(UseCustomSidebarToggle())
        .overlayPreferenceValue(ModelButtonBounds.self) { bounds in
            if showModelPicker, let bounds {
                GeometryReader { proxy in
                    let button = proxy[bounds]
                    ZStack(alignment: .bottomTrailing) {
                        Color.clear.contentShape(Rectangle()).onTapGesture { showModelPicker = false }
                        ComposerModelPicker(availableWidth: button.maxX) { showModelPicker = false }
                            .padding(.trailing, proxy.size.width - button.maxX)
                            .padding(.bottom, proxy.size.height - button.minY + 6)
                    }
                }
                .transition(.opacity)
            }
        }
        .onChange(of: store.selectedEndpointID) { showModelPicker = false }
        .onChange(of: store.isConnected) { showModelPicker = false }
        .onChange(of: store.selectedSessionID) { details = false }
        .sheet(isPresented: $store.showAddEndpointSheet) { AddRemoteEndpointSheet() }
        .sheet(isPresented: $store.showProjectEditorSheet) { ProjectEditorSheet() }
        .sheet(isPresented: $updater.isSheetPresented) { SoftwareUpdateSheetView(updater: updater) }
    }

    private func open(_ selection: InspectorTab) {
        tab = selection
        withAnimation(.easeInOut(duration: 0.16)) { store.showInspector = true }
    }
}

private struct UseCustomSidebarToggle: ViewModifier {
    func body(content: Content) -> some View {
        if #available(macOS 15.0, *) {
            content.toolbar(removing: .sidebarToggle)
        } else {
            content
        }
    }
}

extension EndpointStore {
    var nodeStatus: String {
        if isConnecting { return "连接中" }
        guard let systemInfo else { return "未连接" }
        return "\(systemInfo.onlineWorkers) 个节点在线"
    }

    var nodeColor: Color {
        guard let systemInfo else { return .secondary }
        return systemInfo.onlineWorkers > 0 ? .green : .orange
    }
}

struct HoverRow: ButtonStyle {
    var selected = false
    @State private var hovered = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, 9)
            .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
            .contentShape(Rectangle())
            .background(
                RoundedRectangle(cornerRadius: 9)
                    .fill(selected ? Color.accentColor.opacity(0.14) : Color.primary.opacity(hovered ? 0.06 : 0))
            )
            .opacity(configuration.isPressed ? 0.65 : 1)
            .onHover { hovered = $0 }
    }
}
