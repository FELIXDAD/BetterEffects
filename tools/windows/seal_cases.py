"""Release checks. Script calls create fixtures or read results. User actions use desktop input."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import time

from PIL import Image, ImageGrab, ImageStat

from seal_ui import Desktop, MAC, check, mid, wait
import seal_timeline
if not MAC:
    from bae_window import U, W
    from press_keys import Panels

CURRENT = "var c=app.project.activeItem;"
LAYER = CURRENT + 'var l=c.layer("Red");'


class Walk(Desktop):
    def icons(self):
        self.scene('var f=app.project.items.addFolder("Rushes");'
                   'app.project.items.addComp("Tile",80,80,1,1,25).parentFolder=f;')
        if MAC:
            # At 1024 points the view switch and the slider are outside the narrow project pane.
            grips = self.find("^Resize Panels · Project / Composition")
            if grips and mid(grips[0])[0] < 258:
                start = mid(grips[0])
                self.drag(start, (318, start[1]))
        self.box("^Rushes$")
        self.before()
        self.tap("^Icon View$")
        slider = self.box("^Icon Size$")
        self.shot("grid")
        tile = self.box("^Rushes$")
        if MAC:
            self.open_tile(mid(tile))
        else:
            self.d.hand.click(mid(tile), times=2)
        self.box("^Tile$")
        self.shot("selected")
        self.tap("^List View$")
        self.box("^Icon View$")
        check(not self.find("^Icon Size$"), "the grid slider remained in list mode")
        return f"slider {slider}, folder tile {tile}, list view restored"

    def expand(self):
        self.open()
        self.js('var child=app.project.items.addComp("Nested",640,360,1,2,25);'
                'child.layers.addSolid([1,0,0],"A",120,120,1);child.layers.addSolid([0,1,0],"B",90,90,1);'
                'var c=app.project.items.addComp("Outer",640,360,1,2,25);'
                'var l=c.layers.add(child);l.opacity.setValue(60);c.openInViewer();l.selected=true;1;')
        self.tap("Layer 1 .*Nested")
        self.before()
        self.menu("Layer", "Un-precompose")
        self.box("Un-precompose Anyway")
        self.shot("warning")
        self.key("Esc")
        check(self.js(CURRENT + "c.numLayers;") == 1, "cancel changed the layer count")
        self.tap("Layer 1 .*Nested")
        self.menu("Layer", "Un-precompose")
        self.tap("^Un-precompose Anyway$")
        read = CURRENT + 'var names=[];for(var i=1;i<=c.numLayers;i++)names.push(c.layer(i).name);names.join("|");'
        names = self.js(read)
        check({"A", "B"} <= set(names.split("|")), f"layers after confirmation: {names}")
        self.shot("expanded")
        self.key("Ctrl+Z")
        restored = self.js(read)
        check(restored == "Nested", f"after undo: {restored}")
        self.js(CURRENT + 'var l=c.layer(1);l.opacity.setValue(100);l.selected=true;1;')
        self.tap("Layer 1 .*Nested")
        self.menu("Layer", "Un-precompose")
        plain = self.js(read)
        check({"A", "B"} <= set(plain.split("|")), f"plain expansion: {plain}")
        return f"warning, cancel, confirm {names}, undo {restored}, plain {plain}"

    def svg(self):
        self.scene('app.project.items.addFolder("Target");')
        directory = self.out / "drop"
        directory.mkdir()
        (directory / "Mountain.svg").write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160" viewBox="0 0 240 160">'
            '<rect x="4" y="6" width="222" height="150" fill="#204666"/>'
            '<circle cx="80" cy="68" r="32" fill="#ffc650"/></svg>')
        target = mid(self.box("^Target$"))
        if MAC:
            self.finder_drag(directory / "Mountain.svg", target)
        else:
            subprocess.Popen(["explorer.exe", str(directory)])
            h = wait(lambda: U.FindWindowW("CabinetWClass", None), "Explorer")
            try:
                U.MoveWindow(h, 1080, 100, 800, 450, True)
                U.SetWindowPos(h, -1, 0, 0, 0, 0, 3)
                file = wait(lambda: [r for n, *r in Panels(h).read() if n.startswith("Mountain")], "Mountain.svg")[-1]
                self.before()
                self.d.hand.go(mid(file))
                self.d.hand.press()
                try:
                    self.d.hand.go((920, 540), 12)
                    self.d.hand.go(target, 16)
                    self.shot("drag")
                finally:
                    self.d.hand.release()
            finally:
                U.PostMessageW(h, 0x10, 0, 0)
        read = ('var info="";for(var i=1;i<=app.project.numItems;i++){var a=app.project.item(i);'
                'if(a instanceof CompItem && /^Mountain/.test(a.name)){var shapes=0;'
                'for(var j=1;j<=a.numLayers;j++)if(a.layer(j) instanceof ShapeLayer)shapes++;'
                'info=a.width+"x"+a.height+" shapes="+shapes;}}info;')
        actual = wait(lambda: self.js(read), "imported Mountain composition", 38)
        check(actual.startswith("240x160 shapes=") and not actual.endswith("=0"), actual)
        return actual

    def gif(self):
        self.open()
        self.js('var c=app.project.items.addComp("Motion",160,96,1,1,10);'
                'var l=c.layers.addSolid([1,0,0],"Box",32,30,1);'
                'l.position.setValueAtTime(0,[20,48]);l.position.setValueAtTime(1,[130,48]);c.openInViewer();1;')
        target = self.out / "motion.gif"
        self.before()
        if MAC:
            # Cmd+M minimizes the frontmost window in macOS.
            self.menu("Composition", "Add to Render Queue")
        else:
            self.key("Ctrl+M")
        self.tap(" · Output Module$")
        self.tap(r"^(H\.264|PNG Sequence)$")
        self.tap("^Animated GIF$")
        self.shot("format")
        if MAC:
            # At 1024 x 768 the Dock can obscure the bottom edge.
            self.key("Enter")
            wait(lambda: not self.find("^OK$"), "closed output module")
        else:
            self.tap("^OK$", -1)
        self.tap(" · Output To$")
        self.choose(target)
        self.shot("queued")
        # The column header at the left has the same accessible name.
        buttons = wait(lambda: self.find("^Render$"), "render action")
        action = max(buttons, key=lambda r: r[0])
        print("Render candidates", buttons, "chosen", action, flush=True)
        check(action[0] > self.screen_width() * .45, f"only the Render header is visible: {buttons}")
        self.click(mid(action))
        self.shot("render")

        def frames():
            from io import BytesIO
            try:
                # The writer makes the file visible before the last image block.
                # Decode a fixed snapshot only after the GIF trailer is present.
                data = target.read_bytes()
                if not data.endswith(b";"):
                    return None
                with Image.open(BytesIO(data)) as im:
                    count = im.n_frames
                    if count < 10:
                        return None
                    first = im.convert("RGB").getpixel((20, 48))
                    im.seek(count - 1)
                    last = im.convert("RGB").getpixel((20, 48))
                    return im.format, im.size, count, first, last
            except (OSError, EOFError, ValueError, IndexError):
                return None
        try:
            actual = wait(frames, "decodable GIF", 75)
        except TimeoutError as error:
            seen = [(p.name, p.stat().st_size) for p in self.out.glob("motion*")]
            queue = [name for name, *_ in self.rows() if name in ("Queued", "Done", "Failed", "Rendering")]
            raise AssertionError(f"GIF not decoded. Files {seen}, queue {queue}, clicked {action}") from error
        check(actual[:3] == ("GIF", (160, 96), 10) and actual[3][0] > actual[4][0] + 100, actual)
        return str(actual)

    def webp(self):
        self.open()
        file = self.out / "Pulse.webp"
        red, blue = [Image.new("RGB", (96, 64), color) for color in ("red", "blue")]
        red.save(file, save_all=True, append_images=[blue], duration=[200, 400], lossless=True, loop=0)
        self.before()
        self.key("Ctrl+I")
        self.choose(file)
        wait(lambda: self.js("app.project.numItems;") > 0, "WebP item", 35)
        value = self.js('var a=app.project.item(1);[a.name,a.width,a.height,a.duration.toFixed(2),a.mainSource.isStill].join(",");')
        check(value in ("Pulse,96,64,0.60,false", "Pulse.webp,96,64,0.60,false"), f"imported WebP: {value}")
        return value

    def quick(self):
        self.scene("l.selected=true;")
        self.before()
        seen = []
        outside = mid(self.box("Layer 1 .*Red"))
        def show():
            if MAC:
                from seal_ui import apple
                apple.ours()
                apple.osa(apple.EVENTS + "mouse(5,670,400);")
            else:
                self.d.hand.go((945, 490))
            self.key("Ctrl+Enter")
            return self.box("^Quick Search$")
        for turn in range(1, 4):
            for target in ("badge", "input", "Keep Frame in Gallery", "Save Picture...", "Settings", "Frame Gallery"):
                print("Quick Search", turn, target, flush=True)
                self.click(outside)
                show()
                self.click(outside)
                wait(lambda: not self.find("^Quick Search$"), "closed by outside click")
                field = show()
                if target == "badge":
                    settings = self.box("^Settings$", -1)
                    x, y = mid(settings)
                    self.click((x + 43, y))
                    self.box("^Quick Search$")
                elif target == "input":
                    self.click(mid(field))
                    for letter in "GAU":
                        self.key(letter)
                    self.box("^Gaussian Blur$")
                else:
                    self.tap("^" + target.replace(".", r"\.") + "$")
                    if target == "Keep Frame in Gallery":
                        def captured():
                            shots = [file for file in self.home.rglob("*Seal_*.png") if file.parent.name == "frames"]
                            if len(shots) == turn:
                                try:
                                    with Image.open(max(shots, key=lambda p: p.stat().st_mtime_ns)) as image:
                                        image.load()
                                        return image.size == (640, 360)
                                except OSError:
                                    return False
                        wait(captured, f"gallery frame {turn} at 640x360", 30)
                    elif target == "Save Picture...":
                        self.box(r"^Save to PNG(?:\s|$)")
                    elif target == "Settings":
                        self.box("Number Key|Shortcuts:")
                    else:
                        self.box("Seal_20")
                        names = {name for name, *_ in self.rows() if "Seal_20" in name}
                        check(len(names) == turn, f"gallery expected {turn}, saw {names}")
                seen.append(target)
                self.shot(f"round-{turn}-{len(seen)}")
                self.key("Esc")
                self.click(outside)
                wait(lambda: not self.find("^Quick Search$"), "dismissal")
        return f"{len(seen)}/18, three rounds and three gallery entries"

    def plain_mouse(self):
        from seal_ui import apple
        apple.ours()
        print("Current modifier flags", apple.osa('ObjC.import("CoreGraphics"); $.CGEventSourceFlagsState(0)'), flush=True)
        return """
        ObjC.import("CoreGraphics");
        function mouse(kind, x, y) {
            const e = $.CGEventCreateMouseEvent(null, kind, {x: x, y: y}, 0);
            $.CGEventSetFlags(e, 0);
            $.CGEventSetIntegerValueField(e, 1, 1);
            $.CGEventPost(0, e);
            delay(kind === 6 ? 0.06 : 0.12);
        }
        """

    def swatch(self, stage):
        if not MAC:
            self.tap("^Seal · Label$")
            return
        from seal_ui import apple, mid
        box = self.box("^Seal · Label$")
        x, y = mid(box)
        print("Seal label", box, (x, y), flush=True)
        events = self.plain_mouse()
        apple.osa(events + f"mouse(5,{x},{y});")
        self.shot(stage + "-hover")
        check(self.box("^Seal · Label$") == box, "label moved while hovering")
        apple.ours()
        apple.osa(events + f"mouse(1,{x},{y});mouse(2,{x},{y});")
        self.shot(stage + "-released")

    def label(self):
        self.scene('c.label=3;var other=app.project.items.addComp("Peer",32,32,1,1,25);other.label=2;')
        read = 'var n=-1;for(var i=1;i<=app.project.numItems;i++){var a=app.project.item(i);if(a.name=="Seal")n=a.label;}n;'
        old = self.js(read)
        self.before()
        if MAC:
            self.key("V")
        self.swatch("change")
        self.box("^Select Label Group$")
        self.shot("menu")
        self.tap("^Yellow$", -1)
        now = self.js(read)
        check(old == 3 and now == 2, f"old={old} new={now}")
        self.shot("changed")
        self.swatch("group")
        self.tap("^Select Label Group$")
        group = self.js('var a=app.project.selection,n=[];for(var i=0;i<a.length;i++)n.push(a[i].name);n.join("|");')
        check({"Seal", "Peer"} <= set(group.split("|")), f"selected: {group}")
        return f"{old} → {now}, selected: {group}"

    def width(self):
        def modes():
            self.scene("l.selected=true;")
            self.tap("Red.*Duration Bar$")
            if MAC and self.screen_width() < 1250:
                # The default small desktop clips the grip behind the time graph.
                if self.find("^Icon View$"):
                    self.key("Backtick")
                    wait(lambda: not self.find("^Icon View$"), "maximized timeline")
            if not self.find("Red.* · Mode$"):
                self.key("F4")
            return self.box("Column Width · Modes$")

        def widths():
            rects = [self.box("Red.* · " + col + "$") for col in ("Mode", "Track Matte")]
            return [r[2] - r[0] for r in rects]

        grip = mid(modes())
        before = widths()
        self.before()
        self.drag(grip, (grip[0] + 58, grip[1]))
        resized = widths()
        self.shot("dragged")
        check(min(b - a for a, b in zip(before, resized)) > 8, (before, resized))
        self.stop(graceful=True)
        modes()
        reopened = widths()
        check(max(abs(a - b) for a, b in zip(resized, reopened)) <= 2, (before, resized, reopened))
        return f"Mode/Track Matte {before} → {resized} → {reopened}"

    @staticmethod
    def bounds(window):
        rect = W.RECT()
        U.GetWindowRect(window, ctypes.byref(rect))
        return rect.left, rect.top, rect.right, rect.bottom

    def shrink(self, w, h):
        U.ShowWindow(self.app.window, 9)
        time.sleep(.8)
        U.SetWindowPos(self.app.window, 0, 40, 35, w, h, 0x14)
        time.sleep(2)

    def scroll(self):
        self.scene("l.selected=true;")
        self.shrink(1080, 520)
        self.before()
        self.tap(r"^Layer 1 .*Red”$")
        self.click(mid(self.box(r"^Layer 1 .*Red”$")), right=True)
        self.shot("menu-top")
        first = self.box("^Transform ›$")
        print("Transform", first, "last before", self.box("^Scene Edit Detection"), flush=True)
        # Avoid opening a nested popup while rolling over the layer menu.
        self.d.hand.wheel(mid(self.box("^Guide Layer$")), -26)
        time.sleep(.8)
        tail = self.box("^Scene Edit Detection")
        handle = self.d.menus()
        area = self.bounds(handle[-1] if handle else self.app.window)
        check(area[1] <= tail[1] < tail[3] <= area[3], f"last item {tail}, menu or window {area}")
        self.shot("menu-bottom")
        print("last after", tail, "rename", self.box("^Rename$", -1), flush=True)
        self.tap("^Rename$", -1)
        self.key("Ctrl+A")
        from bae_window import write
        write("AfterScroll")
        self.key("Enter")
        actual = self.js(CURRENT + "c.layer(1).name;")
        check(actual == "AfterScroll", actual)
        return f"last entry {tail}, visible area {area}, renamed {actual}"

    def solid(self):
        self.scene('var n=c.layers.addNull();n.name="NullTest";n.selected=true;')
        self.tap(r"^Layer 1 .*NullTest”$")
        self.before()
        if MAC:
            self.key("Ctrl+Shift+Y")
        else:
            self.menu("Layer", "Solid Settings")
        self.box("^Solid Color$")
        self.box("^Width$")
        self.shot("settings")
        self.tap("^Cancel$", -1)
        value = self.js(CURRENT + 'c.layer("NullTest").nullLayer;')
        check(value and not self.find("^Solid Color$"), f"nullLayer={value}")
        return "Solid Color + Width, nullLayer retained"

    def path(self, anchor):
        self.open()
        create = ('var c=app.project.items.addComp("Shoot",640,360,1,3,25);'
                  'var l=c.layers.addSolid([1,0,0],"Red",640,360,1);')
        # A second solid fills the composition to locate its exact screen edges.
        if not anchor:
            create += ('l.name="Background";l=c.layers.addSolid([0,1,0],"Red",60,40,1);'
                       'l.position.setValueAtTime(0,[110,90]);l.position.setValueAtTime(1,[430,210]);'
                       'l.position.dimensionsSeparated=true;')
        else:
            create += 'l.anchorPoint.setValueAtTime(0,[110,90]);l.anchorPoint.setValueAtTime(1,[430,210]);'
        self.js(create + 'c.openInViewer();c.time=0;l.selected=true;1;')
        if MAC and anchor:
            # Let the composition layout settle. The fixture selects Red already.
            # A blind second click can clear that selection on the small Mac display.
            self.box(r"^Layer 1 .*Red”$")
            selected = LAYER + "l.selected;"
            if not self.js(selected):
                self.tap(r"^Layer 1 .*Red”$")
            wait(lambda: self.js(selected), "selected the red layer before opening Layer")
            self.box("^Properties: Red$")
            self.shot("selected")
        else:
            self.tap(r"^Layer 1 .*Red”$")
        if anchor:
            self.menu("Layer", "Open Layer")
            if MAC:
                # The timeline's Parent & Link popup also says None.
                self.box("^Masks$")
                self.shot("layer-view")
                self.tap("^Masks$")
            else:
                self.tap("^(Masks|None)$", -1)
            self.tap("^Anchor Point Path$")
            if MAC:
                self.box("^Anchor Point Path$")
        time.sleep(2)
        self.before()
        image = Image.open(self.out / "before.png").convert("RGB")
        w, h = image.size
        left, top = int(w * (.14 if MAC else .21)), int(h * .14)
        region = image.crop((left, top, int(w * .81), int(h * .64)))
        r, g, b = region.split()
        from PIL import ImageChops
        bounds = ImageChops.subtract(r, ImageChops.lighter(g, b)).point(lambda n: 255 if n > 160 else 0).getbbox()
        check(bounds, "no red source in viewer")
        x, y, xe, ye = bounds
        scale = (xe - x) / 640
        check(abs((ye - y) / 360 - scale) < .06, f"source clipped {bounds}")
        ratio = image.width / self.screen_width()
        start = (round((left+x+430*scale)/ratio), round((top+y+210*scale)/ratio))
        read = ('var c=app.project.item(1);for(var i=1;i<=app.project.numItems;i++)'
                'if(app.project.item(i).name=="Shoot")c=app.project.item(i);var l=c.layer("Red");'
                + ('var p=l.anchorPoint;[p.keyValue(1),p.keyValue(2),l.position.value].join(",");' if anchor else
                   'var x=l.position.getSeparationFollower(0),y=l.position.getSeparationFollower(1);'
                   '[x.keyValue(1),y.keyValue(1),x.keyValue(2),y.keyValue(2)].join(",");'))
        before = self.js(read)
        if MAC and anchor:
            from seal_ui import apple
            self.key("V")
            x, y = start
            print("Anchor", start, "drag by 30,20", flush=True)
            self.shot("selection-tool")
            apple.osa(self.plain_mouse() + f"mouse(5,{x},{y});mouse(1,{x},{y});"
                      f"for(let i=1;i<=16;i++)mouse(6,{x}+30*i/16,{y}+20*i/16);mouse(2,{x+30},{y+20});")
            time.sleep(.8)
        else:
            self.drag(start, (start[0]+30, start[1]+20))
        after = self.js(read)
        old, new = [list(map(float, s.split(","))) for s in (before, after)]
        stride = len(old) // 3 if anchor else 2
        check(stride in (2, 3) and len(old) == len(new) == stride * (3 if anchor else 2)
              and old[:stride] == new[:stride] and old[stride + 2:] == new[stride + 2:]
              and new[stride] > old[stride]+2 and new[stride+1] > old[stride+1]+2,
              f"{start} {before} → {after}")
        self.shot("dragged")
        self.key("Ctrl+Z")
        restored = self.js(read)
        check(restored == before, f"{before} → {after} → {restored}")
        return f"{before} → {after} → {restored}"

    def screen_width(self):
        if not MAC:
            return U.GetSystemMetrics(0)
        from seal_ui import apple
        return float(apple.osa('ObjC.import("AppKit"); $.NSScreen.mainScreen.frame.size.width'))

    def position(self):
        return self.path(False)

    def anchor(self):
        return self.path(True)

    def floating(self):
        self.scene()
        self.shrink(1180, 820)
        main = self.bounds(self.app.window)
        self.before()
        old = set(self.d.floating())
        self.tap("^Project · Panel Menu$")
        self.tap("^Undock Panel$")
        panel = wait(lambda: list(set(self.d.floating()) - old), "native floating panel")[0]
        self.shot("undocked")
        l, t, r, _ = self.bounds(panel)
        self.drag(((l+r)//2, t+12), (min(1660, 1900-(r-l)//2), 90))
        moved = self.bounds(panel)
        check(moved[2] > main[2]+60 and U.IsWindowVisible(panel), f"main {main}, panel {moved}")
        return f"main {main}, panel {moved}"

    def context(self, light):
        self.open(theme="light" if light else "darkest")
        self.js('var c=app.project.items.addComp("Check",640,360,1,1,25);'
                'c.layers.addSolid([1,0,0],"Red",120,80,1);c.openInViewer();1;')
        self.tap(r"^Layer 1 .*Red”$")
        row = self.box(r"^Layer 1 .*Red”$")
        self.before()
        self.click(mid(row), right=True)
        line = self.box("^Transform ›$")
        self.shot("right-click")
        values = {}
        # The layer menu can be drawn by BAE. The menu bar always uses a system popup.
        for kind, rect in [("layer", line), ("native", None)]:
            if rect is None:
                self.key("Esc")
                self.key("Esc")
                self.tap("^File$")
                menu = wait(self.d.menus, "native File popup")[0]
                self.shot("native")
                rect = self.bounds(menu)
            median = ImageStat.Stat(ImageGrab.grab(rect).convert("L")).median[0]
            values[kind] = median
            check(median > 150 if light else median < 125, f"{kind} light={light}, luminance={median}")
        return f"light={light}, luminance={values}"

    def dark(self):
        return self.context(False)

    def light(self):
        return self.context(True)

    def save_as(self, path):
        self.js(f"app.project.save(new File({json.dumps(path.as_posix())}));1;")
        wait(path.exists, path.name, 50)

    def close_project(self):
        self.js("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);1;")
        time.sleep(1)

    def saving(self):
        file = self.out / "Many.aep"
        self.open()
        self.js('var c=app.project.items.addComp("Live",320,180,1,1,25);'
                'var l=c.layers.addSolid([1,0,0],"Target",100,80,1);'
                'for(var i=0;i<50;i++){var block=app.project.items.addComp("Block"+i,160,90,1,1,25);'
                'for(var j=0;j<100;j++){var s=block.layers.add(l.source);s.name="Item"+i+"_"+j;}}'
                'c.openInViewer();l.selected=true;1;')
        self.save_as(file)
        self.js(CURRENT + 'c.layer(1).name="Snapshot";c.layer(1).selected=true;1;')
        self.tap("Layer 1 .*Snapshot")
        before = file.stat().st_mtime_ns
        self.before()
        start = time.monotonic()
        if MAC:
            from seal_ui import apple
            apple.ours()
            apple.osa(apple.EVENTS + "key(1,0x100000);key(2,0x100000);")
        else:
            from press_keys import press
            press("Ctrl+S Ctrl+D")
        read = CURRENT + "c.numLayers;"
        wait(lambda: self.js(read) == 2, "duplicated active layer", 50)
        edited = round(1000 * (time.monotonic() - start))
        pending = file.stat().st_mtime_ns == before
        self.shot("editing")
        wait(lambda: file.stat().st_mtime_ns != before, "first save committed", 110)
        self.shot("written")
        first = self.out / "first.aep"
        import shutil
        shutil.copyfile(file, first)
        before = file.stat().st_mtime_ns
        self.key("Ctrl+S")
        wait(lambda: file.stat().st_mtime_ns != before, "second save committed", 110)
        read_disk = ('var count=-1;for(var i=1;i<=app.project.numItems;i++){var a=app.project.item(i);'
                     'if(a.name=="Live")count=a.numLayers;}count;')
        counts = []
        for saved in (first, file):
            self.close_project()
            self.read_project(saved)
            counts.append(self.js(read_disk))
        check(counts == [1, 2], f"expected snapshots [1,2], got {counts}")
        check(pending, f"edit at {edited} ms was only observed after commit, counts {counts}")
        return f"edit at {edited} ms before first rename, reopened layers {counts}"

    def queue(self):
        from seal_queue import insert, rows
        self.open()
        file = self.out / "Queue.aep"
        self.js('app.project.items.addComp("DeleteMe",160,96,1,1,25);'
                'app.project.items.addComp("KeepMe",160,96,1,1,25);1;')
        self.save_as(file)
        self.close_project()
        insert(file)
        old = rows(file)
        self.read_project(file)
        self.box("^DeleteMe$")
        self.before()
        self.tap("^DeleteMe$")
        self.key("Delete")
        time.sleep(1)
        if self.find("^(Delete|OK|Yes)$"):
            self.tap("^(Delete|OK|Yes)$", -1)
        wait(lambda: not self.find("^DeleteMe$"), "removed composition")
        self.shot("deleted")
        modified = file.stat().st_mtime_ns
        self.key("Ctrl+S")
        time.sleep(1)
        self.shot("saving")
        if self.find("^(Save|Continue|OK|Save Anyway)$"):
            self.tap("^(Save|Continue|OK|Save Anyway)$", -1)
        wait(lambda: file.stat().st_mtime_ns != modified, "saved queue", 45)
        new = rows(file)
        check(len(old) == 2 and len(new) == 1 and set(new) < set(old), (old, new))
        self.close_project()
        self.read_project(file)
        self.box("^KeepMe$")
        check(not self.find("^DeleteMe$"), "deleted composition came back")
        return f"queue IDs {old} → {new}, KeepMe reopened"

    def extension(self):
        return self.mac_extension() if MAC else self.win_extension()

    def mac_extension(self):
        import zipfile
        package = self.out / "Stagger.baeplugin"
        sample = Path(__file__).resolve().parents[2] / "plugins/examples/stagger"
        self.scene('for(var i=0;i<2;++i)c.layers.addSolid([0,0,i],"Color"+i,640,360,1);'
                   'for(var j=1;j<=3;++j)c.layer(j).selected=true;')
        with zipfile.ZipFile(package, "w") as archive:
            for name in ("bae-plugin.toml", "index.html", "stagger.js"):
                data = (sample / name).read_bytes()
                archive.writestr(name, data)
        read = CURRENT + 'var a=[];for(var i=1;i<=3;i++)a.push(c.layer(i).startTime.toFixed(2));a.sort().join(",");'
        initial = self.js(read)
        plugin = self.home / "plugins/com.example.stagger"
        def installed():
            return list(plugin.glob("*/bae-plugin.toml"))
        # Use the same Finder gesture as the SVG case. A local .baeplugin
        # dropped on the project opens the market's real consent dialog.
        directory = self.out / "drop"
        directory.mkdir()
        package = package.rename(directory / package.name)
        self.finder_drag(package, mid(self.box("^Seal$")))
        time.sleep(2)
        self.shot("consent")
        self.tap("^Allow and Install$")
        wait(installed, "installed panel manifest")
        self.shot("installed")
        if not MAC:
            self.d.close_market()
        else:
            self.key("Ctrl+W")
        self.menu("Window", "Extensions", "Stagger")
        time.sleep(3)
        self.shot("extension")
        button = self.find(r"^(Stagger by 0\.1 s|依次错开 0\.1 秒)$")
        title = self.find("^Stagger$")
        print("Stagger", button, title, flush=True)
        if button:
            self.click(mid(button[0]))
        else:
            title = self.box("^Stagger$", -1)
            self.click((title[0]+30,title[3]+23))
        time.sleep(2)
        moved = self.js(read)
        self.shot("applied")
        check(moved == "0.00,0.10,0.20", f"starts {initial} → {moved}")
        self.tap(r"^Layer 1 .*Color1”$")
        self.shot("pre-undo")
        self.key("Ctrl+Z")
        restored = self.js(read)
        check(restored == initial, f"after undo {restored}")
        self.shot("undo")
        if not MAC:
            self.app.front()
        self.menu("Window", "Plug-in Market..." if MAC else "Plug-in Market")
        self.tap("^Installed$")
        self.shot("installed-list")
        self.tap(r"^Remove(?:\.\.\.|…) Stagger$")
        self.shot("confirm-remove")
        self.tap("^Remove Stagger$")
        wait(lambda: not installed(), "plugin removed")
        return f"installed, {initial} → {moved} → {restored}, removed"

    def clear(self):
        return seal_timeline.clear(self)

    def win_extension(self):
        import zipfile
        package = self.out / "Stagger.baeplugin"
        sample = Path(__file__).resolve().parents[2] / "plugins/examples/stagger"
        self.scene('for(var i=0;i<2;++i)c.layers.addSolid([0,0,i],"Color"+i,640,360,1);'
                   'for(var j=1;j<=3;++j)c.layer(j).selected=true;')
        with zipfile.ZipFile(package, "w") as archive:
            for name in ("bae-plugin.toml", "index.html", "stagger.js"):
                data = (sample / name).read_bytes()
                archive.writestr(name, data)
        read = CURRENT + 'var a=[];for(var i=1;i<=3;i++)a.push(c.layer(i).startTime.toFixed(2));a.sort().join(",");'
        initial = self.js(read)
        plugin = self.home / "plugins/com.example.stagger"
        def installed():
            return list(plugin.glob("*/bae-plugin.toml"))
        self.before()
        self.menu("Window", "Plug-in Market..." if MAC else "Plug-in Market")
        self.tap("^Install from File")
        self.choose(package)
        self.tap("^Allow and Install$")
        wait(installed, "installed panel manifest")
        self.shot("installed")
        if not MAC:
            self.d.close_market()
        else:
            self.key("Ctrl+W")
        self.menu("Window", "Extensions", "Stagger")
        title = self.box("^Stagger$", -1)
        time.sleep(2)
        self.click((title[0] + 30, title[3] + 23))
        time.sleep(1)
        moved = self.js(read)
        self.shot("applied")
        check(moved == "0.00,0.10,0.20", f"starts {initial} → {moved}")
        self.tap(r"^Layer 1 .*Color1”$")
        self.shot("pre-undo")
        self.key("Ctrl+Z")
        restored = self.js(read)
        check(restored == initial, f"after undo {restored}")
        self.shot("undo")
        if not MAC:
            self.app.front()
        self.menu("Window", "Plug-in Market..." if MAC else "Plug-in Market")
        self.tap("^Installed$")
        self.shot("installed-list")
        self.tap(r"^Remove\.\.\. Stagger$")
        self.shot("confirm-remove")
        self.tap("^Remove Stagger$")
        wait(lambda: not installed(), "plugin removed")
        return f"installed, {initial} → {moved} → {restored}, removed"

    def clear(self):
        return seal_timeline.clear(self)

    def marker_dark(self):
        return seal_timeline.markers(self, "darkest")

    def marker_light(self):
        return seal_timeline.markers(self, "light")

    def blend1080(self):
        return seal_timeline.blend(self, 1080)

    def blend768(self):
        return seal_timeline.blend(self, 768)

    def upgrade(self):
        # Both packages are unmodified. Keep the profile and a saved project
        # while replacing the application, as for a manual release upgrade.
        import hashlib
        import shutil
        from seal_package import earlier
        old = earlier(Path(os.environ["SEAL_PACKAGE_ROOT"]))

        def version(binary):
            return subprocess.check_output([binary, "--version"], text=True, timeout=30).strip()
        before, after = version(old), version(self.exe)
        check("0.2.15" in before, before)
        check(hashlib.sha256(old.read_bytes()).digest() !=
              hashlib.sha256(self.exe.read_bytes()).digest(), "identical binaries")
        self.open(old, "light")
        self.js('var c=app.project.items.addComp("Upgrade",640,360,1,2,25);'
                'c.layers.addSolid([0,1,0],"Preserved",128,96,1);c.openInViewer();1;')
        file = self.out / "Earlier.bae"
        self.save_as(file)
        self.before()
        if os.getenv("SEAL_SIGNED_UPDATE"):
            self.menu("Help", "Check for Updates...")
            self.box(r"^BAE 0\.2\.15 is available$", seconds=45)
            self.tap("^Update$", -1)
            self.box(r"^BAE 0\.2\.15 is ready$", seconds=120)
            self.shot("ready")
            self.tap("^Restart and Update$")
            self.reattach(old)
            self.box(r"^BAE was updated to 0\.2\.15$", seconds=45)
            self.shot("updated")
            self.tap("^OK$", -1)
            after = version(old)
            check("0.2.16" in after, after)
            wait(lambda: self.js("app.project.numItems;"), "automatic project reopen", 30)
            method = "重启并更新"
        else:
            method = "原目录换包（未走在线签名更新）"
            self.stop(graceful=True)
            # Reuse the same installation path, including any adjacent user files.
            if MAC:
                old.parents[2].rename(old.parents[2].with_name("Backup.app"))
                subprocess.run(["ditto", self.exe.parents[2], old.parents[2]], check=True)
            else:
                marker = old.parent / "Plug-ins" / "example" / "note.txt"
                marker.parent.mkdir(parents=True, exist_ok=True)
                marker.write_text("untouched")
                shutil.copytree(self.exe.parent, old.parent, dirs_exist_ok=True)
                check(marker.read_text() == "untouched", "user file lost")
            check(hashlib.sha256(old.read_bytes()).digest() ==
                  hashlib.sha256(self.exe.read_bytes()).digest(), "installed bytes differ from package")
            self.open(old)
            self.read_project(file)
        value = self.js('var answer="";for(var i=1;i<=app.project.numItems;i++){var a=app.project.item(i);'
                        'if(a.name==="Upgrade"){a.openInViewer();answer=a.layer(1).name;}}answer;')
        prefs = json.loads((self.home / "config/preferences.json").read_text())
        check(value == "Preserved" and prefs["data"]["appearance.color_theme"] == "light", value)
        return f"{method} {before} → {after}，浅色和 {value} 保留"
