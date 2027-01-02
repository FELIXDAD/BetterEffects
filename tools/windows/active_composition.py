"""Exercise the actual project, viewer and timeline tabs on isolated CI desktops.

python tools/windows/active_composition.py path/to/bae output [--before path/to/old]
Requires Pillow and, on Windows, comtypes. Screenshots and observations survive
failures. Only the test's own disposable projects and profile are opened.
"""
import argparse
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
import zipfile

from PIL import Image
from seal_ui import Desktop, MAC, check, mid, wait

ROOT = Path(__file__).resolve().parents[2]
SCENE = """
var a=app.project.items.addComp("Parent",320,180,1,6,25);
var b=app.project.items.addComp("Child",320,180,1,6,25);
var c=app.project.items.addComp("Other",320,180,1,6,25);
b.layers.addSolid([0,1,0],"Green",320,180,1);
c.layers.addSolid([0,0,1],"Blue",320,180,1);
a.layers.add(b);a.layers.addSolid([1,0,0],"Red",320,180,1);
a.openInViewer();a.time=0.4;a.layer(1).selected=false;1;
"""
COLORS = {"Parent": 0, "Child": 1, "Other": 2}


def layout(desk, floating=False, hidden=False, extension=False):
    def group(number, *tabs):
        return {"frame": {"id": number, "tabs": tabs, "active": 0}}

    def split(axis, *pairs):
        sizes, children = zip(*pairs)
        return {"split": {"axis": axis, "children": children, "sizes": sizes}}

    view = group(2, "composition", "footage", "layer")
    if hidden:
        view["frame"]["active"] = 1
    grid = split("Row", (320, group(1, "project", "effect_controls")),
                 (740, group(5, "info") if floating else view),
                 (300, group(3, "properties", "align")))
    timeline = group(4, "timeline", "render_queue")
    if hidden:
        timeline["frame"]["active"] = 1
    dock = {"root": split("Column", (520, grid), (315, timeline))}
    if floating:
        dock["floating"] = [{"root": view, "size": [660, 420], "pos": [380, 150]}]
    if extension:
        key = "extension.cep." + b"com.example.panel-align".hex() + ".panel-align"
        dock["floating"] = [{"root": group(6, key), "size": [380, 270], "pos": [550, 170]}]
    workspaces = desk.home / "state/workspaces.json"
    workspaces.parent.mkdir(exist_ok=True)
    state = {"active": "motion", "current": {"motion": dock}}
    workspaces.write_text(json.dumps({"kind": "bae-workspaces", "version": 1, "data": state}))


def project(path):
    return json.dumps(path.resolve().as_posix())


class Walk(Desktop):
    def hover(self, point):
        if MAC:
            from seal_ui import apple
            apple.ours()
            apple.osa(apple.EVENTS + f"mouse(5,{point[0]},{point[1]});")
        else:
            self.d.hand.go(point)
        time.sleep(.45)

    def double(self, point):
        if MAC:
            from seal_ui import apple
            apple.ours()
            x, y = point
            apple.osa(apple.EVENTS + f"mouse(5,{x},{y});"
                      + f"mouse(1,{x},{y});mouse(2,{x},{y});" * 2)
        else:
            self.d.hand.click(point, times=2)
        time.sleep(.9)

    def row(self, name):
        return mid(min(self.find("^" + re.escape(name) + "$"), key=lambda r: r[0]))

    def item(self, name):
        self.double(self.row(name))

    def capture(self, name):
        self.shot(name)
        return shutil.copyfile(self.out / (self.prefix + name + ".png"), self.results / (name + ".png"))

    def read(self):
        return json.loads(self.app.tool("selection_get"))

    def observe(self, case, want, at=None, zoom=None):
        time.sleep(.7)
        state = self.read()
        pic = self.capture(case)
        labels = [r[0] for r in self.rows()]
        if MAC:
            title = next((s for s in labels if s.startswith(("BetterEffects ", "BAE ")) and " - " in s), "")
            if not title:
                from seal_ui import apple
                title = apple.osa(f'tell application "System Events" to tell (first process whose unix id is {self.app.process.pid}) to get name of window 1', "AppleScript")
        else:
            import ctypes
            from seal_ui import U
            buf = ctypes.create_unicode_buffer(512)
            U.GetWindowTextW(self.app.window, buf, len(buf))
            title = buf.value
        viewers = [s[12:-7] for s in labels if s.startswith("Composition ") and s.endswith(" · Lock")]
        tabs = [s[9:] for s in labels if s.startswith("Timeline ") and " · " not in s
                and s not in ("Timeline Layer Pane Width", "Timeline Columns", "Timeline Layer List")]
        # A document tab alone can sit behind the Render Queue. The active
        # timeline also has a named panel and a visible ruler.
        marked = [n for n in dict.fromkeys(tabs)
                  if "Timeline " + n + " · Panel Menu" in labels
                  and any("Timeline " + n + " · " + c in labels for c in ("Close", "Close Panel"))]
        front = marked[0] if len(marked) == 1 and "Time Ruler" in labels else None
        print("Timeline markers", case, marked, flush=True)
        actual = state["comp"]
        picked = state["project_items"]
        magnification = [s for s in labels if re.fullmatch(r"\(?\d+(?:\.\d+)?%\)?", s)]
        row = dict(case=case, title=title, viewer=viewers, timeline=front, tabs=list(dict.fromkeys(tabs)),
                   active=actual, selected=picked, time=state["time_seconds"], zoom=magnification)
        if want in COLORS:
            # The large pure colour in the composition is distinct from the project thumbnail.
            with Image.open(pic) as screen:
                counts = screen.convert("RGB").getcolors(maxcolors=1 << 22)
                row["pixels"] = [sum(n for n, rgb in counts if rgb[i] > 220 and sum(rgb)-rgb[i] < 60)
                                 for i in range(3)]
        row["ok"] = (want in viewers and want == front and actual is not None
                     and actual in picked and (at is None or abs(row["time"] - at) < .02)
                     and (zoom is None or zoom in magnification)
                     and (want not in COLORS or row["pixels"][COLORS[want]] > 5000))
        print(row, flush=True)
        with (self.results / "views.jsonl").open("a", encoding="utf-8") as file:
            print(json.dumps(row, ensure_ascii=False), file=file)
        if not row["ok"]:
            self.failed.append(case)

    def scene(self):
        self.js(SCENE)
        self.box("^Parent$")
        self.item("Parent")

    def create(self):
        for index in (1, 2):
            if index == 1:
                self.key("Ctrl+N")
            else:
                self.tap("^Render Queue$")
                self.menu("Composition", "New Composition...")
            self.box("^OK$")
            self.key("Enter")
            self.observe("create-" + str(index), "Comp " + str(index))
        self.footage()
        # The Type column begins a marquee selection. Drag the name itself.
        left, top, right, bottom = self.box("^Picture$")
        self.drag((min(left + 54, (left + right) // 2), (top + bottom) // 2),
                  mid(self.box("^New Composition$")))
        time.sleep(1)
        created = self.js("app.project.activeItem.name;")
        check(created in ("Picture", "Picture 2"), ("new composition", created))
        self.observe("drop", created)

    def footage(self):
        png = self.out / "Picture.png"
        Image.new("RGB", (320, 180), "#e58f19").save(png)
        self.js("var f=app.project.importFile(new ImportOptions(new File(" + project(png) + ")));"
                'f.name="Picture";1;')
        self.box("^Picture$")

    def precompose(self):
        self.scene()
        for checked in [False, True]:
            self.tap(r"^Layer 1 .*”$")
            self.key("Ctrl+Shift+C")
            box = self.box("^Open New Composition$")
            if checked:
                self.click(mid(box))
            self.key("Enter")
            time.sleep(1)
            active = self.js("app.project.activeItem.name;")
            self.observe("precompose-" + str(checked), active if checked else "Parent")
            check((active != "Parent") == checked, ("Open New Composition", checked, active))

    def navigate(self):
        self.scene()
        self.footage()
        self.item("Picture")
        self.box("^Footage .*Picture")
        self.item("Other")
        self.observe("from-footage", "Other")
        self.double(mid(self.box(r"^Layer 1 .*Blue”$")))
        self.box("^Layer .*Blue.* · Lock$")
        self.item("Parent")
        self.observe("from-layer", "Parent")
        child = mid(self.box(r"^Layer \d+ .*Child”$"))
        self.double(child)
        self.observe("nested", "Child")
        self.key("Tab")
        self.box("^Flowchart Options$")
        self.capture("flow")
        self.click(mid(max(self.find("^Parent$"), key=lambda r: r[0])))
        self.observe("flow-parent", "Parent")
        self.key("Shift+Esc")
        self.observe("last", "Child")
        self.item("Parent")
        self.observe("existing", "Parent")

    def locked(self):
        self.scene()
        self.tap("^Composition Parent · Lock$")
        self.item("Child")
        self.observe("locked", "Child")
        self.item("Other")
        self.observe("locked-again", "Other")
        check(self.find("^Composition Parent$"), "the locked tab disappeared")

    def closed(self):
        self.scene()
        self.tap("^Composition Parent · Close Panel$")
        self.item("Child")
        self.observe("closed-viewer", "Child")
        self.tap("^Timeline Child · Panel Menu$")
        self.tap("^Close Panel$")
        self.item("Other")
        self.observe("closed-timeline", "Other")
        self.menu("Window", "Workspace", "Standard")
        self.item("Parent")
        self.observe("workspace", "Parent")

    def floating(self):
        self.scene()
        self.item("Other")
        self.observe("floating", "Other")

    def controls(self):
        self.scene()
        self.check_tabs("hover")
        self.tap("^Project$")
        self.tap("^Project · Panel Menu$")
        self.tap("^Close Panel$")
        check(not self.find("^Project$"), "menu did not close the panel")
        self.tap("^Align$")
        self.key("Ctrl+W")
        check(not self.find("^Align$"), "shortcut did not close the panel")

    def check_tabs(self, prefix, extension=False):
        labels = ["Project", "Properties", "Effect Controls", "Align", "Render Queue"]
        names = ["项目", "属性", "效果控件", "对齐", "渲染队列"] if self.zh else labels
        close = "关闭面板" if self.zh else "Close Panel"
        menu = "面板菜单" if self.zh else "Panel Menu"
        for label, name in zip(labels, names):
            pattern = "^" + name + r"(?:[:： ].*)?$"
            candidates = [(text, box) for text, *box in self.rows() if re.match(pattern, text)
                          and " · " not in text and box[2] > box[0] and box[3] > box[1]]
            if not candidates:
                self.failed.append(prefix + "-" + label)
                continue
            title, rect = min(candidates, key=lambda it: it[1][1])
            self.click(mid(rect))
            self.hover(mid(rect))
            self.capture(prefix + "-" + label.replace(" ", "-"))
            tab = "^" + re.escape(title) + " · "
            if bool(self.find(tab + close + "$")) != (label == "Render Queue") or not self.find(tab + menu + "$"):
                self.failed.append(prefix + "-" + label)
        if extension:
            title = "Align positions"
            self.hover(mid(self.box("^" + title + "$")))
            self.capture("skin-extension")
            check(self.find("^" + title + " · Panel Menu$"), title)
            check(not self.find("^" + title + " · Close Panel$"), title)

    def extension(self):
        self.check_tabs("skin", True)

    def save(self, path):
        self.js("app.project.save(new File(" + project(path) + "));1;")
        wait(path.exists, path.name, 50)
        time.sleep(.8)

    def reopen(self):
        self.scene()
        self.item("Child")
        self.js("app.project.activeItem.time=1.2;1;")
        self.tap("^Magnification$")
        self.key("Ctrl+A")
        if MAC:
            from seal_ui import apple
            apple.ours()
            apple.osa(apple.EVENTS + "key(23,0); key(29,0);")
        else:
            self.key("5")
            self.key("0")
        self.key("Enter")
        self.item("Other")
        self.js("app.project.activeItem.time=2.4;1;")
        self.item("Child")
        path = self.out / "Saved.bae"
        self.save(path)
        self.capture("saved")
        print("Saved magnification", [s for s, *_ in self.rows() if s.endswith(("%", "%)"))], flush=True)
        self.stop(graceful=True)
        layout(self, hidden=True)
        self.open(project=path)
        self.box("^Child$")
        self.observe("startup", "Child", 1.2, "50%")
        self.tap("^Timeline Other$")
        self.observe("second-tab", "Other", 2.4)
        self.tap("^Timeline Child$")
        self.observe("first-tab", "Child", 1.2, "50%")
        self.tap(r"^Footage \(none\)$")
        ae = self.out / "Meshes.aep"
        ae.write_bytes(gzip.decompress((ROOT / "crates/bae-interop-ae/tests/aep/meshes.aep.gz").read_bytes()))
        with subprocess.Popen([self.exe, ae]) as second:
            check(second.wait(30) == 0, "file association handoff")
        self.box("^Changed$", seconds=45)
        self.observe("second-project-aep", "Changed")

    def missing(self):
        self.js('var a=app.project.items.addComp("First",320,180,1,6,25);'
                'var b=app.project.items.addComp("Second",320,180,1,6,25);1;')
        self.box("^First$")
        self.item("First")
        self.item("Second")
        source = self.out / "Source.bae"
        self.save(source)
        self.stop(graceful=True)
        target = self.out / "Missing.bae"
        with zipfile.ZipFile(source) as src, zipfile.ZipFile(target, "x") as dst:
            for entry in src.infolist():
                data = src.read(entry)
                if entry.filename == "project.json":
                    manifest = json.loads(data)
                    manifest["view"]["active"] = "/comps/Removed"
                    data = json.dumps(manifest).encode()
                dst.writestr(entry, data)
        self.open(project=target)
        self.box("^First$")
        self.observe("missing-active", "First")

    def recovery(self):
        self.scene()
        self.item("Other")
        self.js("app.project.activeItem.time=1.6;1;")
        wait(lambda: list(self.home.rglob("*.bae")), "auto-save", 100)
        time.sleep(2)
        self.stop()
        self.open()
        self.tap("^Open Copy$")
        self.box("^Other$", seconds=45)
        self.observe("recovered", "Other", 1.6)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--cases", nargs="+", default=["create", "precompose", "navigate", "locked",
                        "closed", "floating", "controls", "extension", "reopen", "missing", "recovery",
                        "en150", "zh100", "zh150"])
    args = parser.parse_args()
    check(os.environ.get("GITHUB_ACTIONS") == "true" and sys.platform in ("win32", "darwin"),
          "Run on an isolated CI desktop")
    results = args.out.resolve()
    results.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="active-view-") as tmp:
        root = Path(tmp)
        if MAC:
            helper = root / "seal-ax"
            subprocess.run(["swiftc", Path(__file__).with_name("seal_mac.swift"), "-o", helper], check=True)
            subprocess.run([helper, "resolution", "normal"], check=True)
            os.environ["SEAL_AX"] = str(helper)
        else:
            from seal_014 import resolution
            resolution(1920, 1080)
        os.environ["HOME"] = str(root / "user")
        (root / "user/Documents").mkdir(parents=True)
        failed = []
        for case in args.cases:
            print(case, flush=True)
            os.environ["SEAL_LANG"] = "zh" if case.startswith("zh") else "en"
            desk = Walk(args.exe.resolve(), root / case)
            desk.results, desk.failed = results, failed
            prefs = {"appearance.language": "zh-CN" if desk.zh else "en", "updates.check_automatically": False,
                     "appearance.interface_size": "150" if case.endswith("150") else "100",
                     "appearance.skin": "bae-slate" if case == "extension" else "adobe",
                     "updates.install_automatically": False, "startup_repair.enable_home_screen": False,
                     "previews.cache_frames_when_idle": False, "appearance.show_coachmarks": False,
                     "project.auto_save_interval_minutes": 1 if case == "recovery" else 60}
            (desk.home / "config/preferences.json").write_text(json.dumps({
                "kind": "bae-preferences", "version": 1, "data": prefs}))
            layout(desk, floating=case == "floating", extension=case == "extension")
            try:
                if case == "extension":
                    # This fixture only needs to draw an extension tab, with no project permissions.
                    panel = root / "panel"
                    panel.mkdir()
                    manifest = (ROOT / "plugins/examples/panel-align/bae-plugin.toml").read_text(encoding="utf-8")
                    (panel / "bae-plugin.toml").write_text(manifest.split("[[setting]]")[0] + '[permissions]\nproject = "none"\n\n'
                        + "[[panel]]" + manifest.split("[[panel]]")[1], encoding="utf-8")
                    (panel / "index.html").write_text("<p>Test panel</p>")
                    subprocess.run([desk.exe, "plugin", "install", panel, "--json"], check=True, timeout=60)
                desk.open(exe=args.before.resolve() if args.before and case == "reopen" else None)
                if case in ("en150", "zh100", "zh150"):
                    desk.check_tabs(case)
                else:
                    getattr(desk, case)()
            except Exception:
                traceback.print_exc()
                failed.append(case)
                if desk.app and desk.app.process.poll() is None:
                    desk.capture("error-" + case)
            finally:
                desk.stop()
        check(not failed, failed)


if __name__ == "__main__":
    main()
