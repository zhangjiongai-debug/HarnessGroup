import CoreGraphics
import Foundation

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

    static let defaultFloatSize = CGSize(width: 1120, height: 780)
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
