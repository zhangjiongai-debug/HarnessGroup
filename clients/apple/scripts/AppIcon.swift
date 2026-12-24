import AppKit
import Foundation

// Render the original artwork at each macOS icon scale, preserving its aspect ratio.
// When the output path ends with ".icns", writes a standard Apple ICNS container directly
// (avoiding headless/sandbox iconutil failures); otherwise writes PNGs into an .iconset directory.
let image = NSImage(contentsOfFile: CommandLine.arguments[1])!
let outputURL = URL(fileURLWithPath: CommandLine.arguments[2])
let writeICNS = outputURL.pathExtension.lowercased() == "icns"

let specs: [(points: Int, scale: Int, ostype: String)] = [
    (16, 1, "icp4"),
    (16, 2, "ic11"),
    (32, 1, "icp5"),
    (32, 2, "ic12"),
    (128, 1, "ic07"),
    (128, 2, "ic13"),
    (256, 1, "ic08"),
    (256, 2, "ic14"),
    (512, 1, "ic09"),
    (512, 2, "ic10"),
]

var icnsChunks = Data()

for spec in specs {
    let pixels = spec.points * spec.scale
    let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = NSSize(width: spec.points, height: spec.points)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    NSGraphicsContext.current?.imageInterpolation = .high
    let side = CGFloat(spec.points)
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

    let pngData = bitmap.representation(using: .png, properties: [:])!
    if writeICNS {
        icnsChunks.append(contentsOf: spec.ostype.utf8)
        var chunkLen = UInt32(8 + pngData.count).bigEndian
        withUnsafeBytes(of: &chunkLen) { icnsChunks.append(contentsOf: $0) }
        icnsChunks.append(pngData)
    } else {
        let suffix = spec.scale == 2 ? "@2x" : ""
        let name = "icon_\(spec.points)x\(spec.points)\(suffix).png"
        try pngData.write(to: outputURL.appendingPathComponent(name))
    }
}

if writeICNS {
    var icns = Data("icns".utf8)
    var totalLen = UInt32(8 + icnsChunks.count).bigEndian
    withUnsafeBytes(of: &totalLen) { icns.append(contentsOf: $0) }
    icns.append(icnsChunks)
    try icns.write(to: outputURL)
}
