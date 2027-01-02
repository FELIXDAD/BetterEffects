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
        return cached_buttons(walk, system)
    from comtypes import COMError
    try:
        return cached_buttons(walk, system)
    except COMError as err:
        if err.hresult != -2147220991:
            raise
        print("Read the refreshed accessibility tree", err, flush=True)
        time.sleep(.45)
        return cached_buttons(walk, system)


def cached_buttons(walk, system=False):
    if MAC:
        return {tuple(row) for row in ax(walk, "picker-buttons" if system else "buttons")}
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
        if point is None:
            from press_keys import press
            require(probe.u.GetMenuState(menu,row.index,0x400) & 0x80, f"wrong key target {part}")
            if i == len(path)-1:
                require(not row.child, f"unexpected submenu {part}")
                press("Enter")
                return
            require(row.child, f"missing submenu {part}")
            press("Right")
        elif i == 0:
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


def wheel(walk, work, down):
    # Aim at the body, away from the dropdown and the fixed footer.
    left, top, right, bottom = work
    x, y = (left + right) // 2, (top + bottom) // 2
    if MAC:
        from seal_ui import apple
        apple.ours()
        apple.osa(apple.EVENTS + f"mouse(5,{x},{y});delay(.18);")
        subprocess.run([os.environ["SEAL_AX"], "wheel", str(walk.app.process.pid),
                        "-180" if down else "180"], check=True, timeout=5)
    else:
        walk.d.hand.wheel((x, y), -4 if down else 4)
    time.sleep(.8)


def reveal_formats(work, read, scroll, evidence):
    """Require both rows in the scrollable body, above the fixed decision row."""
    initial = None
    for attempt in range(4):
        found = sorted(read())
        options = sorted((b for b in found if b[0].startswith("Format Options")), key=lambda b: b[2])
        fixed = [b for b in found if b not in options]
        verify(work, fixed, ("OK", "Cancel"))
        footer = [b for b in fixed if b[0] in ("OK", "Cancel")]
        if initial is None:
            initial = footer
        if initial != footer:
            raise AssertionError(f"footer moved during scroll: {initial} -> {footer}")
        # dialog::button_row reserves a 6-point gap before the 24-point buttons.
        limit = min(b[2] - round((b[4] - b[2]) / 4) for b in footer)
        if len(options) == 2 and options[0][4] <= options[1][2] and options[1][4] <= limit:
            verify(work, found, ("OK", "Cancel"))
            return found, options[1]
        if not attempt:
            evidence(found)
        if attempt < 3:
            scroll()
    raise AssertionError(f"cannot reveal both Format Options above y={limit} in {work}: {found}")


def survey_visible(w, line, read, workspace=False):
    """Match repeated labels by ordinal and save the complete rectangle at each stop."""
    work = line["work"]
    def collect():
        names = {}
        result = {}
        for button in sorted(read(), key=lambda b: (b[0], b[2], b[1])):
            label = button[0]
            names[label] = names.get(label, 0) + 1
            result[(label, names[label])] = button
        return result

    first = collect()
    fixed = {k:v for k,v in first.items() if k[0] in ("OK","Cancel","Close Window","Delete")}
    verify(work, list(fixed.values()), ("OK","Cancel","Close Window"))
    done = dict(fixed)
    def anchored(label):
        return fixed[(label,1)]
    height = anchored("OK")[4] - anchored("OK")[2]
    top = anchored("Close Window")[4] + round(height*(.60 if workspace else .68))
    bottom = (top+round(377*height/24) if workspace else anchored("OK")[2]-round(height/4))
    if workspace:
        # The list starts one group heading before the first workspace.
        top = first[("Default",1)][2] - round(33*height/24)
        bottom = top+round(377*height/24)
        if bottom > anchored("OK")[2]:
            raise AssertionError((top,bottom,fixed))
        if not {"Agent","Undocked Panels","Default"} <= {k[0] for k in first}:
            raise AssertionError(first)
    else:
        if not {"Main Options","Color"} <= {k[0] for k in first}:
            raise AssertionError(first)
        options = [k for k in first if k[0].startswith("Format Options")]
        if len(options) != 2:
            raise AssertionError(first)
    line["clip"] = [top,bottom]
    line["views"] = []
    line["before_scroll"] = list(first.values())
    capture(w.out / (line["prefix"] + "-unscrolled.png"))
    for i in range(12):
        current = collect() if i else first
        if current.keys()!=first.keys() or any(current[k] != rect for k,rect in fixed.items()):
            raise AssertionError(f"button set or footer moved {current}, {first}")
        visible = {k:v for k,v in current.items() if k not in fixed and top<=v[2]<v[4]<=bottom}
        verify(work, list(fixed.values())+list(visible.values()), ("OK","Cancel"))
        done.update(visible)
        pic = f"{line['prefix']}-view-{i:02}.png"
        capture(w.out / pic)
        line["views"].append(dict(shot=pic, visible=list(visible.values()), fixed=list(fixed.values())))
        if done.keys() == first.keys() and (workspace or all(k in visible for k in options)):
            verify(work, list(done.values()), ("OK","Cancel"))
            return sorted(done.values()), None if workspace else visible[options[-1]]
        if i < 11:
            w.d.hand.wheel(((work[0]+work[2])//2, (top+bottom)//2), -1)
            time.sleep(.65)
    raise AssertionError(f"unseen button or clipped format row {first.keys()-done.keys()}, {current}")


class Survey:
    def __init__(self, walk, rect):
        self.walk, self.work, self.seq = walk, rect, 0
        self.scrolled = False

    def check(self, title, action=None, prepare=None, required=(), *, audio=False):
        from seal_ui import wait
        self.seq += 1
        w = self.walk
        prefix = f"{self.seq:02}"
        line = {"name": title, "work": self.work, "prefix": prefix, "ok": False}
        before = w.out / (prefix + "-before.png")
        after = w.out / (prefix + "-after.png")
        system = title in PICKERS

        def reveal(read):
            if MAC:
                def evidence(found):
                    self.scrolled = True
                    line["before_scroll"] = found
                    capture(w.out / (prefix + "-unscrolled.png"))
                return reveal_formats(self.work, read, lambda: wheel(w, self.work, True), evidence)
            self.scrolled = True
            return survey_visible(w, line, read)

        try:
            previous = prepare() if prepare else None
            time.sleep(.45)
            if system:
                line["work"] = area(w, True)[0]
            if audio:
                # Scroll before subtracting the parent dialog's controls. The
                # video and audio actions have the same accessible name.
                line["parent_buttons"], target = reveal(lambda: buttons(w) - previous)
            baseline = buttons(w, system)
            capture(before)
            if audio:
                _, x0, y0, x1, y1 = target
                w.click(((x0 + x1) // 2, (y0 + y1) // 2))
            elif action:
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
            if title in ("Output Module", "Output Module / GIF"):
                line["buttons"], _ = reveal(lambda: buttons(w) - baseline)
            if not MAC and title.endswith("/Edit Workspaces..."):
                line["buttons"], _ = survey_visible(w, line, lambda: buttons(w) - baseline, True)
            verify(line["work"], line["buttons"], required)
            if title in ("Output Module", "Output Module / GIF"):
                name = "OK" if title == "Output Module" else "Cancel"
                _, x0, y0, x1, y1 = next(b for b in line["buttons"] if b[0] == name)
                capture(w.out / (prefix + "-visible.png"))
                w.click(((x0 + x1) // 2, (y0 + y1) // 2))
                wait(lambda: not any(b[0] in ("OK", "Cancel") for b in buttons(w) - baseline),
                     name + " closes Output Module", 6)
                line["clicked"] = name
            line["ok"] = True
        except Exception as error:
            traceback.print_exc()
            line["error"] = f"{type(error).__name__} {error}"
        pictures = [before, after]
        if "before_scroll" in line:
            pictures.append(w.out / (prefix + "-unscrolled.png"))
        if "clicked" in line:
            pictures.append(w.out / (prefix + "-visible.png"))
        for path in pictures:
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
        if "clicked" in line:
            return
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
            w.tap(r"^Layer 1 .*Nested”$")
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
        def pulse_layer():
            if not w.find(r"Layer \d+ .*Pulse" if MAC else r"^Layer \d+ .*Pulse.*?”$"):
                footage()
            w.tap(r"Layer \d+ .*Pulse" if MAC else r"^Layer \d+ .*Pulse.*?”$")
        self.check("Layer/Scene Edit Detection...", prepare=pulse_layer)
        self.check("File/New Comp from Selection...", prepare=lambda: (footage(), w.key("Ctrl+A")))
        self.check("Animation/Keyframe Assistant/Sequence Layers...", prepare=lambda: (layer(), w.key("Ctrl+A")))

        raised = False
        def queue():
            nonlocal raised
            if not w.find(" · Output Module$"):
                layer()
                click_menu(w, "Composition/Add to Render Queue")
            if MAC and not raised:
                from seal_ui import mid
                time.sleep(.8)
                x, y = mid(w.box("Resize Panels · Project / Render Queue"))
                w.drag((x, y), (x, y - 144))
                raised = True
                capture(w.out / "expanded-queue.png")

        self.check("Render Settings", lambda: w.tap(" · Render Settings$"), queue, pair)
        self.check("Output Module", lambda: w.tap(" · Output Module$"), queue, pair)

        def output(fmt):
            queue()
            previous = buttons(w) if fmt == "WAV" else None
            w.tap(" · Output Module$")
            # A previously scrolled form may retain its offset when reopened.
            if self.scrolled:
                w.box("^OK$")
                wheel(w, self.work, False)
                self.scrolled = False
            if fmt:
                select(fmt)
            return previous

        def select(fmt):
            import re
            if not w.find("^" + re.escape(fmt) + "$"):
                w.tap(r"^(H\.264|PNG Sequence)$")
                w.tap("^" + re.escape(fmt) + "$")

        self.check("Output Module / GIF", lambda: output("Animated GIF"), required=pair)
        for fmt in FORMATS:
            title = "Format Options / " + fmt
            if fmt == "TIFF Sequence":
                # Selecting TIFF immediately opens TIFF Options. Take the
                # baseline while the parent is still on its original format.
                self.check(title, lambda: select(fmt), lambda: output(None), pair)
            elif fmt == "WAV":
                self.check(title, prepare=lambda: output(fmt), required=pair, audio=True)
            else:
                self.check(title, lambda: w.tap("^Format Options"), lambda: output(fmt), pair)

        # Get a clean project before Open so that it cannot trigger Save Changes.
        for title, chord in PICKERS.items():
            prepare = (lambda: w.save_as(w.out / "Final.bae")) if title == "Open Project" else None
            needed = ("Cancel", "Save" if title == "Save As" else "Open") if MAC else ("Cancel",)
            self.check(title, lambda: w.key(chord), prepare, needed)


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
            links = [f"[前]({base}-before.png)", f"[后]({base}-after.png)"]
            if "before_scroll" in row:
                links.insert(0 if "parent_buttons" in row else 1, f"[滚前]({base}-unscrolled.png)")
            if "clicked" in row:
                links.insert(-1, f"[实点 {row['clicked']}]({base}-visible.png)")
            lines.append(f"|{folder.name}|{row['name']}|{row['work']}|{len(row.get('buttons', []))}|"
                         f"{result}|{' '.join(links)}|")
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
