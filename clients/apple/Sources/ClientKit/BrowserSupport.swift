import CoreGraphics
import Foundation
import ImageIO

enum BrowserInputMode {
    case preview, takeOverOnPress, user

    static func resolve(
        page: BrowserPageStateDTO?, floating: Bool, takeoverPending: Bool, paymentPending: Bool
    ) -> Self {
        guard let page, page.active else { return .preview }
        if page.controller == .user { return .user }
        // A login window can appear before browser_handoff reaches the Worker.
        // Only a deliberate press may request control. Payment prompts retain their own controls.
        guard !paymentPending, !page.paymentPromptPending,
              takeoverPending || (floating && page.loginPage) else { return .preview }
        return .takeOverOnPress
    }
}

/// Controller changes share the same FIFO as input, including the first press of a takeover.
struct BrowserInputQueue {
    enum Command: Equatable {
        case controller(BrowserControllerDTO)
        case input(BrowserInputEventDTO)
    }

    private var commands: [Command] = []
    private var pressedButton: String?

    mutating func setController(_ controller: BrowserControllerDTO) {
        if controller == .ai { pressedButton = nil }
        commands.append(.controller(controller))
    }

    mutating func enqueue(_ input: BrowserInputEventDTO, mode: BrowserInputMode, direct: Bool) {
        guard mode != .preview else { return }
        let button = input.button ?? ""
        switch input.kind {
        case .mousePressed:
            if mode == .takeOverOnPress { setController(.user) }
            pressedButton = button
        case .mouseMoved where !button.isEmpty:
            // Keep the captured drag while the new controller state is in flight.
            guard pressedButton == button else { return }
        case .mouseReleased:
            guard pressedButton == button else { return }
            pressedButton = nil
        default:
            guard mode == .user else { return }
        }
        // Only merge adjacent moves. Direct streams can retain finer samples than unary relay RPCs.
        if input.kind == .mouseMoved, case .input(let last) = commands.last,
           last.kind == .mouseMoved, last.button == input.button {
            let distance = hypot((input.x ?? 0) - (last.x ?? 0), (input.y ?? 0) - (last.y ?? 0))
            let limit = direct ? 24 : 6
            let full = commands.count >= limit && commands.suffix(limit).allSatisfy {
                guard case .input(let move) = $0 else { return false }
                return move.kind == .mouseMoved && move.button == input.button
            }
            if button.isEmpty || distance < (direct ? 1 : 28) || full {
                commands[commands.count - 1] = .input(input)
                return
            }
        }
        commands.append(.input(input))
    }

    mutating func popFirst() -> Command? {
        commands.isEmpty ? nil : commands.removeFirst()
    }
}

/// Pure geometry and overlay-state helpers shared by the docked inspector browser panel
/// and the centered floating intervention window (aligned 1:1 with HarnessStudio BrowserPiP & BrowserGeometry).
enum BrowserPiP {
    enum OverlayState: Equatable {
        case compact
        case intervention
    }

    static func state(
        userControls: Bool,
        handoffPending: Bool,
        loginPage: Bool,
        paymentPrompt: Bool
    ) -> OverlayState {
        (userControls || handoffPending || loginPage || paymentPrompt) ? .intervention : .compact
    }

    /// Login, slider/CAPTCHA challenges, and AI takeover handoffs open directly in the sharp
    /// zero-latency local `WKWebView` proxy window instead of first showing the compressed
    /// remote JPEG floating window. Payment/order confirmations stay on the remote live DOM.
    static func prefersLocalAuth(
        takeoverPending: Bool,
        handoffPending: Bool,
        loginPage: Bool,
        paymentPrompt: Bool
    ) -> Bool {
        if paymentPrompt { return false }
        return takeoverPending || handoffPending || loginPage
    }

    static let defaultFloatSize = CGSize(width: 880, height: 600)
    static let minSize = CGSize(width: 320, height: 220)
    static let maxConfigurable = CGSize(width: 2400, height: 1600)
    static let screenMargin: CGFloat = 24

    static func clampSize(_ size: CGSize) -> CGSize {
        CGSize(
            width: min(max(size.width.rounded(), minSize.width), maxConfigurable.width),
            height: min(max(size.height.rounded(), minSize.height), maxConfigurable.height)
        )
    }

    static func centeredFrame(size: CGSize, around: CGRect, visible: CGRect) -> CGRect {
        let w = min(size.width, max(visible.width - 2 * screenMargin, minSize.width))
        let h = min(size.height, max(visible.height - 2 * screenMargin, minSize.height))
        var x = around.midX - w / 2
        var y = around.midY - h / 2
        x = min(max(x, visible.minX), max(visible.maxX - w, visible.minX))
        y = min(max(y, visible.minY), max(visible.maxY - h, visible.minY))
        return CGRect(x: x, y: y, width: w, height: h)
    }

    static func shouldHideOnRunEnd(
        otherRunActive: Bool,
        userControls: Bool,
        handoffPending: Bool,
        openedManually: Bool
    ) -> Bool {
        !(otherRunActive || userControls || handoffPending || openedManually)
    }
}

enum BrowserGeometry {
    /// Aspect-fit rect of a page of size `page` inside `bounds`, centered horizontally and top-aligned.
    static func fit(page: CGSize, in bounds: CGSize) -> CGRect {
        guard page.width > 0, page.height > 0, bounds.width > 0, bounds.height > 0 else {
            return CGRect(origin: .zero, size: bounds)
        }
        let scale = min(bounds.width / page.width, bounds.height / page.height)
        let w = page.width * scale
        let h = page.height * scale
        return CGRect(x: (bounds.width - w) / 2, y: 0, width: w, height: h)
    }

    /// View point (top-left origin) -> page CSS pixels; nil outside the drawn page.
    static func pagePoint(_ point: CGPoint, page: CGSize, in bounds: CGSize) -> CGPoint? {
        let r = fit(page: page, in: bounds)
        guard r.width > 0, r.height > 0, r.contains(point) else { return nil }
        return CGPoint(
            x: (point.x - r.minX) / r.width * page.width,
            y: (point.y - r.minY) / r.height * page.height
        )
    }

    /// Clamps view point into the drawn page rect so active drags and mouseUp releases outside
    /// the viewport border never drop events or leave remote slider buttons stuck down.
    static func clampedPagePoint(_ point: CGPoint, page: CGSize, in bounds: CGSize) -> CGPoint? {
        let r = fit(page: page, in: bounds)
        guard r.width > 0, r.height > 0 else { return nil }
        let clampedX = min(max(point.x, r.minX), r.maxX)
        let clampedY = min(max(point.y, r.minY), r.maxY)
        return CGPoint(
            x: (clampedX - r.minX) / r.width * page.width,
            y: (clampedY - r.minY) / r.height * page.height
        )
    }
}

// MARK: - Incremental Browser Delta Frames, Compositor & Frame Stats

/// Dirty-rect metadata for QUIC type-4 browser frames (top-left pixel coordinates).
struct BrowserFramePatchDTO: Equatable, Sendable {
    var fullWidth: Int
    var fullHeight: Int
    var x: Int
    var y: Int
    var width: Int
    var height: Int
    var isKeyframe: Bool
    var startsScene = false
    var isRegion = false
}

/// Wire codec for QUIC `FRAME_BROWSER_DELTA_JPEG` (type 4):
/// `[0..8] frame_seq: u64 BE | [8..16] timestamp_unix_ms: u64 BE | [16..20] full_width: u32 BE |
///  [20..24] full_height: u32 BE | [24..28] rect_x: u32 BE | [28..32] rect_y: u32 BE |
///  [32..36] rect_w: u32 BE | [36..40] rect_h: u32 BE | [40] flags: u8 | [41..] jpeg`.
/// Flags: 1 = keyframe, 2 = scene start, 4 = independent datagram preview.
enum BrowserDeltaFrameCodec {
    static let headerLength = 41
    static let flagKeyframe: UInt8 = 0x01

    static func decode(_ payload: Data, sessionID: String) -> BrowserStreamEventDTO? {
        guard payload.count > headerLength else { return nil }
        let seq = readUInt64BE(payload, offset: 0)
        let tsRaw = readUInt64BE(payload, offset: 8)
        let fullWidth = Int(readUInt32BE(payload, offset: 16))
        let fullHeight = Int(readUInt32BE(payload, offset: 20))
        let rectX = Int(readUInt32BE(payload, offset: 24))
        let rectY = Int(readUInt32BE(payload, offset: 28))
        let rectW = Int(readUInt32BE(payload, offset: 32))
        let rectH = Int(readUInt32BE(payload, offset: 36))
        let flags = payload[payload.startIndex + 40]
        guard fullWidth > 0, fullHeight > 0, fullWidth <= 8192, fullHeight <= 8192,
              rectW > 0, rectH > 0,
              rectX >= 0, rectY >= 0,
              rectX + rectW <= fullWidth, rectY + rectH <= fullHeight else {
            return nil
        }
        let jpeg = payload.subdata(in: (payload.startIndex + headerLength)..<payload.endIndex)
        guard !jpeg.isEmpty else { return nil }

        let patch = BrowserFramePatchDTO(
            fullWidth: fullWidth,
            fullHeight: fullHeight,
            x: rectX,
            y: rectY,
            width: rectW,
            height: rectH,
            isKeyframe: (flags & flagKeyframe) != 0,
            startsScene: flags & 2 != 0,
            isRegion: flags & 4 != 0
        )
        var ev = BrowserStreamEventDTO()
        ev.sessionId = sessionID
        ev.jpegFrame = jpeg
        ev.frameWidth = Double(fullWidth)
        ev.frameHeight = Double(fullHeight)
        ev.frameSeq = seq
        ev.timestampUnixMs = tsRaw <= UInt64(Int64.max) ? Int64(tsRaw) : 0
        ev.framePatch = patch
        return ev
    }

    static func encode(seq: UInt64, timestampUnixMs: Int64, patch: BrowserFramePatchDTO, jpeg: Data) -> Data {
        var out = Data(capacity: headerLength + jpeg.count)
        appendUInt64BE(seq, to: &out)
        appendUInt64BE(UInt64(max(0, timestampUnixMs)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.fullWidth)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.fullHeight)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.x)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.y)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.width)), to: &out)
        appendUInt32BE(UInt32(max(0, patch.height)), to: &out)
        var flags: UInt8 = patch.isKeyframe ? flagKeyframe : 0
        if patch.startsScene { flags |= 2 }
        if patch.isRegion { flags |= 4 }
        out.append(flags)
        out.append(jpeg)
        return out
    }

    private static func readUInt32BE(_ data: Data, offset: Int) -> UInt32 {
        let idx = data.startIndex + offset
        return (UInt32(data[idx]) << 24)
            | (UInt32(data[idx + 1]) << 16)
            | (UInt32(data[idx + 2]) << 8)
            | UInt32(data[idx + 3])
    }

    private static func readUInt64BE(_ data: Data, offset: Int) -> UInt64 {
        let hi = UInt64(readUInt32BE(data, offset: offset))
        let lo = UInt64(readUInt32BE(data, offset: offset + 4))
        return (hi << 32) | lo
    }

    private static func appendUInt32BE(_ value: UInt32, to data: inout Data) {
        var be = value.bigEndian
        withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
    }

    private static func appendUInt64BE(_ value: UInt64, to data: inout Data) {
        var be = value.bigEndian
        withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
    }
}

/// Maintains a persistent offscreen RGBA bitmap canvas and composites full keyframes
/// and incremental dirty-rect JPEG patches onto it.
struct BrowserFrameCompositor {
    private var context: CGContext?
    private var canvasWidth = 0
    private var canvasHeight = 0
    private var hasCanvas = false

    private static let decodeOptions: CFDictionary = [
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceShouldAllowFloat: false,
    ] as CFDictionary

    private static let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()

    mutating func reset() {
        context = nil
        canvasWidth = 0
        canvasHeight = 0
        hasCanvas = false
    }

    @discardableResult
    mutating func apply(jpegData: Data, patch: BrowserFramePatchDTO?) -> Bool {
        guard let source = CGImageSourceCreateWithData(jpegData as CFData, nil),
              let cgImage = CGImageSourceCreateImageAtIndex(source, 0, Self.decodeOptions) else {
            return false
        }
        let isFullFrame = (patch == nil) || (patch?.isKeyframe == true)
        if isFullFrame {
            let targetW = (patch?.fullWidth ?? 0) > 0 ? patch!.fullWidth : cgImage.width
            let targetH = (patch?.fullHeight ?? 0) > 0 ? patch!.fullHeight : cgImage.height
            guard targetW > 0, targetH > 0 else { return false }
            if context == nil || canvasWidth != targetW || canvasHeight != targetH {
                guard let newCtx = CGContext(
                    data: nil,
                    width: targetW,
                    height: targetH,
                    bitsPerComponent: 8,
                    bytesPerRow: 0,
                    space: Self.colorSpace,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                ) else {
                    return false
                }
                newCtx.interpolationQuality = .none
                context = newCtx
                canvasWidth = targetW
                canvasHeight = targetH
            }
            guard let ctx = context else { return false }
            ctx.interpolationQuality = (cgImage.width == targetW && cgImage.height == targetH) ? .none : .high
            ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: targetW, height: targetH))
            hasCanvas = true
            return true
        }

        guard let patch, hasCanvas, let ctx = context,
              patch.fullWidth == canvasWidth, patch.fullHeight == canvasHeight,
              patch.x >= 0, patch.y >= 0, patch.width > 0, patch.height > 0,
              patch.x + patch.width <= canvasWidth, patch.y + patch.height <= canvasHeight else {
            return false
        }
        // Wire patch coordinates use top-left origin; CoreGraphics uses bottom-left origin.
        let cgY = canvasHeight - patch.y - patch.height
        ctx.interpolationQuality = (cgImage.width == patch.width && cgImage.height == patch.height) ? .none : .high
        ctx.draw(cgImage, in: CGRect(x: patch.x, y: cgY, width: patch.width, height: patch.height))
        return true
    }

    func makeCGImage() -> CGImage? {
        hasCanvas ? context?.makeImage() : nil
    }
}

/// Client-side browser stream delivery & latency statistics for diagnostics.
struct BrowserFrameStatsTracker: Sendable {
    static let staleFrameMaxAgeMs: Int64 = 350
    private static let minValidUnixMs: Int64 = 1_000_000_000_000

    private(set) var totalFrames: UInt64 = 0
    private(set) var keyframeCount: UInt64 = 0
    private(set) var deltaFrameCount: UInt64 = 0
    private(set) var totalBytes: UInt64 = 0
    private(set) var keyframeBytes: UInt64 = 0
    private(set) var deltaBytes: UInt64 = 0
    private(set) var staleDropped: UInt64 = 0
    private(set) var lastLatencyMs: Int64?
    private(set) var maxLatencyMs: Int64 = 0
    private var latencySumMs: Int64 = 0
    private var latencySamples: UInt64 = 0
    private var lastReportUptime: TimeInterval = 0

    static func isStale(timestampUnixMs: Int64, nowUnixMs: Int64) -> Bool {
        guard timestampUnixMs >= minValidUnixMs, nowUnixMs >= timestampUnixMs else { return false }
        return (nowUnixMs - timestampUnixMs) > staleFrameMaxAgeMs
    }

    mutating func recordFrame(isDelta: Bool, byteCount: Int, timestampUnixMs: Int64, nowUnixMs: Int64) {
        let bytes = UInt64(max(0, byteCount))
        totalFrames &+= 1
        totalBytes &+= bytes
        if isDelta {
            deltaFrameCount &+= 1
            deltaBytes &+= bytes
        } else {
            keyframeCount &+= 1
            keyframeBytes &+= bytes
        }
        if timestampUnixMs >= Self.minValidUnixMs, nowUnixMs >= timestampUnixMs {
            let age = nowUnixMs - timestampUnixMs
            if age <= 60_000 {
                lastLatencyMs = age
                if age > maxLatencyMs { maxLatencyMs = age }
                latencySumMs += age
                latencySamples &+= 1
            }
        }
    }

    mutating func recordStaleDropped(_ count: UInt64 = 1) {
        staleDropped &+= count
    }

    mutating func shouldReport(nowUptime: TimeInterval, interval: TimeInterval = 5.0) -> Bool {
        if lastReportUptime == 0 {
            lastReportUptime = nowUptime
            return false
        }
        if nowUptime - lastReportUptime >= interval {
            lastReportUptime = nowUptime
            return true
        }
        return false
    }

    func diagFields(sessionID: String, workerID: String, deltaEnabled: Bool) -> [String: Any] {
        let deltaRatioPct = totalFrames > 0 ? Double(deltaFrameCount) * 100.0 / Double(totalFrames) : 0.0
        let avgKeyBytes = keyframeCount > 0 ? keyframeBytes / keyframeCount : 0
        let avgDeltaBytes = deltaFrameCount > 0 ? deltaBytes / deltaFrameCount : 0
        let avgAgeMs = latencySamples > 0 ? latencySumMs / Int64(latencySamples) : 0
        var fields: [String: Any] = [
            "session_id": sessionID,
            "worker_id": workerID,
            "delta_enabled": deltaEnabled,
            "total_frames": totalFrames,
            "keyframe_count": keyframeCount,
            "delta_frame_count": deltaFrameCount,
            "delta_ratio_pct": (deltaRatioPct * 10).rounded() / 10,
            "total_bytes": totalBytes,
            "avg_keyframe_bytes": avgKeyBytes,
            "avg_delta_bytes": avgDeltaBytes,
            "stale_dropped": staleDropped,
            "avg_frame_age_ms": avgAgeMs,
            "max_frame_age_ms": maxLatencyMs,
        ]
        if let lastLatencyMs {
            fields["last_frame_age_ms"] = lastLatencyMs
        }
        return fields
    }
}

/// Both the reliable reader and independent datagram callbacks access this state.
/// Only a reliable keyframe may bind the preview to a new page/viewport.
final class BrowserRegionGate: @unchecked Sendable {
    private let subscription: UInt64?
    private let lock = NSLock()
    private var page: BrowserPageStateDTO?
    private var scene: UInt64 = 0
    private var latest: UInt64 = 0
    private var dimensions = (0, 0)
    private var accepted = 0
    private var discarded = 0

    init(subscription: UInt64?) { self.subscription = subscription }
    var enabled: Bool { subscription != nil }

    func observe(state: BrowserPageStateDTO) {
        lock.withLock {
            if !state.active || page?.url != state.url || page?.viewportWidth != state.viewportWidth
                || page?.viewportHeight != state.viewportHeight {
                scene = 0
            }
            page = state
        }
    }

    func observe(frame: BrowserStreamEventDTO) {
        guard let patch = frame.framePatch else { return }
        lock.withLock {
            if patch.isKeyframe && patch.startsScene {
                scene = frame.frameSeq
                dimensions = (patch.fullWidth, patch.fullHeight)
                latest = scene
            }
            latest = max(latest, frame.frameSeq)
        }
    }

    func accept(_ data: Data, sessionID: String) -> BrowserStreamEventDTO? {
        guard let subscription, data.count > 57, data.count <= 1200 else { return nil }
        func number(_ offset: Int) -> UInt64 {
            data.dropFirst(offset).prefix(8).reduce(0) { ($0 << 8) | UInt64($1) }
        }
        return lock.withLock {
            guard number(0) == subscription, scene != 0, number(8) == scene,
                  let ev = BrowserDeltaFrameCodec.decode(Data(data.dropFirst(16)), sessionID: sessionID),
                  let patch = ev.framePatch, patch.isRegion, !patch.isKeyframe, !patch.startsScene,
                  dimensions == (patch.fullWidth, patch.fullHeight), ev.frameSeq > latest
            else { discarded += 1; return nil }
            latest = ev.frameSeq
            accepted += 1
            return ev
        }
    }

    func stats(sessionID: String) -> [String: Any] {
        lock.withLock { ["session_id": sessionID, "received": accepted, "discarded": discarded] }
    }
}

/// Compare recent deliveries, ignoring idle refinement tiles and clock anomalies.
/// An old cached image at relay subscription time is not evidence of a faster path.
struct BrowserPathQuality {
    private var slowCount = 0
    private var directAge: Int64 = 0
    private var directSeq: UInt64 = 0
    private var relaySeq: UInt64 = 0
    private var wins = 0
    private var nextProbe: TimeInterval = 0

    mutating func direct(seq: UInt64, age: Int64, uptime: TimeInterval, busy: Bool) -> Bool {
        guard seq > directSeq, (0...60_000).contains(age) else { return false }
        directSeq = seq
        directAge = age
        slowCount = age >= 1200 ? slowCount + 1 : 0
        guard slowCount >= 3, !busy, uptime >= nextProbe else { return false }
        nextProbe = uptime + 45
        wins = 0
        relaySeq = 0
        return true
    }

    mutating func betterRelay(seq: UInt64, age: Int64, busy: Bool) -> Bool {
        guard !busy, slowCount >= 3, seq > max(relaySeq, directSeq),
              (0...650).contains(age), age * 2 < directAge else {
            wins = 0
            return false
        }
        relaySeq = seq
        wins += 1
        return wins >= 3
    }
}
