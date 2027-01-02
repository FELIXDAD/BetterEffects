"""Hosted desktop acceptance for the real Node Graph range input in BAE.

In a disposable checkout, run this script with --instrument before building
BAE. Then pass the executable, an empty output directory and docked or floating.
The driver never synthesizes DOM events. Only the user's system WebView sees
the mouse, and the pixels are read from the desktop, outside the WebView.
"""
import json
import os
from pathlib import Path
import shutil
import sys
import time

from PIL import ImageChops, ImageGrab

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "tools/windows"))
from seal_ui import Desktop, MAC, check, wait

PLUGIN = "com.example.node-graph"
SCENE = """
var c=app.project.items.addComp("Live",640,360,1,2,24);
var bg=c.layers.addSolid([0,0,1],"Background",640,360,1);
var l=c.layers.addSolid([1,0,0],"Center",564,224,1);
c.openInViewer();bg.selected=false;l.selected=true;"ready";
"""


def instrument():
    """Open the registered panel via the ordinary workbench menu action."""
    source = ROOT / "crates/bae-shell/src/shell/mod.rs"
    anchor = "self.run_panel_messages(event_loop, drawn);"
    old = source.read_text(encoding="utf-8")
    check(old.count(anchor) == 1, "panel test needs updating")
    source.write_text(old.replace(anchor, anchor + """
            static OPEN: std::sync::Once = std::sync::Once::new();
            static SWITCH: std::sync::Once = std::sync::Once::new();
            if !SWITCH.is_completed() && std::env::var_os("TEST_NEXT_TAB")
                .is_some_and(|p| std::path::Path::new(&p).is_file()) {
                SWITCH.call_once(|| {
                    let id = format!("extension.{}.node-graph",crate::cep::key_of("com.example.node-graph"));
                    let panel = bae_ui::PanelId::new(id);
                    let dock = self.workspace.dock_mut();
                    dock.focus_panel(&panel);
                    dock.cycle_tab(1);
                    self.request_redraw();
                });
            }
            if !OPEN.is_completed() && self.app.resource::<bae_ui_motion::SharedSession>()
                .is_some_and(|s| !s.lock().selected_layers.is_empty()) {
                OPEN.call_once(|| {
                    let id = format!("extension.{}.node-graph",crate::cep::key_of("com.example.node-graph"));
                    let mut params=serde_json::json!({"id":id});
                    if std::env::var("TEST_PANEL").as_deref()==Ok("floating") {
                        params["float"]=serde_json::json!([305,340]);
                    } else {
                        // Test switching between ordinary tabs, not an accordion.
                        self.workspace.dock_mut().open_near(
                            bae_ui::PanelId::new(id), &[bae_ui::PanelId::new("project")]);
                    }
                    self.pending.push(Invocation::with_params(ids::OPEN_PANEL, params));
                    self.request_redraw();
                });
            }
    """), encoding="utf-8")


def mac_mouse(action, x, y):
    """Keep the same native event source through a press, moves and release."""
    import ctypes as c
    from seal_ui import apple
    apple.ours()

    class Point(c.Structure):
        _fields_ = [("x", c.c_double), ("y", c.c_double)]

    if not hasattr(mac_mouse, "source"):
        quartz = c.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
        quartz.CGEventSourceCreate.restype = c.c_void_p
        mac_mouse.source = quartz.CGEventSourceCreate(1)
        check(mac_mouse.source, "HID source unavailable")
        mac_mouse.quartz = quartz
    q = mac_mouse.quartz
    q.CGEventCreateMouseEvent.restype = c.c_void_p
    kind = {"down": 1, "up": 2, "drag": 6, "move": 5}[action]
    ref = q.CGEventCreateMouseEvent(c.c_void_p(mac_mouse.source), kind, Point(x, y), 0)
    check(ref, "mouse event unavailable")
    event = c.c_void_p(ref)
    try:
        q.CGEventSetIntegerValueField(event, 1, c.c_int64(int(action != "move")))
        q.CGEventSetFlags(event, c.c_uint64(0))
        q.CGEventPost(0, event)
    finally:
        c.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation").CFRelease(event)


def pointer(desk, action, x, y, delay=.12):
    if MAC:
        mac_mouse(action, x, y)
    else:
        import ctypes
        from bae_window import U
        pid = ctypes.c_uint()
        U.GetWindowThreadProcessId(U.GetForegroundWindow(), ctypes.byref(pid))
        check(pid.value == desk.app.process.pid, "foreground changed")
        check(U.SetCursorPos(x, y), "mouse move failed")
        if action in ("down", "up"):
            U.mouse_event(2 if action == "down" else 4, 0, 0, 0, 0)
    time.sleep(delay)


def screenshot(out, name):
    im = ImageGrab.grab().convert("RGB")
    if name:
        im.save(out / (name + ".png"))
    return im


def track(image):
    red, green, blue = image.split()
    mask = ImageChops.subtract(ImageChops.darker(red, blue), green)
    import re
    pixels = mask.point(lambda v: 255 if v > 200 else 0).tobytes()
    bar = max(re.finditer(b"\\xff{40,}", pixels), key=lambda m: len(m.group()), default=None)
    check(bar is not None, "range marker missing")
    top, left = divmod(bar.start(), image.width)
    right = left + len(bar.group())
    if MAC:
        from seal_ui import apple
        scale = float(apple.osa('ObjC.import("AppKit"); $.NSScreen.mainScreen.backingScaleFactor'))
    else:
        scale = 1
    return (left + right) / (2 * scale), top / scale + 13, (right - left) / scale


def canvas(image):
    """Only the main canvas shows a blue border around the inverted (cyan) solid."""
    pixels = image.load()
    candidates = []
    for y in range(45, image.height - 45, 4):
        for x in range(25, image.width - 25, 4):
            r, g, b = pixels[x, y]
            if r > 40 or g < 215 or b < 215:
                continue
            for sign in (-1, 1):
                r, g, b = pixels[x, y + sign * 36]
                if b > 215 and r < 40 and g < 40 and pixels[x, y - sign * 20][1] > 215:
                    candidates.append((x, y - sign * 20))
    check(len(candidates) > 40, ("no cyan solid on blue in viewer", len(candidates)))
    return candidates


def intensity(image, points):
    pixels = image.load()
    # The sample inverts the red channel after multiplying by gain.
    return 255 - sorted(pixels[p][0] for p in points)[len(points) // 2]


def exercise(exe, out, mode):
    check(mode in ("docked", "floating"), mode)
    out.mkdir(parents=True, exist_ok=False)
    desk = Desktop(exe, out)
    os.environ.update(TEST_PANEL=mode, TEST_NEXT_TAB=str(out / "next-tab"), HOME=str(desk.home))
    settings = {"appearance.language": "en", "updates.check_automatically": False,
                "updates.install_automatically": False, "startup_repair.enable_home_screen": False,
                "previews.cache_frames_when_idle": False}
    (desk.home / "config/preferences.json").write_text(json.dumps({
        "kind": "bae-preferences", "version": 1, "data": settings}))
    plugin = desk.home / "plugins" / PLUGIN
    shutil.copytree(ROOT / "plugins/examples/node-graph", plugin)
    js = plugin / "graph.js"
    original = js.read_text(encoding="utf-8")
    check(original.count("bae.drag(") == 3, "sample changed")
    js.write_text(original.replace("bae.drag(", "observed(") +
                  "\nconst initialSteps=" + json.dumps(mode == "floating") + ";\n" +
                  Path(__file__).with_suffix(".js").read_text(encoding="utf-8"), encoding="utf-8")
    report = desk.home / "config/extensions" / (PLUGIN + ".json")

    def read():
        check(desk.app.process.poll() is None, "desktop closed")
        data = json.loads(report.read_text(encoding="utf-8")).get("drags", {}) if report.exists() else {}
        check(not data.get("error"), data)
        return data

    if MAC:
        from seal_ui import Mac
        desk.app = Mac(exe, out, desk.home)
    else:
        from bae_window import Bae
        desk.app = Bae(str(exe), str(out), home=str(desk.home))
    held = False
    try:
        wait(desk.app.endpoint, "desktop", 90)
        if not MAC:
            desk.app.front()
        check(desk.js(SCENE) == "ready", "test scene")
        wait(lambda: read().get("ready"), "effect and selected layer", 50)
        time.sleep(2)
        image = screenshot(out, "start")
        x, y, width = track(image)
        points = canvas(image)
        levels = [intensity(image, points)]
        print(mode, "track", x, y, width, "pixels", len(points), levels, flush=True)

        # On narrow docks the native thumb can take up half of the track.
        # Reserve its width so all four motions stay clear of both end stops.
        travel = width if width >= 100 else width - min(24, width / 2)

        def mouse(action, fraction=0, delay=.12):
            pointer(desk, action, round(x + travel * fraction), round(y), delay)

        mouse("move")
        mouse("down")
        held = True
        wait(lambda: read()["events"], "trusted begin", 5)
        check(read()["trusted"], "non-native input")
        # A harmless inspection can coincide with either the empty press or
        # an already visible preview. It must not consume this gesture.
        for i, fraction in enumerate((-.09, -.18, -.27, -.36)):
            if i == (0 if mode == "docked" else 1):
                check(int(desk.js("app.project.numItems;")) > 0, "project query")
                check(intensity(screenshot(out, "query"), points) == levels[-1], "lost preview")
            old = len(read()["events"])
            mouse("drag", fraction)
            wait(lambda: len(read()["events"]) > old, "update", 8)
            item = read()["events"][-1]
            print("held", i, item, flush=True)
            if not item.get("error"):
                wait(lambda: intensity(screenshot(out, None), points) < levels[-1] - 6, "live pixels", 15)
            levels.append(intensity(screenshot(out, f"held-{i}"), points))
        mouse("up", -.36)
        held = False
        wait(lambda: read()["events"][-1]["phase"] == "end", "release", 5)
        time.sleep(1)
        released = intensity(screenshot(out, "end"), points)
        data = read()
        data.update(levels=levels, released=released)
        check([item["phase"] for item in data["events"]] == ["begin"] + ["update"] * 4 + ["end"], data)
        print(data, flush=True)
        (out / "result.json").write_text(json.dumps(data, indent=2))
        check(all("error" not in item for item in data["events"]), data)
        check(all(a > b for a, b in zip(levels, levels[1:])), levels)
        check(abs(released - levels[-1]) <= 1, "release jumped")
        if MAC:
            desk.key("Ctrl+Z")
        else:
            # Keep Ctrl held until the slow software desktop has dispatched Z.
            from press_keys import VK, send
            send(VK["Ctrl"], False)
            try:
                time.sleep(.15)
                send(VK["Z"], False)
                send(VK["Z"], True)
                time.sleep(.3)
            finally:
                send(VK["Ctrl"], True)
        wait(lambda: intensity(screenshot(out, None), points) == levels[0], "single undo", 8)
        screenshot(out, "undo")
        for reason in (("escape", "tab") if mode == "docked" else ("escape",)):
            time.sleep(.8)
            start = len(read()["events"])
            mouse("move")
            mouse("down")
            held = True
            wait(lambda: len(read()["events"]) > start, "new begin", 5)
            mouse("drag", -.22)
            wait(lambda: intensity(screenshot(out, None), points) < levels[0] - 25,
                 f"live pixels before {reason}", 6)
            if reason == "escape":
                desk.key("Esc")
            else:
                (out / "next-tab").touch()
                mouse("drag", -.23)
            wait(lambda: intensity(screenshot(out, None), points) == levels[0], reason, 6)
            mouse("up", -.22)
            held = False
            time.sleep(.8)
            check(intensity(screenshot(out, reason), points) == levels[0], reason)
            print("cancelled by", reason, flush=True)
    finally:
        try:
            if held:
                mouse("up", -.36)
            screenshot(out, "last")
            if report.exists():
                print("observed", read(), flush=True)
        finally:
            desk.stop()
        log = (out / "bae.txt").read_text(encoding="utf-8", errors="replace")
        for line in log.splitlines():
            if "TRACE_DRAG" in line:
                print(line)


if __name__ == "__main__":
    check(os.getenv("GITHUB_ACTIONS") == "true" and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted",
          "A dedicated hosted desktop is required")
    if sys.argv[1:] == ["--instrument"]:
        instrument()
    else:
        exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3])
