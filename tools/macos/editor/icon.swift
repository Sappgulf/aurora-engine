// Draws the Aurora mark into a macOS iconset folder given as the argument.
import AppKit

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = points * scale
        let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        let size = CGFloat(pixels)
        let tile = NSRect(x: size * 0.098, y: size * 0.098, width: size * 0.804, height: size * 0.804)
        let shape = NSBezierPath(roundedRect: tile, xRadius: size * 0.18, yRadius: size * 0.18)
        NSGradient(colors: [NSColor(red: 0.07, green: 0.09, blue: 0.16, alpha: 1), NSColor(red: 0.13, green: 0.23, blue: 0.33, alpha: 1)])!
            .draw(in: shape, angle: 90)
        // Same outline as the editor's toolbar mark, in a 24-unit box with y down.
        func point(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
            NSPoint(x: tile.minX + tile.width * (0.17 + x / 24 * 0.66), y: tile.minY + tile.height * (0.87 - y / 24 * 0.66))
        }
        let mark = NSBezierPath()
        for outline in [
            [(2, 20), (11.8, 3), (15.8, 9.9), (13.3, 14.2), (11.8, 11.6), (7.1, 20)],
            [(12.1, 20), (17.1, 11.4), (22, 20)],
        ] as [[(CGFloat, CGFloat)]] {
            mark.move(to: point(outline[0].0, outline[0].1))
            outline.dropFirst().forEach { mark.line(to: point($0.0, $0.1)) }
            mark.close()
        }
        NSGradient(colors: [NSColor(red: 0.45, green: 0.92, blue: 0.76, alpha: 1), NSColor(red: 0.62, green: 0.72, blue: 1, alpha: 1)])!
            .draw(in: mark, angle: 60)
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
}
