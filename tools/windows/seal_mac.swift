// Read BAE's AX tree directly, including the children of named panel groups.
// System Events' entireContents stops at those groups on some Mac runners.
import AppKit
import ApplicationServices

func attr(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
    return value
}

func box(_ element: AXUIElement) -> CGRect? {
    guard let pos = attr(element, "AXPosition"), let size = attr(element, "AXSize"),
          CFGetTypeID(pos) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID() else { return nil }
    var point = CGPoint.zero
    var extent = CGSize.zero
    guard AXValueGetValue(pos as! AXValue, .cgPoint, &point),
          AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return nil }
    return CGRect(origin: point, size: extent)
}

func rows(_ pid: pid_t, buttons: Bool = false, picker: Bool = false) {
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(app, 4)
    var output: [[Any]] = []
    var count = 0
    func walk(_ item: AXUIElement, _ depth: Int) {
        guard depth < 40, count < 3000 else { return }
        count += 1
        let role = buttons ? (attr(item, "AXRole") as? String) : nil
        // The column browser exposes its scroller parts as AXButton children,
        // even in columns outside the viewport. Keep every other button.
        if picker && role == "AXScrollBar" { return }
        let names = ["AXTitle", "AXDescription", "AXValue"].compactMap { attr(item, $0) as? String }
        if role == "AXButton", let rect = box(item) {
            output.append([names.first(where: { !$0.isEmpty }) ?? "(button)", Int(rect.minX), Int(rect.minY),
                           Int(rect.maxX.rounded(.up)), Int(rect.maxY.rounded(.up))])
        } else if !buttons, !names.isEmpty, let rect = box(item), !rect.isEmpty {
            var seen = Set<String>()
            for name in names where !name.isEmpty && seen.insert(name).inserted {
                output.append([name, Int(rect.minX), Int(rect.minY), Int(rect.maxX), Int(rect.maxY)])
            }
        }
        for child in attr(item, "AXChildren") as? [AXUIElement] ?? [] { walk(child, depth + 1) }
    }
    for window in attr(app, "AXWindows") as? [AXUIElement] ?? [] { walk(window, 0) }
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: output))
}

func workArea(_ pid: pid_t, system: Bool) {
    guard let screen = NSScreen.screens.first else { exit(3) }
    let app = AXUIElementCreateApplication(pid)
    var bounds = screen.frame
    if !system {
        if let main = attr(app, "AXMainWindow"), CFGetTypeID(main) == AXUIElementGetTypeID(),
           let rect = box(main as! AXUIElement) {
            bounds = rect
        } else if let window = (attr(app, "AXWindows") as? [AXUIElement])?.first, let rect = box(window) {
            bounds = rect
        } else { exit(3) }
    }
    var work = screen.visibleFrame
    work.origin.y = screen.frame.height - work.maxY
    let visible = work.intersection(bounds)
    guard !visible.isNull, !visible.isEmpty else { exit(4) }
    print([Int(visible.minX.rounded(.up)), Int(visible.minY.rounded(.up)), Int(visible.maxX), Int(visible.maxY),
           Int(screen.frame.width), Int(screen.frame.height)])
}

func resolution(_ small: Bool) {
    let display = CGMainDisplayID()
    let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []
    let usable = modes.filter {
        small ? ($0.width == 1024 && $0.height == 768) : ($0.width >= 1440 && $0.height >= 900 && $0.width <= 1920)
    }
    if let best = usable.min(by: { $0.width < $1.width }) {
        let result = CGDisplaySetDisplayMode(display, best, nil)
        print("Mode \(best.width)x\(best.height): \(result.rawValue)")
    }
    print("Display \(CGDisplayPixelsWide(display))x\(CGDisplayPixelsHigh(display))")
}

let args = CommandLine.arguments
switch args[1] {
case "resolution": resolution(args.contains("small"))
case "buttons": rows(pid_t(args[2])!, buttons: true)
case "picker-buttons": rows(pid_t(args[2])!, buttons: true, picker: true)
case "wheel":
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid_t(args[2])!,
          let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                              wheel1: Int32(args[3])!, wheel2: 0, wheel3: 0) else { exit(5) }
    event.post(tap: .cghidEventTap)
case "work", "screen": workArea(pid_t(args[2])!, system: args[1] == "screen")
case "rows": rows(pid_t(args[2])!)
default: exit(2)
}
