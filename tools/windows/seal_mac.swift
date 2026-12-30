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

func rows(_ pid: pid_t) {
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(app, 4)
    var output: [[Any]] = []
    var count = 0
    func walk(_ item: AXUIElement, _ depth: Int) {
        guard depth < 40, count < 3000 else { return }
        count += 1
        let names = ["AXTitle", "AXDescription", "AXValue"].compactMap { attr(item, $0) as? String }
        if !names.isEmpty, let rect = box(item), !rect.isEmpty {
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

func typePath(_ pid: pid_t, _ text: String) {
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { exit(3) }
    // Send short bursts only while our file dialog is in front.
    var rest = text[...]
    while !rest.isEmpty {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { exit(3) }
        let piece = rest.prefix(10)
        let units = Array(piece.utf16)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)!
            event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            event.post(tap: .cghidEventTap)
            usleep(30000)
        }
        rest = rest.dropFirst(piece.count)
    }
}

func resolution() {
    let display = CGMainDisplayID()
    let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []
    let usable = modes.filter { $0.width >= 1440 && $0.height >= 900 && $0.width <= 1920 }
    if let best = usable.min(by: { $0.width < $1.width }) {
        let result = CGDisplaySetDisplayMode(display, best, nil)
        print("Mode \(best.width)x\(best.height): \(result.rawValue)")
    }
    print("Display \(CGDisplayPixelsWide(display))x\(CGDisplayPixelsHigh(display))")
}

let args = CommandLine.arguments
switch args[1] {
case "resolution": resolution()
case "rows": rows(pid_t(args[2])!)
case "type": typePath(pid_t(args[2])!, args[3])
default: exit(2)
}
