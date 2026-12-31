import AppKit
import ImageIO
import SwiftUI

/// Eagerly decompresses JPEG keyframes and composites incremental dirty-rect patches off the main thread.
/// Supersedes older queued frames on keyframe arrival and coalesces pending patches into a single publish
/// so main-thread rendering never blocks mouseDragged input.
private final class BrowserFrameDecoder: @unchecked Sendable {
    private struct PendingFrame {
        let data: Data
        let width: Double
        let height: Double
        let seq: UInt64
        let timestampUnixMs: Int64
        let patch: BrowserFramePatchDTO?
        let generation: UInt64

        var isFullFrame: Bool {
            patch == nil || patch?.isKeyframe == true
        }
    }

    private let queue = DispatchQueue(label: "com.harnessgroup.browser.jpegdecode", qos: .userInteractive)
    private let lock = NSLock()
    private var pendingQueue: [PendingFrame] = []
    private var decoding = false
    private var generation: UInt64 = 0
    private var highestQueuedSeq: UInt64 = 0
    private var needsCompositorReset = false
    private var compositor = BrowserFrameCompositor()

    func enqueue(
        jpegData: Data,
        width: Double,
        height: Double,
        seq: UInt64,
        timestampUnixMs: Int64,
        patch: BrowserFramePatchDTO?,
        onDecoded: @escaping @Sendable (NSImage?, Double, Double, UInt64, UInt64) -> Void
    ) {
        lock.lock()
        let gen = generation
        if seq > 0, highestQueuedSeq > 0, seq < highestQueuedSeq {
            lock.unlock()
            return
        }
        let item = PendingFrame(
            data: jpegData,
            width: width,
            height: height,
            seq: seq,
            timestampUnixMs: timestampUnixMs,
            patch: patch,
            generation: gen
        )
        if item.isFullFrame {
            // A newer full keyframe supersedes all older queued keyframes and delta patches.
            pendingQueue.removeAll(keepingCapacity: true)
        }
        pendingQueue.append(item)
        if seq > highestQueuedSeq {
            highestQueuedSeq = seq
        }
        let shouldStart = !decoding
        if shouldStart { decoding = true }
        lock.unlock()
        if shouldStart {
            drain(onDecoded: onDecoded)
        }
    }

    func reset() -> UInt64 {
        lock.lock()
        generation &+= 1
        let gen = generation
        pendingQueue.removeAll(keepingCapacity: false)
        highestQueuedSeq = 0
        needsCompositorReset = true
        lock.unlock()
        return gen
    }

    private func drain(onDecoded: @escaping @Sendable (NSImage?, Double, Double, UInt64, UInt64) -> Void) {
        queue.async { [weak self] in
            while let self {
                self.lock.lock()
                let shouldReset = self.needsCompositorReset
                self.needsCompositorReset = false
                if self.pendingQueue.isEmpty {
                    self.decoding = false
                    self.lock.unlock()
                    if shouldReset {
                        self.compositor.reset()
                    }
                    return
                }
                let batch = self.pendingQueue
                self.pendingQueue.removeAll(keepingCapacity: true)
                let currentGen = self.generation
                self.lock.unlock()

                if shouldReset {
                    self.compositor.reset()
                }

                // Skip any full frame that is superseded by a later full frame in the same batch.
                let lastFullIndex = batch.lastIndex(where: { $0.generation == currentGen && $0.isFullFrame })
                let startIndex = lastFullIndex ?? 0
                var latestApplied: PendingFrame?
                for idx in startIndex..<batch.count {
                    let item = batch[idx]
                    if item.generation != currentGen { continue }
                    if self.compositor.apply(jpegData: item.data, patch: item.patch) {
                        latestApplied = item
                    }
                }
                guard let applied = latestApplied, let cgImage = self.compositor.makeCGImage() else {
                    continue
                }
                let nsImage = NSImage(cgImage: cgImage, size: NSSize(width: cgImage.width, height: cgImage.height))
                onDecoded(nsImage, applied.width, applied.height, applied.seq, applied.generation)
            }
        }
    }
}

/// Replaced atomically. These pixels never enter the reliable delta compositor.
struct BrowserDragPreview {
    let image: NSImage
    let patch: BrowserFramePatchDTO
    let sequence: UInt64
}

/// Vector cursor / click / wheel overlay reported out-of-band by Worker (immune to JPEG blur).
struct BrowserPointerOverlay: Equatable {
    let x: Double
    let y: Double
    let kind: String
    let actor: String
    let seq: UInt64
    let receivedUptime: TimeInterval
}

/// Publishes live screencast frames received over Control Plane -> Worker without re-rendering the entire app.
@MainActor
final class RemoteBrowserFrameModel: ObservableObject {
    @Published var image: NSImage?
    @Published var size = CGSize(width: 1280, height: 860)
    @Published var frames: UInt64 = 0
    @Published private(set) var preview: BrowserDragPreview?
    @Published private(set) var remotePointer: BrowserPointerOverlay?
    @Published private(set) var synchronizing = false
    private var scene: UInt64 = 0
    private var feedbackCheck: Task<Void, Never>?
    private var pointerFadeTask: Task<Void, Never>?
    private var draggingSince: TimeInterval?
    private var lastFeedback: TimeInterval = 0
    private var lastMove: TimeInterval = 0
    private var updates = 0
    private var regions = 0
    private var longestGap: TimeInterval = 0
    var pointerDown: Bool { draggingSince != nil }
    var displayedSequence: UInt64 { max(frames, preview?.sequence ?? 0) }

    func track(_ input: BrowserInputEventDTO, sessionID: String) {
        let now = ProcessInfo.processInfo.systemUptime
        switch input.kind {
        case .mousePressed:
            endTracking()
            draggingSince = now
            lastFeedback = now
            updates = 0
            regions = 0
            longestGap = 0
        case .mouseMoved where pointerDown:
            lastMove = now
            guard feedbackCheck == nil else { return }
            feedbackCheck = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 150_000_000)
                    guard !Task.isCancelled, let self, self.pointerDown else { return }
                    let now = ProcessInfo.processInfo.systemUptime
                    let behind = now - self.lastMove < 0.35 && now - self.lastFeedback > 0.5
                    if self.synchronizing != behind { self.synchronizing = behind }
                }
            }
        case .mouseReleased:
            if let start = draggingSince, feedbackCheck != nil {
                ClientDiag.log("browser_drag_feedback", fields: [
                    "session_id": sessionID, "duration_ms": Int((now-start)*1000),
                    "published_updates": updates, "region_updates": regions,
                    "max_gap_ms": Int(max(longestGap, now-lastFeedback)*1000)
                ])
            }
            endTracking()
        default: break
        }
    }

    func endTracking() {
        feedbackCheck?.cancel()
        feedbackCheck = nil
        draggingSince = nil
        if synchronizing { synchronizing = false }
    }

    private func feedback(region: Bool) {
        guard pointerDown else { return }
        let now = ProcessInfo.processInfo.systemUptime
        longestGap = max(longestGap, now-lastFeedback)
        lastFeedback = now
        updates += 1
        if region { regions += 1 }
        if synchronizing { synchronizing = false }
    }

    private let decoder = BrowserFrameDecoder()
    private var generation: UInt64 = 0

    func update(
        jpegData: Data,
        width: Double,
        height: Double,
        seq: UInt64,
        timestampUnixMs: Int64 = 0,
        patch: BrowserFramePatchDTO? = nil
    ) {
        if let patch, patch.isRegion {
            guard scene > 0, frames >= scene, seq > displayedSequence,
                  width == size.width, height == size.height,
                  let image = NSImage(data: jpegData) else { return }
            preview = BrowserDragPreview(image: image, patch: patch, sequence: seq)
            feedback(region: true)
            return
        }
        if patch?.startsScene == true {
            scene = seq
            preview = nil
        }
        decoder.enqueue(
            jpegData: jpegData,
            width: width,
            height: height,
            seq: seq,
            timestampUnixMs: timestampUnixMs,
            patch: patch
        ) { [weak self] decoded, w, h, frameSeq, gen in
            Task { @MainActor [weak self] in
                guard let self, self.generation == gen else { return }
                if frameSeq > 0 && frameSeq < self.frames { return }
                guard let decoded else { return }
                if frameSeq > self.displayedSequence { self.feedback(region: false) }
                if let preview = self.preview, frameSeq >= preview.sequence { self.preview = nil }
                self.image = decoded
                if w > 0 && h > 0 {
                    self.size = CGSize(width: w, height: h)
                }
                self.frames = frameSeq
            }
        }
    }

    func applyRemotePointer(from state: BrowserPageStateDTO) {
        guard let seq = state.pointerSeq,
              seq > (remotePointer?.seq ?? 0),
              let x = state.pointerX, let y = state.pointerY,
              x.isFinite, y.isFinite else { return }
        let now = ProcessInfo.processInfo.systemUptime
        remotePointer = BrowserPointerOverlay(
            x: x,
            y: y,
            kind: state.pointerKind ?? "move",
            actor: state.pointerActor ?? "ai",
            seq: seq,
            receivedUptime: now
        )
        pointerFadeTask?.cancel()
        pointerFadeTask = Task { @MainActor [weak self] in
            // Repaint pulse decay smoothly, then settle to steady state.
            for _ in 0..<8 {
                try? await Task.sleep(nanoseconds: 220_000_000)
                guard !Task.isCancelled, let self else { return }
                self.objectWillChange.send()
            }
        }
    }

    func reset() {
        endTracking()
        pointerFadeTask?.cancel()
        pointerFadeTask = nil
        remotePointer = nil
        scene = 0
        preview = nil
        generation = decoder.reset()
        image = nil
        size = CGSize(width: 1280, height: 860)
        frames = 0
    }
}

/// The AI browser view.
/// Docked: compact preview in the right inspector while the AI works.
/// Floating: enlarged, top-most borderless window centered over the main window when user intervention is needed.
struct BrowserPanelView: View {
    @EnvironmentObject var store: EndpointStore
    @ObservedObject var frames: RemoteBrowserFrameModel
    var docked = false
    @State private var width: CGFloat = 420

    private var page: BrowserPageStateDTO? {
        guard let st = store.browserState, st.active else { return nil }
        return st
    }

    private var userControls: Bool {
        store.browserInputMode == .user
    }

    private var controlLabel: String {
        guard page != nil else { return "" }
        switch store.browserInputMode {
        case .preview: return "AI 控制中"
        case .takeOverOnPress: return "点击页面即可接管"
        case .user: return "你在控制"
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            if store.browserAuthSyncing {
                ProgressView("正在同步浏览器会话…")
                    .controlSize(.small)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                strip
                content
                if !docked || !store.browserFloating {
                    if let error = store.browserInputError {
                        Text(error).font(.caption).foregroundStyle(.red).padding(6)
                    }
                    if let reason = page?.handoffReason, !reason.isEmpty {
                        handoffBanner(reason)
                    }
                }
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .modifier(BrowserPanelChrome(rounded: !docked))
        .background(GeometryReader { g in
            Color.clear
                .onAppear { width = g.size.width }
                .onChange(of: g.size.width) { _, w in width = w }
        })
        .onAppear {
            store.syncBrowserStreaming()
        }
        .onDisappear {
            store.syncBrowserStreaming()
        }
    }

    private var label: String {
        guard let page else { return "AI 浏览器" }
        if let host = URL(string: page.url)?.host, !host.isEmpty { return host }
        return page.title.isEmpty ? "AI 浏览器" : page.title
    }

    private var strip: some View {
        HStack(spacing: 6) {
            Circle()
                .fill(page == nil ? Color.secondary : (userControls ? Color.orange : Color.accentColor))
                .frame(width: 7, height: 7)
            if width >= 180 {
                Text(label)
                    .font(.caption)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(.primary)
            }
            if width >= 340 {
                Text(frames.synchronizing ? "画面同步中…" : controlLabel)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .fixedSize()
            }
            if !store.browserTransportMode.isEmpty, width >= 260 {
                let isDirect = store.browserTransportMode.contains("直连") || store.browserTransportMode.contains("QUIC")
                Text(store.browserTransportMode)
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(isDirect ? Color.green : Color.secondary)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1.5)
                    .background((isDirect ? Color.green : Color.secondary).opacity(0.14))
                    .clipShape(Capsule())
                    .fixedSize()
            }
            Spacer(minLength: 4)
            if docked && (userControls || store.hasPendingBrowserTakeover) && !store.browserFloating {
                Button("弹出窗口操作") {
                    store.reopenBrowserFloat()
                }
                .font(.caption)
                .buttonStyle(.bordered)
                .controlSize(.mini)
                .help("重新弹出悬浮窗口进行操作")
            }

            if page != nil || store.hasPendingBrowserTakeover {
                Button {
                    store.openLocalBrowserAuth()
                } label: {
                    Label("本地窗口验证", systemImage: "checkmark.shield")
                }
                .font(.caption)
                .buttonStyle(.bordered)
                .controlSize(.mini)
                .help("在本地零延迟窗口中通过工作节点代理完成滑块验证或登录，完成后自动同步回 AI")
            }

            Button(userControls ? "交还 AI" : "接管") {
                store.setBrowserController(userControls ? .ai : .user)
            }
            .font(.caption)
            .buttonStyle(.borderedProminent)
            .controlSize(.mini)
            .tint(userControls ? .orange : .accentColor)
            .disabled(page == nil && !store.hasPendingBrowserTakeover)
            .help(userControls ? "把浏览器交还给 AI 继续操作" : "暂停 AI，由你直接在悬浮窗口里点击和输入")

            if !docked {
                Button {
                    store.dismissBrowserFloat()
                } label: {
                    Image(systemName: "xmark").font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderless)
                .help("收回到右栏（页面继续运行）")
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(.regularMaterial)
        .overlay(alignment: .bottom) { Divider() }
    }

    private func handoffBanner(_ reason: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "hand.raised.fill").foregroundStyle(.orange)
            Text(reason).font(.caption).lineLimit(2)
            Spacer(minLength: 6)
            Button("本地窗口验证（零延迟）") {
                store.openLocalBrowserAuth()
            }
            .controlSize(.small)
            .buttonStyle(.borderedProminent)
            .tint(.green)
            .fixedSize()
            .help("打开本地原生浏览器窗口（通过工作节点代理保持 IP 一致），丝滑完成滑块或登录后同步给 AI")

            Button("完成，交还给 AI") {
                store.setBrowserController(.ai)
            }
            .controlSize(.small)
            .buttonStyle(.bordered)
            .fixedSize()
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.regularMaterial)
    }

    @ViewBuilder private var content: some View {
        if docked && store.browserFloating {
            VStack(spacing: 8) {
                Image(systemName: "hand.raised.fill").font(.system(size: 24)).foregroundStyle(.orange)
                Text("需要你介入，已在悬浮窗口中打开")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                Button("收回到这里") {
                    store.dismissBrowserFloat()
                }
                .controlSize(.small)
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if page != nil || store.hasPendingBrowserTakeover {
            let viewportSize: CGSize = {
                if let page, page.viewportWidth > 0, page.viewportHeight > 0 {
                    return CGSize(width: page.viewportWidth, height: page.viewportHeight)
                }
                return frames.size
            }()
            RemoteBrowserCanvas(
                image: frames.image,
                preview: frames.preview,
                remotePointer: frames.remotePointer,
                pageSize: viewportSize,
                mode: store.browserInputMode,
                onInput: { input in store.sendBrowserInput(input) }
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            VStack(spacing: 8) {
                Image(systemName: "globe").font(.system(size: 26)).foregroundStyle(.secondary)
                Text("AI 浏览器").font(.callout.weight(.medium))
                if !store.browserEnabled {
                    Text("当前工作区未启用 AI 浏览器。开启后，智能体可在工作节点驱动无头 Chromium 并在此实时预览。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    Button("为当前工作区启用 AI 浏览器") {
                        store.browserEnabled = true
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                } else {
                    Text("模型调用 browser_* 工具时会在这里显示实时画面；遇到登录、验证码或支付确认会自动弹出接管窗口。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                if let err = store.browserState?.errorMessage, !err.isEmpty {
                    Text(err).font(.caption2).foregroundStyle(.red).multilineTextAlignment(.center)
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

private struct BrowserPanelChrome: ViewModifier {
    var rounded: Bool

    func body(content: Content) -> some View {
        if rounded {
            content
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(Color.primary.opacity(0.12), lineWidth: 1)
                        .allowsHitTesting(false)
                )
        } else {
            content
        }
    }
}

/// Draws the latest remote JPEG screencast frame and forwards mouse / wheel / keyboard / IME input when interactive.
struct RemoteBrowserCanvas: NSViewRepresentable {
    var image: NSImage?
    var preview: BrowserDragPreview?
    var remotePointer: BrowserPointerOverlay?
    var pageSize: CGSize
    var mode: BrowserInputMode
    var onInput: (BrowserInputEventDTO) -> Void

    func makeNSView(context: Context) -> RemoteBrowserCanvasView {
        RemoteBrowserCanvasView()
    }

    func updateNSView(_ view: RemoteBrowserCanvasView, context: Context) {
        view.image = image
        view.preview = preview
        view.remotePointer = remotePointer
        view.pageSize = pageSize
        view.onInput = onInput
        if view.mode != mode {
            view.mode = mode
            if mode == .user {
                view.window?.makeFirstResponder(view)
            }
        }
        view.needsDisplay = true
    }
}

final class RemoteBrowserCanvasView: NSView, NSTextInputClient {
    var image: NSImage?
    var preview: BrowserDragPreview?
    var remotePointer: BrowserPointerOverlay?
    var pageSize = CGSize(width: 1280, height: 860)
    var mode: BrowserInputMode = .preview {
        didSet {
            if mode == .preview {
                cancelPendingDragFlush()
                activeDragButton = nil
                lastDragPoint = nil
                localDragStartPagePoint = nil
                localHoverPagePoint = nil
            }
        }
    }
    private var interactive: Bool { mode == .user }
    var onInput: ((BrowserInputEventDTO) -> Void)?
    private var marked = NSMutableAttributedString()
    private var lastDragSentAt: TimeInterval = 0
    private var lastHoverSentAt: TimeInterval = 0
    private var lastDragPoint: CGPoint?
    private var activeDragButton: String?
    private var localDragStartPagePoint: CGPoint?
    private var localHoverPagePoint: CGPoint?
    private var localClickRipple: (pagePoint: CGPoint, uptime: TimeInterval)?
    private var rippleRedrawTask: DispatchWorkItem?
    private var pendingDragFlush: DispatchWorkItem?
    private var hoverTrackingArea: NSTrackingArea?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { interactive }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override var mouseDownCanMoveWindow: Bool { mode == .preview }

    var pageRect: CGRect { BrowserGeometry.fit(page: pageSize, in: bounds.size) }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = hoverTrackingArea {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        hoverTrackingArea = area
    }

    override func mouseExited(with event: NSEvent) {
        if activeDragButton == nil, localHoverPagePoint != nil {
            localHoverPagePoint = nil
            needsDisplay = true
        }
    }

    private func viewPoint(forPagePoint pt: CGPoint, in rect: CGRect) -> CGPoint {
        guard pageSize.width > 0, pageSize.height > 0 else { return rect.origin }
        return CGPoint(
            x: rect.minX + (pt.x / pageSize.width) * rect.width,
            y: rect.minY + (pt.y / pageSize.height) * rect.height
        )
    }

    private func scheduleRippleFrames(steps: Int = 6) {
        rippleRedrawTask?.cancel()
        guard steps > 0 else { return }
        let item = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.needsDisplay = true
            self.scheduleRippleFrames(steps: steps - 1)
        }
        rippleRedrawTask = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.08, execute: item)
    }

    private func drawVectorCursorArrow(at tip: CGPoint, fill: NSColor) {
        let arrow = NSBezierPath()
        arrow.move(to: tip)
        arrow.line(to: CGPoint(x: tip.x, y: tip.y + 15.5))
        arrow.line(to: CGPoint(x: tip.x + 4.3, y: tip.y + 12.0))
        arrow.line(to: CGPoint(x: tip.x + 7.2, y: tip.y + 18.2))
        arrow.line(to: CGPoint(x: tip.x + 9.7, y: tip.y + 17.0))
        arrow.line(to: CGPoint(x: tip.x + 6.8, y: tip.y + 10.8))
        arrow.line(to: CGPoint(x: tip.x + 11.8, y: tip.y + 10.8))
        arrow.close()

        NSColor.white.withAlphaComponent(0.96).setStroke()
        arrow.lineWidth = 2.4
        arrow.lineJoinStyle = .round
        arrow.stroke()
        fill.setFill()
        arrow.fill()
    }

    private func drawPointerOverlays(in rect: CGRect) {
        let now = ProcessInfo.processInfo.systemUptime

        // 1. Remote AI (or remote-confirmed user) pointer & click/scroll indicator.
        if let ptr = remotePointer {
            let age = max(0, now - ptr.receivedUptime)
            let p = viewPoint(forPagePoint: CGPoint(x: ptr.x, y: ptr.y), in: rect)
            if ptr.actor == "ai" && age < 6.0 {
                let fade = age > 4.0 ? CGFloat(max(0, (6.0 - age) / 2.0)) : 1.0
                if ptr.kind == "click" && age < 1.5 {
                    let progress = CGFloat(age / 1.5)
                    let radius = 6.0 + progress * 18.0
                    let ring = NSBezierPath(ovalIn: CGRect(x: p.x - radius, y: p.y - radius, width: radius * 2, height: radius * 2))
                    NSColor.controlAccentColor.withAlphaComponent((1.0 - progress) * 0.85).setStroke()
                    ring.lineWidth = 2.2
                    ring.stroke()
                } else if ptr.kind.hasPrefix("wheel") && age < 1.2 {
                    let isDown = ptr.kind == "wheel_down"
                    let badge = NSAttributedString(
                        string: isDown ? "AI 向下滚动 ↓" : "AI 向上滚动 ↑",
                        attributes: [
                            .font: NSFont.systemFont(ofSize: 11, weight: .semibold),
                            .foregroundColor: NSColor.white,
                        ]
                    )
                    let sz = badge.size()
                    let pill = CGRect(x: p.x - sz.width / 2 - 8, y: p.y - sz.height / 2 - 4, width: sz.width + 16, height: sz.height + 8)
                    let path = NSBezierPath(roundedRect: pill, xRadius: 8, yRadius: 8)
                    NSColor.controlAccentColor.withAlphaComponent(0.88 * fade).setFill()
                    path.fill()
                    badge.draw(at: CGPoint(x: pill.minX + 8, y: pill.minY + 4))
                }
                drawVectorCursorArrow(at: p, fill: NSColor.controlAccentColor.withAlphaComponent(0.95 * fade))
            } else if interactive, ptr.actor == "user", activeDragButton != nil, age < 1.0 {
                // Subtle remote-confirmed target ring during high-RTT drags.
                let r: CGFloat = 5.0
                let ackRing = NSBezierPath(ovalIn: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2))
                NSColor.systemGreen.withAlphaComponent(0.75).setStroke()
                ackRing.lineWidth = 1.5
                ackRing.stroke()
            }
        }

        // 2. Local interactive user feedback: click ripple, active drag trajectory, and hover target ring.
        guard interactive else { return }

        if let ripple = localClickRipple {
            let age = now - ripple.uptime
            if age >= 0 && age < 0.55 {
                let p = viewPoint(forPagePoint: ripple.pagePoint, in: rect)
                let t = CGFloat(age / 0.55)
                let radius = 5.0 + t * 16.0
                let ring = NSBezierPath(ovalIn: CGRect(x: p.x - radius, y: p.y - radius, width: radius * 2, height: radius * 2))
                NSColor.white.withAlphaComponent((1.0 - t) * 0.85).setStroke()
                ring.lineWidth = 3.2
                ring.stroke()
                NSColor.systemOrange.withAlphaComponent((1.0 - t) * 0.95).setStroke()
                ring.lineWidth = 1.8
                ring.stroke()
            }
        }

        if activeDragButton != nil, let startPage = localDragStartPagePoint, let curPage = lastDragPoint {
            let startPt = viewPoint(forPagePoint: startPage, in: rect)
            let curPt = viewPoint(forPagePoint: curPage, in: rect)

            // Drag line from press anchor to current drag tip.
            let line = NSBezierPath()
            line.move(to: startPt)
            line.line(to: curPt)
            NSColor.white.withAlphaComponent(0.8).setStroke()
            line.lineWidth = 3.0
            line.stroke()
            let dash: [CGFloat] = [5, 3]
            line.setLineDash(dash, count: dash.count, phase: 0)
            NSColor.systemOrange.setStroke()
            line.lineWidth = 1.8
            line.stroke()

            let startDot = NSBezierPath(ovalIn: CGRect(x: startPt.x - 4, y: startPt.y - 4, width: 8, height: 8))
            NSColor.white.setFill()
            startDot.fill()
            NSColor.systemOrange.setStroke()
            startDot.lineWidth = 1.8
            startDot.stroke()

            let tipRing = NSBezierPath(ovalIn: CGRect(x: curPt.x - 8, y: curPt.y - 8, width: 16, height: 16))
            NSColor.white.withAlphaComponent(0.9).setStroke()
            tipRing.lineWidth = 2.8
            tipRing.stroke()
            NSColor.systemOrange.setStroke()
            tipRing.lineWidth = 1.6
            tipRing.stroke()

            let dx = Int((curPage.x - startPage.x).rounded())
            if abs(dx) >= 4 {
                let label = NSAttributedString(
                    string: dx >= 0 ? "+\(dx) px" : "\(dx) px",
                    attributes: [
                        .font: NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .semibold),
                        .foregroundColor: NSColor.white,
                    ]
                )
                let sz = label.size()
                let pillY = max(rect.minY + 4, curPt.y - 26)
                let pillX = min(max(rect.minX + 4, curPt.x - sz.width / 2 - 5), rect.maxX - sz.width - 14)
                let pill = CGRect(x: pillX, y: pillY, width: sz.width + 10, height: sz.height + 4)
                let bg = NSBezierPath(roundedRect: pill, xRadius: 5, yRadius: 5)
                NSColor.black.withAlphaComponent(0.72).setFill()
                bg.fill()
                label.draw(at: CGPoint(x: pill.minX + 5, y: pill.minY + 2))
            }
        } else if let hoverPage = localHoverPagePoint {
            let hp = viewPoint(forPagePoint: hoverPage, in: rect)
            let ring = NSBezierPath(ovalIn: CGRect(x: hp.x - 6, y: hp.y - 6, width: 12, height: 12))
            NSColor.white.withAlphaComponent(0.75).setStroke()
            ring.lineWidth = 2.2
            ring.stroke()
            NSColor.systemOrange.withAlphaComponent(0.85).setStroke()
            ring.lineWidth = 1.2
            ring.stroke()
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        guard let image else {
            let text = NSAttributedString(
                string: "正在连接实时画面…",
                attributes: [
                    .foregroundColor: NSColor.secondaryLabelColor,
                    .font: NSFont.systemFont(ofSize: 12),
                ]
            )
            text.draw(at: NSPoint(x: bounds.midX - text.size().width / 2, y: 40))
            return
        }
        let rect = pageRect
        image.draw(
            in: rect,
            from: .zero,
            operation: .copy,
            fraction: 1,
            respectFlipped: true,
            hints: [.interpolation: NSImageInterpolation.high]
        )
        if let preview {
            let patch = preview.patch
            let scaleX = rect.width / CGFloat(patch.fullWidth)
            let scaleY = rect.height / CGFloat(patch.fullHeight)
            let patchRect = CGRect(
                x: rect.minX + CGFloat(patch.x) * scaleX,
                y: rect.minY + CGFloat(patch.y) * scaleY,
                width: CGFloat(patch.width) * scaleX,
                height: CGFloat(patch.height) * scaleY
            )
            preview.image.draw(
                in: patchRect,
                from: .zero,
                operation: .copy,
                fraction: 1,
                respectFlipped: true,
                hints: [.interpolation: NSImageInterpolation.high]
            )
        }
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(rect: rect).addClip()
        drawPointerOverlays(in: rect)
        NSGraphicsContext.restoreGraphicsState()
        if interactive {
            NSColor.systemOrange.setStroke()
            let path = NSBezierPath(rect: rect.insetBy(dx: 1, dy: 1))
            path.lineWidth = 2
            path.stroke()
        }
    }

    private func pagePoint(_ event: NSEvent, clampToPage: Bool = false) -> CGPoint? {
        let pt = convert(event.locationInWindow, from: nil)
        if clampToPage {
            return BrowserGeometry.clampedPagePoint(pt, page: pageSize, in: bounds.size)
        }
        return BrowserGeometry.pagePoint(pt, page: pageSize, in: bounds.size)
    }

    private func modifiers(_ event: NSEvent) -> Int32 {
        var m: Int32 = 0
        if event.modifierFlags.contains(.option) { m |= 1 }
        if event.modifierFlags.contains(.control) { m |= 2 }
        if event.modifierFlags.contains(.command) { m |= 4 }
        if event.modifierFlags.contains(.shift) { m |= 8 }
        return m
    }

    private static func quantizeCoord(_ v: CGFloat) -> Double {
        (Double(v) * 2.0).rounded() / 2.0
    }

    private func emitMousePoint(
        _ kind: BrowserInputKindDTO,
        point: CGPoint,
        button: String = "left",
        clickCount: Int32 = 1,
        modifiers: Int32 = 0
    ) {
        guard mode != .preview, let onInput else { return }
        onInput(BrowserInputEventDTO(
            kind: kind,
            x: Self.quantizeCoord(point.x),
            y: Self.quantizeCoord(point.y),
            button: button,
            clickCount: max(clickCount, 1),
            modifiers: modifiers
        ))
    }

    private func cancelPendingDragFlush() {
        pendingDragFlush?.cancel()
        pendingDragFlush = nil
    }

    private func flushDragEndIfNeeded(_ event: NSEvent, button: String) {
        cancelPendingDragFlush()
        guard activeDragButton == button else { return }
        if let p = pagePoint(event, clampToPage: true) {
            if let prev = lastDragPoint {
                if hypot(p.x - prev.x, p.y - prev.y) > 0.5 {
                    emitMousePoint(.mouseMoved, point: p, button: button, modifiers: modifiers(event))
                }
            } else {
                emitMousePoint(.mouseMoved, point: p, button: button, modifiers: modifiers(event))
            }
            localHoverPagePoint = p
        }
        activeDragButton = nil
        lastDragPoint = nil
        localDragStartPagePoint = nil
        needsDisplay = true
    }

    private func handleDragMove(_ event: NSEvent, button: String) {
        guard mode != .preview, activeDragButton == button, let p = pagePoint(event, clampToPage: true) else { return }
        lastDragPoint = p
        needsDisplay = true
        let mods = modifiers(event)
        let now = ProcessInfo.processInfo.systemUptime
        let elapsed = now - lastDragSentAt
        if elapsed >= 0.016 {
            cancelPendingDragFlush()
            lastDragSentAt = now
            emitMousePoint(.mouseMoved, point: p, button: button, modifiers: mods)
            return
        }
        // Schedule trailing flush so pausing the hand at the target position before mouseUp
        // always delivers the exact resting coordinate within 16ms.
        cancelPendingDragFlush()
        let remaining = max(0.004, 0.016 - elapsed)
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.mode != .preview, self.activeDragButton == button else { return }
            self.pendingDragFlush = nil
            self.lastDragSentAt = ProcessInfo.processInfo.systemUptime
            self.lastDragPoint = p
            self.emitMousePoint(.mouseMoved, point: p, button: button, modifiers: mods)
        }
        pendingDragFlush = work
        DispatchQueue.main.asyncAfter(deadline: .now() + remaining, execute: work)
    }

    override func mouseMoved(with event: NSEvent) {
        guard interactive, image != nil, activeDragButton == nil else { return }
        let p = pagePoint(event)
        if localHoverPagePoint != p {
            localHoverPagePoint = p
            needsDisplay = true
        }
        guard let p else { return }
        let now = ProcessInfo.processInfo.systemUptime
        guard now - lastHoverSentAt >= 0.032 else { return }
        lastHoverSentAt = now
        emitMousePoint(.mouseMoved, point: p, button: "", modifiers: modifiers(event))
    }

    private func beginPress(_ event: NSEvent, button: String) {
        if interactive {
            if let panel = window as? BrowserFloatingPanel, panel.acceptsKey, !panel.isKeyWindow {
                panel.makeKey()
            }
            window?.makeFirstResponder(self)
        }
        cancelPendingDragFlush()
        guard mode != .preview, image != nil, let p = pagePoint(event) else {
            activeDragButton = nil
            lastDragPoint = nil
            localDragStartPagePoint = nil
            return
        }
        lastDragSentAt = 0
        activeDragButton = button
        lastDragPoint = p
        localDragStartPagePoint = p
        localHoverPagePoint = p
        localClickRipple = (p, ProcessInfo.processInfo.systemUptime)
        needsDisplay = true
        scheduleRippleFrames()
        emitMousePoint(
            .mousePressed,
            point: p,
            button: button,
            clickCount: Int32(max(event.clickCount, 1)),
            modifiers: modifiers(event)
        )
    }

    private func endPress(_ event: NSEvent, button: String) {
        guard activeDragButton == button else { return }
        flushDragEndIfNeeded(event, button: button)
        guard let p = pagePoint(event, clampToPage: true) else { return }
        emitMousePoint(
            .mouseReleased,
            point: p,
            button: button,
            clickCount: Int32(max(event.clickCount, 1)),
            modifiers: modifiers(event)
        )
    }

    override func mouseDown(with event: NSEvent) {
        beginPress(event, button: "left")
    }

    override func mouseUp(with event: NSEvent) {
        endPress(event, button: "left")
    }

    override func mouseDragged(with event: NSEvent) {
        handleDragMove(event, button: "left")
    }

    override func rightMouseDown(with event: NSEvent) {
        beginPress(event, button: "right")
    }

    override func rightMouseDragged(with event: NSEvent) {
        handleDragMove(event, button: "right")
    }

    override func rightMouseUp(with event: NSEvent) {
        endPress(event, button: "right")
    }

    override func scrollWheel(with event: NSEvent) {
        guard interactive, let onInput, let p = pagePoint(event) else { return }
        let factor: CGFloat = event.hasPreciseScrollingDeltas ? 1 : 40
        onInput(BrowserInputEventDTO(
            kind: .mouseWheel,
            x: Double(p.x),
            y: Double(p.y),
            deltaX: Double(-event.scrollingDeltaX * factor),
            deltaY: Double(-event.scrollingDeltaY * factor)
        ))
    }

    override func keyDown(with event: NSEvent) {
        guard interactive, let onInput else { return super.keyDown(with: event) }
        if event.modifierFlags.contains(.command), let ch = event.charactersIgnoringModifiers?.lowercased() {
            switch ch {
            case "v":
                if let s = NSPasteboard.general.string(forType: .string), !s.isEmpty {
                    onInput(BrowserInputEventDTO(kind: .insertText, text: s))
                }
            case "a":
                onInput(BrowserInputEventDTO(kind: .editCommand, command: "selectAll"))
            case "x":
                onInput(BrowserInputEventDTO(kind: .editCommand, command: "cut"))
            case "c":
                onInput(BrowserInputEventDTO(kind: .editCommand, command: "copy"))
            case "z":
                onInput(BrowserInputEventDTO(
                    kind: .editCommand,
                    command: event.modifierFlags.contains(.shift) ? "redo" : "undo"
                ))
            default:
                super.keyDown(with: event)
            }
            return
        }
        interpretKeyEvents([event])
    }

    // MARK: - NSTextInputClient (supports Chinese Pinyin and other IMEs)

    func insertText(_ string: Any, replacementRange: NSRange) {
        let text = (string as? NSAttributedString)?.string ?? (string as? String) ?? ""
        marked = NSMutableAttributedString()
        if !text.isEmpty {
            onInput?(BrowserInputEventDTO(kind: .insertText, text: text))
        }
    }

    override func doCommand(by selector: Selector) {
        let map: [Selector: String] = [
            #selector(insertNewline(_:)): "Enter",
            #selector(insertTab(_:)): "Tab",
            #selector(cancelOperation(_:)): "Escape",
            #selector(deleteBackward(_:)): "Backspace",
            #selector(deleteForward(_:)): "Delete",
            #selector(moveUp(_:)): "ArrowUp",
            #selector(moveDown(_:)): "ArrowDown",
            #selector(moveLeft(_:)): "ArrowLeft",
            #selector(moveRight(_:)): "ArrowRight",
            #selector(scrollPageUp(_:)): "PageUp",
            #selector(scrollPageDown(_:)): "PageDown",
            #selector(pageUp(_:)): "PageUp",
            #selector(pageDown(_:)): "PageDown",
            #selector(moveToBeginningOfLine(_:)): "Home",
            #selector(moveToEndOfLine(_:)): "End",
            #selector(scrollToBeginningOfDocument(_:)): "Home",
            #selector(scrollToEndOfDocument(_:)): "End",
        ]
        if let name = map[selector] {
            onInput?(BrowserInputEventDTO(kind: .key, key: name))
        }
    }

    func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        if let s = string as? NSAttributedString {
            marked = NSMutableAttributedString(attributedString: s)
        } else if let s = string as? String {
            marked = NSMutableAttributedString(string: s)
        }
    }

    func unmarkText() { marked = NSMutableAttributedString() }
    func selectedRange() -> NSRange { NSRange(location: 0, length: 0) }
    func markedRange() -> NSRange {
        marked.length > 0 ? NSRange(location: 0, length: marked.length) : NSRange(location: NSNotFound, length: 0)
    }
    func hasMarkedText() -> Bool { marked.length > 0 }
    func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? { nil }
    func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }
    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        let r = convert(NSRect(x: pageRect.minX + 20, y: pageRect.minY + 20, width: 1, height: 18), to: nil)
        return window?.convertToScreen(r) ?? r
    }
    func characterIndex(for point: NSPoint) -> Int { 0 }
}

/// Borderless, non-activating floating panel. Only becomes key while the user has taken over.
final class BrowserFloatingPanel: NSPanel {
    var acceptsKey = false
    override var canBecomeKey: Bool { acceptsKey }
    override var canBecomeMain: Bool { false }
    override var isExcludedFromWindowsMenu: Bool { get { true } set {} }
}

/// Enlarged top-most floating window centered on the main HarnessGroup window during user intervention.
@MainActor
final class BrowserWindowController: NSObject, NSWindowDelegate {
    static let minSize = NSSize(width: BrowserPiP.minSize.width, height: BrowserPiP.minSize.height)
    private(set) var panel: BrowserFloatingPanel?
    private weak var store: EndpointStore?

    var isVisible: Bool { panel?.isVisible ?? false }

    func configuredSize() -> NSSize {
        let w = store?.browserFloatWidth ?? Double(BrowserPiP.defaultFloatSize.width)
        let h = store?.browserFloatHeight ?? Double(BrowserPiP.defaultFloatSize.height)
        let clamped = BrowserPiP.clampSize(CGSize(width: w, height: h))
        return NSSize(width: clamped.width, height: clamped.height)
    }

    static func mainWindowFrame() -> NSRect? {
        NSApp?.windows.first { $0.isVisible && $0.canBecomeMain && !($0 is NSPanel) }?.frame
    }

    func targetFrame() -> NSRect {
        let main = Self.mainWindowFrame()
        let screen = NSScreen.screens.first { main.map($0.frame.intersects) ?? false } ?? NSScreen.main
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        return BrowserPiP.centeredFrame(size: configuredSize(), around: main ?? visible, visible: visible)
    }

    func showFloating(store: EndpointStore, animated: Bool) {
        self.store = store
        let p = panel ?? makePanel(store)
        if p.isVisible {
            p.orderFrontRegardless()
            return
        }
        let target = targetFrame()
        if animated {
            let start = target.insetBy(dx: target.width * 0.08, dy: target.height * 0.08)
            p.alphaValue = 0
            p.setFrame(start, display: false)
            p.orderFrontRegardless()
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.22
                ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
                p.animator().setFrame(target, display: true)
                p.animator().alphaValue = 1
            }
        } else {
            p.alphaValue = 1
            p.setFrame(target, display: true)
            p.orderFrontRegardless()
        }
    }

    func hide() {
        guard let panel else { return }
        panel.acceptsKey = false
        panel.orderOut(nil)
    }

    func applyConfiguredSizeIfVisible() {
        guard let panel, panel.isVisible else { return }
        panel.setFrame(targetFrame(), display: true)
    }

    func syncInput(mode: BrowserInputMode) {
        guard let panel, panel.isVisible else { return }
        let was = panel.acceptsKey
        panel.acceptsKey = mode == .user
        panel.isMovableByWindowBackground = mode == .preview
        if mode == .user {
            if !was { panel.makeKey() }
            if let canvas = Self.findCanvas(in: panel.contentView), panel.firstResponder !== canvas {
                panel.makeFirstResponder(canvas)
            }
        } else if panel.isKeyWindow {
            panel.resignKey()
        }
    }

    private static func findCanvas(in view: NSView?) -> NSView? {
        guard let view else { return nil }
        if view is RemoteBrowserCanvasView { return view }
        for sub in view.subviews {
            if let found = findCanvas(in: sub) { return found }
        }
        return nil
    }

    private func makePanel(_ store: EndpointStore) -> BrowserFloatingPanel {
        let p = BrowserFloatingPanel(
            contentRect: NSRect(origin: .zero, size: configuredSize()),
            styleMask: [.borderless, .nonactivatingPanel, .resizable],
            backing: .buffered,
            defer: false
        )
        p.isFloatingPanel = true
        p.acceptsMouseMovedEvents = true
        p.level = .floating
        p.hidesOnDeactivate = false
        p.becomesKeyOnlyIfNeeded = false
        p.acceptsKey = false
        p.isReleasedWhenClosed = false
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = true
        p.isMovableByWindowBackground = true
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        p.minSize = Self.minSize
        p.delegate = self
        let hosting = NSHostingView(
            rootView: BrowserPanelView(frames: store.browserFrames).environmentObject(store)
        )
        hosting.sizingOptions = []
        p.contentView = hosting
        p.minSize = Self.minSize
        panel = p
        return p
    }

    func windowWillResize(_ sender: NSWindow, to frameSize: NSSize) -> NSSize {
        NSSize(width: max(frameSize.width, Self.minSize.width), height: max(frameSize.height, Self.minSize.height))
    }
}
