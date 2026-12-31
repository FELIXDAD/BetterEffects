"""Check dialog buttons in desktop coordinates on unpacked release builds."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import traceback

MAC = sys.platform == "darwin"
SIZES = ((1024, 768, 100), (1920, 1080, 150))
# These paths open dialogs, not operations that change a file. Never scan
# arbitrary menu entries by clicking them.
PATHS = [
    "Composition/New Composition...", "Composition/Composition Settings...",
    "File/Project Settings...", "File/Import/Placeholder...", "File/Import/Solid...",
    "Layer/New/Solid...", "Layer/New/Camera...", "Layer/New/Light...",
    "Layer/Time/Time Stretch...", "Layer/Pre-compose...", "Layer/Auto-trace...",
    *["Layer/Transform/" + v + "..." for v in ("Anchor Point", "Position", "Scale", "Rotation", "Opacity", "Auto-Orient")],
    "View/Go to Time...", "View/View Options...", "View/Resolution/Custom...",
    "View/Simulate Output/Custom...", "View/Panel Background Color/Select Custom Background Color...",
    "Effect/Manage Effects...", "Edit/Templates/Render Settings...", "Edit/Templates/Output Module...",
    "File/Dependencies/Collect Files...", "File/Dependencies/Package Project...",
    "Window/Workspace/Save as New Workspace...", "Window/Workspace/Edit Workspaces...",
    "Edit/Keyboard Shortcuts", "BAE/Settings/Appearance..." if MAC else "Edit/Preferences/Appearance...",
]
MASKS = ["Layer/Mask/Mask " + kind + "..." for kind in ("Shape", "Feather", "Opacity", "Expansion")]
KEYS = ["Animation/Keyframe Interpolation...", "Animation/Keyframe Velocity..."]
FORMATS = ("H.264", "Animated GIF", "JPEG Sequence", "OpenEXR Sequence", "PNG Sequence", "QuickTime",
           "TIFF Sequence", "Targa Sequence", "WAV")
PICKERS = {"Save As": "Ctrl+Shift+S", "Import": "Ctrl+I", "Open Project": "Ctrl+O"}
TERMINAL = {"Cancel", "OK", "Close", "Done", "Delete", "Save", "Don't Save", "Yes", "No",
            "Open", "Un-precompose Anyway", "Collect...", "Package...", "Import"}


def verify(work, buttons, required=()):
    l, t, r, b = work
    names = {item[0] for item in buttons}
    missing = set(required) - names
    if missing:
        raise AssertionError(f"missing {sorted(missing)} in {buttons}")
    if not names.intersection(TERMINAL):
        raise AssertionError(f"no decision button in {buttons}")
    outside = [item for item in buttons if not (l <= item[1] < item[3] <= r and t <= item[2] < item[4] <= b)]
    if outside:
        raise AssertionError(f"outside work area {work}: {outside}")


def ax(walk, action):
    return json.loads(subprocess.check_output([os.environ["SEAL_AX"], action, str(walk.app.process.pid)], timeout=15))


def area(walk, system=False):
    if MAC:
        left, top, right, bottom, width, height = ax(walk, "screen" if system else "work")
        return (left, top, right, bottom), (width, height, 100)
    from bae_window import U
    work, client, pt = W.RECT(), W.RECT(), W.POINT()
    hwnd = W.HWND(walk.app.window)
    if not (U.SystemParametersInfoW(0x30, 0, C.byref(work), 0)
            and U.GetClientRect(hwnd, C.byref(client)) and U.ClientToScreen(hwnd, C.byref(pt))):
        raise OSError("no work area or client rectangle")
    rect = max(work.left, pt.x), max(work.top, pt.y), min(work.right, pt.x+client.right), min(work.bottom, pt.y+client.bottom)
    if system:
        rect = work.left, work.top, work.right, work.bottom
    return rect, (U.GetSystemMetrics(0), U.GetSystemMetrics(1), round(U.GetDpiForWindow(hwnd)*100/96))


def buttons(walk, system=False):
    if MAC:
        return {tuple(row) for row in ax(walk, "buttons")}
    a = walk.d.panels
    handle = walk.app.dialog() if system else a.window
    if not handle:
        return set()
    root = a.a.ElementFromHandle(handle)
    found = root.FindAllBuildCache(4, a.a.CreateTrueCondition(), a.request)
    result = set()
    for i in range(found.Length):
        element = found.GetElement(i)
        if element.CachedControlType != 50000:
            continue
        r = element.CachedBoundingRectangle
        # Common item dialogs also expose unrendered Shell toolbar buttons.
        if system and r.right == r.left and r.top == r.bottom and element.CachedName not in TERMINAL:
            continue
        result.add((element.CachedName or "(button)", r.left, r.top, r.right, r.bottom))
    return result


def click_menu(walk, title):
    from seal_menus import Native, canonical, center, poll, require
    path = title.split("/")
    if MAC:
        from seal_ui import apple
        apple.ours()
        # AX may include either kind of ellipsis. Use exact names after stripping it.
        script = """const proc = Application('System Events').processes.whose({unixId: PID})[0];
        let menu = proc.menuBars[0].menuBarItems.byName(NAMES[0]);
        for (const name of NAMES.slice(1)) {
          const items = menu.menus[0].menuItems();
          const found = items.filter(e => (e.name()||'').replace(/(…|\\.\\.\\.)$/, '') === name);
          if (found.length !== 1 || !found[0].enabled()) throw Error('unavailable ' + name);
          menu = found[0];
        }
        menu.click(); 'sent'"""
        script = script.replace("PID", str(walk.app.process.pid)).replace("NAMES", json.dumps([canonical(x) for x in path]))
        require(apple.osa(script) == "sent", title)
        return
    probe = Native(walk, None)
    menu = probe.u.GetMenu(probe.win)
    for i, part in enumerate(path):
        labels = probe.rows(menu)
        matches = [r for r in labels if canonical(r.title) == canonical(part)]
        require(len(matches) == 1, f"{part} not unique in {[r.title for r in labels]}")
        row = matches[0]
        require(row.enabled, f"disabled {part} in {title}")
        point = probe.point(menu, row) if i else center(probe.rect(menu, row, probe.win))
        if i == 0:
            probe.d.hand.click(point)
        else:
            probe.d.hand.put(*point)
            time.sleep(.15)
            if i == len(path)-1:
                require(not row.child and poll(lambda: probe.u.GetMenuState(menu, row.index, 0x400) & 0x80),
                        f"not highlighted {part}")
                probe.d.hand.click(point)
                return
        menu = row.child
        require(menu and poll(lambda: menu in probe.popups()), f"failed to expand {part}")


def capture(path):
    if MAC:
        subprocess.run(["screencapture", "-x", path], timeout=15, check=True)
    else:
        from PIL import ImageGrab
        ImageGrab.grab().save(path)


class Survey:
    def __init__(self, walk, rect):
        self.walk, self.work, self.seq = walk, rect, 0

    def check(self, title, action=None, prepare=None, required=()):
        from seal_ui import wait
        self.seq += 1
        w = self.walk
        prefix = f"{self.seq:02}"
        line = {"name": title, "work": self.work, "prefix": prefix, "ok": False}
        before = w.out / (prefix + "-before.png")
        after = w.out / (prefix + "-after.png")
        system = title in PICKERS
        try:
            if prepare:
                prepare()
            time.sleep(.45)
            if system:
                line["work"] = area(w, True)[0]
            baseline = buttons(w, system)
            capture(before)
            if action:
                action()
            else:
                click_menu(w, title)
            time.sleep(.75)

            def read():
                found = sorted(buttons(w, system) - baseline)
                line["buttons"] = found
                return any(b[0] in TERMINAL for b in found)

            wait(read, title + " decision row", 6)
            time.sleep(.45)
            read()
            verify(line["work"], line["buttons"], required)
            line["ok"] = True
        except Exception as error:
            traceback.print_exc()
            line["error"] = f"{type(error).__name__} {error}"
        for path in (before, after):
            try:
                if path == after:
                    capture(after)
                if not path.is_file() or path.stat().st_size < 1000:
                    raise ValueError(f"missing screenshot {path.name}")
            except Exception as error:
                line["ok"] = False
                line["error"] = f"{line.get('error', '')} {error}"
        print(line, flush=True)
        with (w.out / "dialogs.jsonl").open("a", encoding="utf-8") as file:
            file.write(json.dumps(line, ensure_ascii=False)+"\n")
        try:
            for _ in range(3 if not line["ok"] or title.startswith("Format Options") else 1):
                w.key("Esc")
            time.sleep(.6)
        except Exception:
            traceback.print_exc()

    def visit(self):
        w = self.walk

        def layer():
            w.tap(r"Layer \d+ .*Red”$")

        pair = ("OK", "Cancel")
        self.check("Solid Settings", lambda: w.key("Ctrl+Shift+Y"), layer, pair)
        for title in PATHS:
            self.check(title, prepare=layer)

        def key():
            layer()
            if not w.find("Position · Keyframe"):
                w.key("U")
            w.tap("Position · Keyframe", -1)
        for title in KEYS:
            self.check(title, prepare=key)

        def mask():
            layer()
            if not w.find("Mask 1.* · Select$"):
                w.key("M")
            w.tap("Mask 1.* · Select$", -1)
        for title in MASKS:
            self.check(title, prepare=mask)

        def orientation():
            w.js('app.project.activeItem.layer("Red").threeDLayer=true;1;')
            layer()
        self.check("Layer/Transform/Orientation...", prepare=orientation)

        def nested():
            w.js('var c=app.project.activeItem;var s=app.project.items.addComp("Nested",640,360,1,2,25);'
                 's.layers.addSolid([0,1,0],"A",90,80,1);var n=c.layers.add(s);'
                 'n.opacity.setValue(60);c.openInViewer();n.selected=true;1;')
            w.tap("Layer 1 .*Nested")
        self.check("Layer/Un-precompose", prepare=nested, required=("Un-precompose Anyway", "Cancel"))
        self.check("Delete Items", lambda: w.key("Delete"), lambda: w.tap("^Nested$"), ("Delete", "Cancel"))

        def footage():
            from PIL import Image
            path = w.out / "Pulse.webp"
            if not path.exists():
                red, blue = [Image.new("RGB", (96, 64), colour) for colour in ("red", "blue")]
                red.save(path, save_all=True, append_images=[blue], duration=[200, 400], lossless=True, loop=0)
            if not w.find(r"^Pulse(\.webp)?$"):
                w.js('var c=app.project.activeItem;var f=app.project.importFile(new ImportOptions(new File('
                     + json.dumps(path.as_posix()) + ')));c.layers.add(f);c.openInViewer();1;')
            w.tap(r"^Pulse(\.webp)?$")
        self.check("File/Interpret Footage/Main...", prepare=footage)
        self.check("Layer/Scene Edit Detection...", prepare=lambda: w.tap(r"Layer \d+ .*Pulse"))
        self.check("File/New Comp from Selection...", prepare=lambda: (footage(), w.key("Ctrl+A")))
        self.check("Animation/Keyframe Assistant/Sequence Layers...", prepare=lambda: (layer(), w.key("Ctrl+A")))

        def queue():
            if not w.find(" · Output Module$"):
                layer()
                click_menu(w, "Composition/Add to Render Queue")

        self.check("Render Settings", lambda: w.tap(" · Render Settings$"), queue, pair)
        self.check("Output Module", lambda: w.tap(" · Output Module$"), queue, pair)

        def output(fmt):
            import re
            queue()
            w.tap(" · Output Module$")
            if not w.find("^" + re.escape(fmt) + "$"):
                w.tap(r"^(H\.264|PNG Sequence)$")
                w.tap("^" + re.escape(fmt) + "$")

        self.check("Output Module / GIF", lambda: output("Animated GIF"), required=pair)
        for fmt in FORMATS:
            self.check("Format Options / " + fmt,
                       lambda: w.tap("^Format Options", -1 if fmt == "WAV" else 0),
                       lambda: output(fmt), pair)

        # Get a clean project before Open so that it cannot trigger Save Changes.
        for title, chord in PICKERS.items():
            prepare = (lambda: w.save_as(w.out / "Final.bae")) if title == "Open Project" else None
            self.check(title, lambda: w.key(chord), prepare, ("Cancel",))


def inventory():
    return ["Solid Settings", *PATHS, *KEYS, *MASKS, "Layer/Transform/Orientation...",
            "Layer/Un-precompose", "Delete Items", "File/Interpret Footage/Main...",
            "Layer/Scene Edit Detection...", "File/New Comp from Selection...",
            "Animation/Keyframe Assistant/Sequence Layers...",
            "Render Settings", "Output Module", "Output Module / GIF",
            *("Format Options / " + fmt for fmt in FORMATS), *PICKERS]


def child(args):
    from seal_cases import Walk
    size = SIZES[args.display]
    if not MAC:
        from change_scale import scale
        from seal_014 import resolution
        resolution(*size[:2])
        time.sleep(1)
        if scale() != size[2]:
            scale(size[2])
        time.sleep(2)
    walk = Walk(args.exe, args.out)
    try:
        walk.scene('l.position.setValueAtTime(0,[100,80]);l.position.setValueAtTime(1,[420,200]);'
                   'l.property("ADBE Mask Parade").addProperty("ADBE Mask Atom");l.selected=true;')
        walk.save_as(args.out / "Dialogs.bae")
        rect, actual = area(walk)
        if size != actual:
            raise RuntimeError(f"expected display {size}, got {actual}")
        print("Desktop", actual, "work area", rect, flush=True)
        Survey(walk, rect).visit()
    finally:
        walk.stop()


def report(root):
    lines = ["# 对话框按钮位置", "", "|屏幕|入口|工作区|按钮数|结果|图|", "|---|---|---|---:|---|---|"]
    bad = False
    for display in SIZES[:1] if MAC else SIZES:
        folder = root / ("%dx%d-%d" % display)
        log = folder / "dialogs.jsonl"
        events = [json.loads(row) for row in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []
        if [row["name"] for row in events] != inventory():
            lines.append(f"|{folder.name}|未完成|||失败|[日志]({folder.name}/walk.log)|")
            bad = True
        for row in events:
            base = f"{folder.name}/{row['prefix']}"
            result = "通过" if row["ok"] else "失败 " + str(row.get("error", "")).replace("|", "/").replace("\n", " ")
            bad |= not row["ok"]
            lines.append(f"|{folder.name}|{row['name']}|{row['work']}|{len(row.get('buttons', []))}|"
                         f"{result}|[前]({base}-before.png) [后]({base}-after.png)|")
    lines.extend(["", "未覆盖的入口", "",
                  "- 依赖特定输入或错误的解码器、分层 Photoshop、未知透明通道、AE 导入报告、缺失字体、缺失样式与文件替换。",
                  "- 音频分析和选项、效果滑块、渐变、绘制、参考线、木偶录制、图层工具及第三方窗口。",
                  "- Mac 只有 1024×768。150% 使用 Windows 实际显示缩放。"])
    (root / "dialogs.md").write_text("\n".join(lines)+"\n", encoding="utf-8")
    print("\n".join(lines))
    return int(bad)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--display", type=int)
    args = parser.parse_args()
    args.out = args.out.resolve()
    if os.getenv("GITHUB_ACTIONS") != "true" or sys.platform not in ("win32", "darwin"):
        parser.error("Use a disposable CI desktop")
    if args.display is not None:
        return child(args)
    start = time.monotonic()
    failed = False
    if not MAC:
        from bae_window import U
        from change_scale import scale
        from seal_014 import resolution
        original = (U.GetSystemMetrics(0), U.GetSystemMetrics(1), scale())
    try:
        for index, display in enumerate(SIZES[:1] if MAC else SIZES):
            dest = args.out / ("%dx%d-%d" % display)
            dest.mkdir(parents=True)
            with (dest / "walk.log").open("w", encoding="utf-8") as log:
                process = subprocess.Popen([sys.executable, "-u", __file__, args.exe, dest, "--display", str(index)],
                                           stdout=log, stderr=subprocess.STDOUT, start_new_session=MAC)
                try:
                    failed |= process.wait(timeout=min(990, max(1, start+2040-time.monotonic()))) != 0
                except subprocess.TimeoutExpired:
                    if MAC:
                        import signal
                        os.killpg(process.pid, signal.SIGKILL)
                    else:
                        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], timeout=15)
                    failed = True
    finally:
        if not MAC:
            if scale() != original[2]:
                scale(original[2])
            resolution(*original[:2])
    return report(args.out) or int(failed)


if __name__ == "__main__":
    sys.exit(main())
