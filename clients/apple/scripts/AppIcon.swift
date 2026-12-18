import AppKit

// Render the original artwork at each macOS icon scale, preserving its aspect ratio.
let image = NSImage(contentsOfFile: CommandLine.arguments[1])!
let iconset = URL(fileURLWithPath: CommandLine.arguments[2])
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = points * scale
        let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.imageInterpolation = .high
        let side = CGFloat(pixels)
        let tile = CGRect(x: 0, y: 0, width: side, height: side).insetBy(dx: side * 0.095, dy: side * 0.095)
        let radius = tile.width * 0.225
        NSBezierPath(roundedRect: tile, xRadius: radius, yRadius: radius).addClip()
        // The HG mark is centred at (322, 309) in the 618 × 558 source (top-left origin).
        let unit = tile.width / 618
        NSColor(srgbRed: 0.052, green: 0.073, blue: 0.13, alpha: 1).setFill()
        tile.fill()
        image.draw(
            in: CGRect(
                x: tile.midX - unit * 322, y: tile.minY + unit * 60,
                width: unit * 618, height: unit * 558))
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 2 ? "@2x" : ""
        let name = "icon_\(points)x\(points)\(suffix).png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: iconset.appendingPathComponent(name))
    }
}
