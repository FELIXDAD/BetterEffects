import AppKit
let _ = NSApplication.shared
for name in ["inkscape", "illustrator", "figma"] {
    let path=URL(fileURLWithPath:"native/\(name).svg")
    guard let im=NSImage(contentsOf:path) else { fatalError("Cannot open \(name)") }
    let bitmap=NSBitmapImageRep(bitmapDataPlanes:nil,pixelsWide:240,pixelsHigh:160,bitsPerSample:8,samplesPerPixel:4,hasAlpha:true,isPlanar:false,colorSpaceName:.deviceRGB,bytesPerRow:0,bitsPerPixel:0)!
    let ctx=NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current=ctx
    im.draw(in: NSRect(x:0,y:0,width:240,height:160),from: .zero,operation:.copy,fraction:1)
    ctx.flushGraphics()
    NSGraphicsContext.restoreGraphicsState()
    try bitmap.representation(using:.png,properties:[:])!.write(to:URL(fileURLWithPath:"evidence/svg/\(name).mac.png"))
    print(name,im.size)
}
