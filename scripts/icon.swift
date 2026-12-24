// Draws the app icon: an activity graph on an old green phosphor screen.
// Usage: swift scripts/icon.swift target/iProcess.iconset
import AppKit

let folder = CommandLine.arguments[1]
try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)

let space = CGColorSpace(name: CGColorSpace.sRGB)!

func color(_ hex: Int, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}

func gradient(_ colors: [CGColor]) -> CGGradient {
    CGGradient(colorsSpace: space, colors: colors as CFArray, locations: nil)!
}

func draw(_ pixels: Int) -> Data {
    let context = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8,
                            bytesPerRow: 0, space: space,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let unit = CGFloat(pixels) / 1024
    context.scaleBy(x: unit, y: unit)
    let small = pixels <= 32

    // The screen fills the standard icon shape, so macOS does not frame it.
    let screen = CGRect(x: 100, y: 100, width: 824, height: 824)
    let outline = CGPath(roundedRect: screen, cornerWidth: 185, cornerHeight: 185, transform: nil)
    context.saveGState()
    context.setShadow(offset: CGSize(width: 0, height: -14 * unit), blur: 28 * unit,
                      color: color(0x000000, 0.45))
    context.addPath(outline)
    context.setFillColor(color(0x04140A))
    context.fillPath()
    context.restoreGState()

    context.saveGState()
    context.addPath(outline)
    context.clip()

    // Phosphor glow, brighter in the middle like a curved tube.
    let center = CGPoint(x: 512, y: 500)
    context.drawRadialGradient(gradient([color(0x14532B), color(0x0A2E17), color(0x03110A)]),
                               startCenter: center, startRadius: 0, endCenter: center,
                               endRadius: 600, options: .drawsAfterEndLocation)

    // Grid.
    if !small {
        context.setFillColor(color(0x4CC670, 0.28))
        for step in 1..<6 {
            let offset = 100 + 824 * CGFloat(step) / 6
            context.fill(CGRect(x: offset - 2, y: 100, width: 4, height: 824))
            context.fill(CGRect(x: 100, y: offset - 2, width: 824, height: 4))
        }
    }

    // The graph.
    let points = [(100, 330), (250, 330), (350, 470), (450, 390), (560, 740), (680, 430),
                  (780, 540), (924, 450)].map { CGPoint(x: $0.0, y: $0.1) }
    let area = CGMutablePath()
    area.addLines(between: [CGPoint(x: 100, y: 100)] + points + [CGPoint(x: 924, y: 100)])
    context.saveGState()
    context.addPath(area)
    context.clip()
    context.drawLinearGradient(gradient([color(0x55FF6E, 0.5), color(0x55FF6E, 0.03)]),
                               start: CGPoint(x: 0, y: 740), end: CGPoint(x: 0, y: 100), options: [])
    context.restoreGState()
    let line = CGMutablePath()
    line.addLines(between: points)
    context.setLineJoin(.round)
    for (width, blur, ink) in [(small ? 66 : 34, 60, 0x3BEA5C), (small ? 58 : 26, 24, 0x9BFFA0)] {
        context.setShadow(offset: .zero, blur: CGFloat(blur) * unit, color: color(0x4DFF6A))
        context.addPath(line)
        context.setStrokeColor(color(ink))
        context.setLineWidth(CGFloat(width))
        context.strokePath()
    }
    context.setShadow(offset: .zero, blur: 0, color: nil)

    // Scan lines.
    if pixels >= 256 {
        context.setFillColor(color(0x000000, 0.2))
        for y in stride(from: 100, to: 924, by: 16) {
            context.fill(CGRect(x: 100, y: y, width: 824, height: 6))
        }
    }

    // Glass reflection.
    let shine = CGMutablePath()
    shine.move(to: CGPoint(x: 100, y: 924))
    shine.addLine(to: CGPoint(x: 924, y: 924))
    shine.addLine(to: CGPoint(x: 924, y: 770))
    shine.addQuadCurve(to: CGPoint(x: 100, y: 600), control: CGPoint(x: 480, y: 740))
    shine.closeSubpath()
    context.addPath(shine)
    context.clip()
    context.drawLinearGradient(gradient([color(0xFFFFFF, 0.34), color(0xFFFFFF, 0.04)]),
                               start: CGPoint(x: 0, y: 924), end: CGPoint(x: 0, y: 600), options: [])
    context.restoreGState()

    // Edge of the glass.
    context.saveGState()
    context.addPath(outline)
    context.clip()
    context.addPath(outline)
    context.setStrokeColor(color(0xBFFFCB, 0.35))
    context.setLineWidth(12)
    context.strokePath()
    context.restoreGState()

    let rep = NSBitmapImageRep(cgImage: context.makeImage()!)
    return rep.representation(using: .png, properties: [:])!
}

for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let suffix = scale == 2 ? "@2x" : ""
        let file = "\(folder)/icon_\(size)x\(size)\(suffix).png"
        try draw(size * scale).write(to: URL(fileURLWithPath: file))
    }
}
