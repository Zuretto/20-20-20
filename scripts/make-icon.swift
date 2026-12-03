// Renders packaging/AppIcon.icns: a white "eye" SF Symbol on a teal squircle.
// Usage: swift scripts/make-icon.swift
import AppKit

func render(_ px: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px,
                               bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = CGFloat(px) / 1024
    // macOS icon grid: 824×824 body centred in a 1024 canvas.
    let body = NSRect(x: 100 * s, y: 100 * s, width: 824 * s, height: 824 * s)
    let squircle = NSBezierPath(roundedRect: body, xRadius: 185 * s, yRadius: 185 * s)
    NSGradient(starting: NSColor(srgbRed: 0.22, green: 0.78, blue: 0.62, alpha: 1),
               ending: NSColor(srgbRed: 0.07, green: 0.42, blue: 0.62, alpha: 1))!
        .draw(in: squircle, angle: -90)
    let config = NSImage.SymbolConfiguration(pointSize: 400 * s, weight: .semibold)
        .applying(.init(paletteColors: [.white]))
    let eye = NSImage(systemSymbolName: "eye", accessibilityDescription: nil)!
        .withSymbolConfiguration(config)!
    let e = eye.size
    eye.draw(in: NSRect(x: (CGFloat(px) - e.width) / 2, y: (CGFloat(px) - e.height) / 2,
                        width: e.width, height: e.height))
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

let fm = FileManager.default
let iconset = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("AppIcon.iconset")
try? fm.removeItem(at: iconset)
try! fm.createDirectory(at: iconset, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    try! render(size).write(to: iconset.appendingPathComponent("icon_\(size)x\(size).png"))
    try! render(size * 2).write(to: iconset.appendingPathComponent("icon_\(size)x\(size)@2x.png"))
}
let task = Process()
task.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
task.arguments = ["-c", "icns", iconset.path, "-o", "packaging/AppIcon.icns"]
try! task.run()
task.waitUntilExit()
print(task.terminationStatus == 0 ? "wrote packaging/AppIcon.icns" : "iconutil failed")
