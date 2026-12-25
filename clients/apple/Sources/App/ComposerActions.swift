import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct ComposerMenuAnchor: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = nextValue() ?? value
    }
}

/// The composer "+" button, styled like HarnessStudio.
struct ComposerPlusButton: View {
    @Binding var showComposerMenu: Bool
    @Binding var showModelPicker: Bool

    var body: some View {
        Button {
            showModelPicker = false
            showComposerMenu.toggle()
        } label: {
            Image(systemName: "plus")
                .font(.system(size: 17, weight: .medium))
                .frame(width: 30, height: 30)
                .contentShape(Circle())
                .hoverFill(Circle(), opacity: 0.08)
        }
        .buttonStyle(.plain)
        .anchorPreference(key: ComposerMenuAnchor.self, value: .bounds) { $0 }
        .accessibilityLabel("更多操作")
        .help("添加图片、计划或目标")
    }
}

/// The card opened by the "+" button: 添加图片…, 计划, 目标…, 压缩上下文.
struct ComposerActionsCard: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var showComposerMenu: Bool
    @Binding var showGoalEditor: Bool

    var body: some View {
        VStack(spacing: 2) {
            composerAction("添加图片…", symbol: "photo") { pickImages() }
            Divider().padding(.vertical, 3)
            if !store.isChatOnly {
                composerAction("计划", symbol: "map", selected: store.planMode) {
                    store.setPlanMode(!store.planMode)
                }
                .accessibilityIdentifier("composer-plan-mode-button")
                composerAction("目标…", symbol: "target") { showGoalEditor = true }
            }
            composerAction("压缩上下文", symbol: "rectangle.compress.vertical") { store.compactContext() }
                .disabled(!store.canCompactContext)
                .opacity(store.canCompactContext ? 1 : 0.45)
        }
        .padding(6)
        .frame(width: 180)
        .fixedSize()
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(.primary.opacity(0.12)) }
        .shadow(color: .black.opacity(0.2), radius: 12, y: 4)
    }

    private func composerAction(
        _ title: String, symbol: String, selected: Bool = false, action: @escaping () -> Void
    ) -> some View {
        Button {
            showComposerMenu = false
            action()
        } label: {
            HStack(spacing: 10) {
                Image(systemName: symbol).frame(width: 22, height: 22)
                Text(title).font(.body.weight(.medium))
                Spacer()
                if selected { Image(systemName: "checkmark") }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .contentShape(Rectangle())
            .hoverFill(RoundedRectangle(cornerRadius: 7), opacity: 0.08)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    @MainActor private func pickImages() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK else { return }
        store.addAttachments(panel.urls.compactMap { url in
            (try? Data(contentsOf: url)).map { (data: $0, filename: url.lastPathComponent) }
        })
    }
}

/// Overlay that positions the "+" card directly above the button; a click elsewhere or Esc closes it.
struct ComposerMenuOverlay: ViewModifier {
    @Binding var showComposerMenu: Bool
    @Binding var showGoalEditor: Bool

    func body(content: Content) -> some View {
        content.overlayPreferenceValue(ComposerMenuAnchor.self) { anchor in
            if showComposerMenu, let anchor {
                GeometryReader { proxy in
                    let button = proxy[anchor]
                    Color.clear.contentShape(Rectangle())
                        .onTapGesture { showComposerMenu = false }
                        .overlay(alignment: .topLeading) {
                            ComposerActionsCard(showComposerMenu: $showComposerMenu, showGoalEditor: $showGoalEditor)
                                .alignmentGuide(.top) { $0[.bottom] }
                                .offset(x: button.minX, y: button.minY - 6)
                        }
                }
                .onExitCommand { showComposerMenu = false }
            }
        }
    }
}

/// HarnessStudio "设定目标" sheet.
struct GoalEditorSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var isPresented: Bool
    @State private var draft = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("设定目标").font(.headline)
            Text("智能体每次想停下时，独立评估器会检查这个完成条件；没达成就让它继续。")
                .font(.callout).foregroundStyle(.secondary)
            TextEditor(text: $draft).font(.body).frame(width: 460, height: 120)
                .overlay(Rectangle().stroke(Color.secondary.opacity(0.3)))
            HStack {
                Spacer()
                Button("取消") { isPresented = false }
                Button("设定并开始") {
                    isPresented = false
                    store.startGoal(draft)
                    draft = ""
                }
                .keyboardShortcut(.defaultAction)
                .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
    }
}

/// Goal bar shown at the top of the chat column (S11 server-synced status & reviews).
struct GoalBar: View {
    @EnvironmentObject private var store: EndpointStore
    let goal: String

    private var isMet: Bool { store.goalStatus == .met }
    private var barTint: Color {
        switch store.goalStatus {
        case .met: return .green
        case .impossible: return .red
        case .paused: return .secondary
        default: return .orange
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Image(systemName: isMet ? "checkmark.circle.fill" : "target").foregroundStyle(barTint)
                Text("目标：").bold()
                Text(goal).lineLimit(2)
                if !store.goalStatus.displayName.isEmpty {
                    Text(store.goalStatus.displayName)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(barTint)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(barTint.opacity(0.15), in: Capsule())
                }
                Spacer()
                let entries = store.activeSessionDetail?.goalReviewEntries ?? []
                let reviews = store.activeSessionDetail?.goalReviews ?? []
                if !entries.isEmpty || !reviews.isEmpty {
                    Menu("评估记录") {
                        if !entries.isEmpty {
                            ForEach(entries.reversed()) { entry in
                                Text("[\(entry.outcome.displayName)] \(entry.reason)（阻止 \(entry.blockCount) 次）")
                            }
                        } else {
                            ForEach(reviews.indices.reversed(), id: \.self) { index in Text(reviews[index]) }
                        }
                    }.fixedSize()
                }
                if isMet {
                    Button("重新启用") { store.reactivateGoal() }
                        .help("已达标的目标不会自动再次启动，如需重新验证可点击重新启用")
                } else {
                    Button(store.goalPaused ? "恢复评估" : "暂停评估") { store.goalPaused.toggle() }
                        .help("状态保存在控制层，跨客户端生效")
                }
                Button("清除") { store.clearGoal() }.help("清除目标，保留历史评估记录")
            }
            if !store.goalUnverifiedReason.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    Text(store.goalUnverifiedReason)
                        .font(.callout)
                        .foregroundStyle(.primary)
                        .textSelection(.enabled)
                }
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
        .background(barTint.opacity(0.12))
    }
}

/// Plan approval bar shown above the composer once the plan is ready.
struct PlanApprovalBar: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "map.fill").foregroundStyle(Color.accentColor)
            Text("计划模式 · 方案待确认（直接回复可继续修改方案）")
                .font(.callout).foregroundStyle(.primary).lineLimit(1).truncationMode(.tail)
            Spacer(minLength: 8)
            Button("退出计划模式") { store.setPlanMode(false) }
                .buttonStyle(.bordered).controlSize(.small)
            Button("批准并执行") { store.approvePlan() }
                .buttonStyle(.borderedProminent).controlSize(.small)
        }
        .padding(.horizontal, 16).padding(.vertical, 9)
        .background(Color.accentColor.opacity(0.08))
        .overlay(alignment: .top) { Divider() }
        .accessibilityIdentifier("plan-approval-bar")
    }
}

/// Full-size image lightbox sheet with zoom and copy controls.
struct ImagePreviewSheet: View {
    let image: NSImage
    var title: String = ""
    @Environment(\.dismiss) private var dismiss
    @State private var scale: CGFloat = 1.0
    @State private var gestureScale: CGFloat = 1.0
    @State private var copied = false

    private var effectiveScale: CGFloat {
        min(max(scale * gestureScale, 0.25), 5.0)
    }

    private var pixelDimensions: String {
        if let rep = image.representations.first, rep.pixelsWide > 0, rep.pixelsHigh > 0 {
            return "\(rep.pixelsWide) × \(rep.pixelsHigh)"
        }
        return "\(Int(image.size.width)) × \(Int(image.size.height))"
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if !title.isEmpty {
                    Text(title)
                        .font(.callout.weight(.medium))
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Text(pixelDimensions)
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                Spacer()
                HStack(spacing: 4) {
                    Button {
                        withAnimation(.easeInOut(duration: 0.15)) {
                            scale = max(scale / 1.25, 0.25)
                        }
                    } label: {
                        Image(systemName: "minus.magnifyingglass")
                    }
                    .buttonStyle(.borderless)
                    .help("缩小")
                    .disabled(scale <= 0.26)

                    Button {
                        withAnimation(.easeInOut(duration: 0.15)) {
                            scale = 1.0
                        }
                    } label: {
                        Text("\(Int((effectiveScale * 100).rounded()))%")
                            .font(.caption.monospacedDigit())
                            .frame(minWidth: 42)
                    }
                    .buttonStyle(.borderless)
                    .help("重置为适应窗口")

                    Button {
                        withAnimation(.easeInOut(duration: 0.15)) {
                            scale = min(scale * 1.25, 5.0)
                        }
                    } label: {
                        Image(systemName: "plus.magnifyingglass")
                    }
                    .buttonStyle(.borderless)
                    .help("放大")
                    .disabled(scale >= 4.99)
                }
                Divider().frame(height: 16)
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.writeObjects([image])
                    copied = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { copied = false }
                } label: {
                    Label(copied ? "已复制" : "复制图片", systemImage: copied ? "checkmark" : "doc.on.doc")
                        .font(.caption)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Button {
                    dismiss()
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 16))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .keyboardShortcut(.cancelAction)
                .help("关闭 (Esc)")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(Color(nsColor: .windowBackgroundColor))

            Divider()

            GeometryReader { geo in
                let canvasW = max(geo.size.width - 24, 100)
                let canvasH = max(geo.size.height - 24, 100)
                let imgW = max(image.size.width, 1)
                let imgH = max(image.size.height, 1)
                let fitRatio = min(canvasW / imgW, canvasH / imgH)
                let baseW = imgW * fitRatio
                let baseH = imgH * fitRatio
                let displayW = baseW * effectiveScale
                let displayH = baseH * effectiveScale

                ScrollView([.horizontal, .vertical]) {
                    Image(nsImage: image)
                        .resizable()
                        .interpolation(.high)
                        .aspectRatio(contentMode: .fit)
                        .frame(width: displayW, height: displayH)
                        .frame(
                            minWidth: geo.size.width,
                            minHeight: geo.size.height,
                            alignment: .center
                        )
                        .contentShape(Rectangle())
                        .onTapGesture(count: 2) {
                            withAnimation(.easeInOut(duration: 0.18)) {
                                scale = scale > 1.1 ? 1.0 : 2.0
                            }
                        }
                }
                .gesture(
                    MagnificationGesture()
                        .onChanged { value in
                            gestureScale = value
                        }
                        .onEnded { value in
                            scale = min(max(scale * value, 0.25), 5.0)
                            gestureScale = 1.0
                        }
                )
            }
            .background(Color.black.opacity(0.88))
        }
        .frame(minWidth: 560, idealWidth: 860, maxWidth: 1200, minHeight: 420, idealHeight: 680, maxHeight: 900)
    }
}

/// Click-to-zoom fit image for message bubbles (e.g. compact request view).
struct ZoomableFitImage: View {
    let data: Data
    var maxWidth: CGFloat = 180
    var maxHeight: CGFloat = 140
    var filename: String = ""
    @State private var showPreview = false
    @State private var hovered = false

    var body: some View {
        if let nsImg = NSImage(data: data) {
            Image(nsImage: nsImg)
                .resizable()
                .aspectRatio(contentMode: .fit)
                .frame(maxWidth: maxWidth, maxHeight: maxHeight)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(Color.primary.opacity(hovered ? 0.35 : 0.12))
                )
                .overlay(alignment: .bottomTrailing) {
                    if hovered {
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(.white)
                            .padding(4)
                            .background(Color.black.opacity(0.6), in: Circle())
                            .padding(5)
                            .allowsHitTesting(false)
                    }
                }
                .contentShape(RoundedRectangle(cornerRadius: 8))
                .onHover { hovered = $0 }
                .onTapGesture { showPreview = true }
                .help("点击放大查看")
                .sheet(isPresented: $showPreview) {
                    ImagePreviewSheet(image: nsImg, title: filename)
                }
        }
    }
}

/// Thumbnail for an attached or sent image.
struct AttachmentThumb: View {
    let data: Data?
    let side: CGFloat
    var filename: String = ""
    @State private var showPreview = false
    @State private var hovered = false

    var body: some View {
        let decoded = data.flatMap { NSImage(data: $0) }
        Group {
            if let image = decoded {
                Image(nsImage: image).resizable().scaledToFill()
            } else {
                Image(systemName: "photo").foregroundStyle(.secondary)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.primary.opacity(hovered && decoded != nil ? 0.35 : 0.12)))
        .overlay(alignment: .bottomTrailing) {
            if hovered, decoded != nil {
                Image(systemName: "arrow.up.left.and.arrow.down.right")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.white)
                    .padding(3.5)
                    .background(Color.black.opacity(0.6), in: Circle())
                    .padding(4)
                    .allowsHitTesting(false)
            }
        }
        .contentShape(RoundedRectangle(cornerRadius: 8))
        .onHover { hovered = $0 }
        .onTapGesture {
            if decoded != nil { showPreview = true }
        }
        .help(decoded != nil ? "点击放大查看" : "")
        .sheet(isPresented: $showPreview) {
            if let image = decoded {
                ImagePreviewSheet(image: image, title: filename)
            }
        }
    }
}

/// Horizontal strip of pending attachments with remove buttons.
struct ComposerAttachmentStrip: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(store.composerAttachments) { ref in
                    AttachmentThumb(data: ref.data, side: 64, filename: ref.filename)
                        .overlay(alignment: .topTrailing) {
                            Button { store.removeAttachment(ref) } label: {
                                Image(systemName: "xmark.circle.fill")
                            }
                            .buttonStyle(.plain)
                            .help("移除")
                        }
                }
            }
        }
    }
}

enum ComposerImageInput {
    /// Handles files / images dropped onto the composer.
    @MainActor static func handleDrop(_ providers: [NSItemProvider], store: EndpointStore) -> Bool {
        var accepted = false
        for provider in providers {
            if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                accepted = true
                _ = provider.loadObject(ofClass: URL.self) { url, _ in
                    guard let url, ComposerImageStore.isImageFile(url), let data = try? Data(contentsOf: url) else { return }
                    let name = url.lastPathComponent
                    Task { @MainActor in store.addAttachments([(data: data, filename: name)]) }
                }
            } else if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
                accepted = true
                _ = provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                    guard let data else { return }
                    Task { @MainActor in store.addAttachments([(data: data, filename: "")]) }
                }
            }
        }
        return accepted
    }

    /// Images on the pasteboard: image files copied in Finder, or raw image data (screenshots, "Copy Image").
    /// Empty when the pasteboard holds text, so ordinary pasting is untouched.
    @MainActor static func pasteboardImages() -> [(data: Data, filename: String)] {
        let pb = NSPasteboard.general
        if let urls = pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
           !urls.isEmpty {
            return urls.filter { ComposerImageStore.isImageFile($0) }
                .compactMap { url in (try? Data(contentsOf: url)).map { (data: $0, filename: url.lastPathComponent) } }
        }
        if pb.availableType(from: [.string]) != nil { return [] }
        for type in [NSPasteboard.PasteboardType.png, .tiff] {
            if let data = pb.data(forType: type) { return [(data: data, filename: "")] }
        }
        return []
    }
}

/// Installs a local ⌘V monitor: the text editor ignores pasted images, so they are checked first.
struct ComposerPasteMonitor: NSViewRepresentable {
    let store: EndpointStore

    func makeNSView(context: Context) -> MonitorView {
        let view = MonitorView()
        view.store = store
        return view
    }

    func updateNSView(_ view: MonitorView, context: Context) { view.store = store }

    final class MonitorView: NSView {
        weak var store: EndpointStore?
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if window == nil { remove() } else { install() }
        }

        private func install() {
            guard monitor == nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window = self.window, event.window === window, window.attachedSheet == nil
                else { return event }
                let editor = window.firstResponder as? NSTextView
                if let editor, editor.hasMarkedText() { return event }
                guard event.charactersIgnoringModifiers?.lowercased() == "v",
                      event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command
                else { return event }
                let images = ComposerImageInput.pasteboardImages()
                guard !images.isEmpty, let store = self.store else { return event }
                MainActor.assumeIsolated { store.addAttachments(images) }
                return nil
            }
        }

        private func remove() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }

        deinit {
            if let monitor { NSEvent.removeMonitor(monitor) }
        }
    }
}
