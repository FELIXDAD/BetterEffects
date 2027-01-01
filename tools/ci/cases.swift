case "accessory":
    let app = AXUIElementCreateApplication(pid_t(args[2])!)
    AXUIElementSetMessagingTimeout(app, 3)
    var objects = [[String:Any]]()
    var count = 0
    func walk(_ item: AXUIElement, _ depth: Int) {
        guard depth < 40, count < 2800 else { return }
        count += 1
        let role = attr(item, "AXRole") as? String ?? ""
        if role == "AXCheckBox" || role == "AXTextField" || role == "AXComboBox" || role == "AXPopUpButton" {
            let names = ["AXTitle","AXDescription","AXValue"].compactMap { attr(item,$0) as? String }
            if let r = box(item), r.width > 0, r.height > 0 {
                objects.append(["role":role, "names":names, "value":(attr(item,"AXValue") as? NSNumber)?.intValue ?? -1,
                    "enabled":(attr(item,"AXEnabled") as? NSNumber)?.boolValue ?? false,
                    "bounds":[Int(r.minX),Int(r.minY),Int(r.maxX),Int(r.maxY)]])
            }
        }
        if ["AXOutline","AXTable","AXBrowser","AXList"].contains(role) { return }
        for child in attr(item,"AXChildren") as? [AXUIElement] ?? [] { walk(child, depth + 1) }
    }
    for window in attr(app,"AXWindows") as? [AXUIElement] ?? [] { walk(window,0) }
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: objects))
case "zoom":
    let pid = pid_t(args[2])!
    let pt = CGPoint(x:Int(args[3])!, y:Int(args[4])!)
    let line = args[5] == "wheel"
    let flags: CGEventFlags = args[6] == "time" ? .maskAlternate : (line ? [] : .maskCommand)
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { exit(6) }
    CGEvent(mouseEventSource:nil, mouseType:.mouseMoved, mouseCursorPosition:pt, mouseButton:.left)?.post(tap:.cghidEventTap)
    usleep(300000)
    func scroll(_ value:Int32, _ phase:Int64, _ momentum:Int64, _ pause:useconds_t) {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid,
              let e = CGEvent(scrollWheelEvent2Source:nil, units:line ? .line : .pixel,
                              wheelCount:1, wheel1:value, wheel2:0, wheel3:0) else { exit(7) }
        e.location = pt
        e.flags = flags
        if !line {
            e.setIntegerValueField(.scrollWheelEventIsContinuous, value:1)
            e.setIntegerValueField(.scrollWheelEventScrollPhase, value:phase)
            e.setIntegerValueField(.scrollWheelEventMomentumPhase, value:momentum)
        }
        e.post(tap:.cghidEventTap)
        usleep(pause)
    }
    if line {
        for v:Int32 in [1,12,-1,-12] { scroll(v,0,0,375000) }
    } else {
        scroll(1,1,0,35000)
        for _ in 0..<18 { scroll(8,2,0,30000) }
        for _ in 0..<6 { scroll(-5,2,0,30000) }
        scroll(0,4,0,15000)
        scroll(30,0,1,50000)
        for _ in 0..<4 { scroll(35,0,2,55000) }
        scroll(0,0,3,200000)
    }
