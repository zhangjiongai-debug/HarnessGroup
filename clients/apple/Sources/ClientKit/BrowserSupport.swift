import CoreGraphics
import Foundation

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
