import AppKit
import SwiftUI

struct MainWorkbenchView: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var updater: AppUpdater
    @State private var tab: InspectorTab = .overview
    @State private var showModelPicker = false
    @State private var showComposerMenu = false
    @State private var showGoalEditor = false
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
                    ChatWorkbenchColumn(showModelPicker: $showModelPicker, showComposerMenu: $showComposerMenu, details: details)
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
            .navigationSubtitle(details ? tokenUsageSubtitle : "")
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    topRightExtras
                }
                if #available(macOS 26, *) {
                    ToolbarItem(placement: .primaryAction) { topRightToggles }
                        .sharedBackgroundVisibility(.hidden)
                } else {
                    ToolbarItem(placement: .primaryAction) { topRightToggles }
                }
            }
            .background(
                GeometryReader { geo in
                    SidebarToggleInstaller(detailWidth: geo.size.width) { toggleSidebar() }
                }
            )
        }
        // Keep this on the split view itself so the system toggle cannot come back in the left column.
        .modifier(UseCustomSidebarToggle())
        .onReceive(NotificationCenter.default.publisher(for: .harnessToggleSidebar)) { _ in
            toggleSidebar()
        }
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
        .modifier(ComposerMenuOverlay(showComposerMenu: $showComposerMenu, showGoalEditor: $showGoalEditor))
        .sheet(isPresented: $showGoalEditor) { GoalEditorSheet(isPresented: $showGoalEditor) }
        .onChange(of: showModelPicker) { if showModelPicker { showComposerMenu = false } }
        .onChange(of: store.selectedSessionID) { showComposerMenu = false }
        .onChange(of: store.selectedEndpointID) { showModelPicker = false }
        .onChange(of: store.isConnected) { showModelPicker = false }
        .onChange(of: store.selectedSessionID) { details = false }
        .sheet(isPresented: $store.showAddEndpointSheet) { AddRemoteEndpointSheet() }
        .sheet(isPresented: $store.showProjectEditorSheet) { ProjectEditorSheet() }
        .sheet(isPresented: $updater.isSheetPresented) { SoftwareUpdateSheetView(updater: updater) }
    }

    private var tokenUsageSubtitle: String {
        let records = store.activeSessionDetail?.usageRecords ?? []
        let input = records.reduce(Int64(0)) { $0 + $1.usage.inputTokens }
        let output = records.reduce(Int64(0)) { $0 + $1.usage.outputTokens }
        let cache = records.reduce(Int64(0)) { $0 + $1.usage.cacheReadTokens }
        let profile = store.modelProfiles.first { $0.id == store.selectedModelProfileID }
        let modelText = profile.map { "\($0.name) · \($0.model)" } ?? "未配置模型"
        let cacheText = cache > 0 ? "（缓存命中 \(cache)）" : ""
        return "\(modelText)　输入 \(input)\(cacheText) / 输出 \(output) tokens"
    }

    /// HarnessGroup-only toolbar item (变更), shown only when the session has changes.
    @ViewBuilder
    private var topRightExtras: some View {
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
    }

    /// Same look as HarnessStudio's top-right pair: 轨迹 + 右栏.
    private var topRightToggles: some View {
        HStack(spacing: 4) {
            let title = details ? "精简显示（返回对话）" : "详细显示（查看轨迹）"
            Button {
                details.toggle()
            } label: {
                Image(systemName: "clock.arrow.circlepath")
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(details ? Color.accentColor : Color.primary)
                    .frame(width: 32, height: 30)
                    .contentShape(Rectangle())
                    .hoverFill(Circle())
            }
            .buttonStyle(.plain)
            .help(title)
            .accessibilityLabel(title)
            .accessibilityAddTraits(details ? .isSelected : [])
            .accessibilityIdentifier("harnessgroup.timeline-toggle")

            let toggleTitle = store.showInspector ? "收起右栏" : "展开右栏"
            Button {
                withAnimation(.easeInOut(duration: 0.16)) { store.showInspector.toggle() }
            } label: {
                // HarnessStudio's inspector glyph: two rows of a ring plus a short bar.
                VStack(spacing: 3) {
                    ForEach(0..<2) { _ in
                        HStack(spacing: 3) {
                            Circle().strokeBorder(lineWidth: 1.25).frame(width: 6, height: 6)
                            Capsule().frame(width: 9, height: 1.3)
                        }
                    }
                }
                .scaleEffect(0.86)
                .frame(width: 32, height: 30)
                .contentShape(Rectangle())
                .hoverFill(Circle())
            }
            .buttonStyle(.plain)
            .help(toggleTitle)
            .accessibilityLabel(toggleTitle)
            .accessibilityIdentifier("harnessgroup.inspector-toggle")
        }
    }

    private func toggleSidebar() {
        withAnimation(.easeInOut(duration: 0.18)) {
            columns = columns == .detailOnly ? .all : .detailOnly
        }
    }

    private func open(_ selection: InspectorTab) {
        tab = selection
        withAnimation(.easeInOut(duration: 0.16)) { store.showInspector = true }
    }
}

struct UseCustomSidebarToggle: ViewModifier {
    func body(content: Content) -> some View {
        if #available(macOS 15.0, *) {
            content.toolbar(removing: .sidebarToggle)
        } else {
            content
        }
    }
}

/// Identifiers for the single sidebar toggle (a leading title-bar accessory), as in HarnessStudio.
enum SidebarToggleLayout {
    static let accessibilityID = "harnessgroup.sidebar-toggle"
    static let accessoryID = "harnessgroup.sidebar-toggle-accessory"
}

/// One title-bar button follows the divider, stopping just after the traffic lights.
struct SidebarToggleButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            ToolbarHoverIcon(title: "侧边栏", systemImage: "sidebar.left")
        }
        .buttonStyle(.plain)
        .help("显示/隐藏侧边栏（⌃⌘S）")
        .accessibilityIdentifier(SidebarToggleLayout.accessibilityID)
        .padding(.horizontal, 2)
        .fixedSize()
    }
}

struct SidebarToggleInstaller: NSViewRepresentable {
    let detailWidth: CGFloat
    let action: () -> Void

    func makeNSView(context: Context) -> InstallerView { InstallerView() }
    func updateNSView(_ view: InstallerView, context: Context) {
        view.detailWidth = detailWidth
        view.action = action
        view.install()
    }

    final class InstallerView: NSView {
        var action: () -> Void = {}
        var detailWidth: CGFloat = 0

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            install()
        }

        func install() {
            // macOS 14 cannot remove the system toggle (toolbar(removing:) is macOS 15+), so there the
            // system button stays the one toggle and no accessory is added.
            guard #available(macOS 15.0, *), let window else { return }
            let container: NSView
            let host: NSHostingView<SidebarToggleButton>
            if let existing = window.titlebarAccessoryViewControllers.first(where: { $0.identifier?.rawValue == SidebarToggleLayout.accessoryID }) {
                container = existing.view
                guard let button = container.subviews.first as? NSHostingView<SidebarToggleButton> else { return }
                host = button
                host.rootView = SidebarToggleButton(action: action)
            } else {
                host = NSHostingView(rootView: SidebarToggleButton(action: action))
                host.frame = NSRect(origin: .zero, size: host.fittingSize)
                container = NSView(frame: host.frame)
                host.autoresizingMask = [.minXMargin, .minYMargin, .maxYMargin]
                container.addSubview(host)
                let controller = NSTitlebarAccessoryViewController()
                controller.identifier = NSUserInterfaceItemIdentifier(SidebarToggleLayout.accessoryID)
                controller.layoutAttribute = .leading
                controller.view = container
                window.addTitlebarAccessoryViewController(controller)
            }
            // AppKit determines the leading edge after laying out the traffic lights.
            DispatchQueue.main.async { [weak self, weak container, weak host] in
                guard let self, let container, let host, let content = container.window?.contentView else { return }
                let leading = container.convert(container.bounds, to: nil).minX
                let dividerX = content.convert(content.bounds, to: nil).maxX - self.detailWidth
                let width = max(host.frame.width, dividerX - leading - 8)
                if container.frame.width != width {
                    container.setFrameSize(NSSize(width: width, height: container.frame.height))
                }
                // The unified toolbar can overlap the leading accessory and take its clicks.
                guard let frame = host.window?.contentView?.superview else { return }
                let center = host.convert(NSPoint(x: host.bounds.midX, y: host.bounds.midY), to: frame)
                guard let hit = frame.hitTest(center), hit !== host, !hit.isDescendant(of: host) else { return }
                var child: NSView = host
                while let parent = child.superview, parent !== frame {
                    if hit.isDescendant(of: parent) {
                        parent.addSubview(child, positioned: .above, relativeTo: nil)
                        break
                    }
                    child = parent
                }
            }
        }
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
