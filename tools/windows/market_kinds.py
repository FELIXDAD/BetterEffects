"""The newer kinds of the plug-in market in the real window: a skin, a font, a script panel, an extension panel, a plug-in
for After Effects (Windows).

    python tools/windows/market_kinds.py path/to/bae.exe out_folder [project]

Each is installed with clicks, is where the market says, works at once, and goes with a click while it is in use: the skin is
worn, the font is in a text, the page is open, the effect is on a layer. The first three are in the catalog that BAE came
with, the last two are made here and installed from a file. Needs rustc for the plug-in (test_plug_in.rs). Takes the keyboard
and the pointer: only for a computer nobody uses.
"""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import extension_pages  # noqa: E402
from bae_window import Bae, Results, U, press, until, write  # noqa: E402
from own_folders import CATEGORY, plug_in  # noqa: E402
from plugin_market import Market, viewer  # noqa: E402
from presets import ask  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
SETTINGS = {"previews.cache_frames_when_idle": False, "startup_repair.enable_home_screen": False}
COMP = """var c = app.project.items.addComp("C", 640, 360, 1, 4, 25);
c.layers.addSolid([0, 0, 0], "Black", 640, 360, 1);
var t = c.layers.addText("08:45"), p = t.property("Source Text"), d = p.value; d.font = "SignalDots-Bold"; d.fontSize = 150; d.fillColor = [1, 1, 1];
d.justification = ParagraphJustification.CENTER_JUSTIFY; p.setValue(d); t.property("Position").setValue([320, 240]); t.name = "Text"; c.openInViewer(); 1"""
SELECT = """var c = app.project.activeItem; for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = %s; 1"""
NAMES = "var c = app.project.activeItem, s = []; for (var i = 1; i <= c.numLayers; i++) s.push(c.layer(i).name); s.join()"
PAGE, PAINT = (250, 90, 20), (230, 40, 200)
CYAN = (30, 200, 220)
FONT_FILE = 'var f = app.fonts.getFontsByPostScriptName("SignalDots-Bold"); f.length ? f[0].location : ""'
NIGHT = (0x14, 0x1D, 0x2E)
MANIFEST = """schema_version = 1

[plugin]
id = "com.example.{id}"
version = "1.0.0"
api = "1.1"
host = ">=0.2.14"
name = "{name}"
description = "Made for a test."
authors = ["Example Studio"]
license = "MIT"
{more}"""


def package(exe, home, folder, manifest):
    """The plug-in in `folder` as a file, as its author makes it."""
    with open(os.path.join(folder, "bae-plugin.toml"), "w", encoding="utf-8") as file:
        file.write(manifest)
    if not Path(folder, "LICENSE").exists():
        Path(folder, "LICENSE").write_text("MIT License", encoding="utf-8")
    to = os.path.join(os.path.dirname(folder), "packed")
    os.makedirs(to, exist_ok=True)
    done = subprocess.run([exe, "plugin", "pack", folder, "-o", to, "--json"], env={**os.environ, "BAE_HOME": home}, capture_output=True, text=True,
                          encoding="utf-8", errors="replace")
    print("pack:", done.stdout[:300], done.stderr[:300], flush=True)
    done.check_returncode()
    plugin, version = (re.search(rf'^{key} = "([^"]+)"', manifest, re.M)[1] for key in ("id", "version"))
    path = Path(to, f"{plugin}-{version}.baeplugin")
    assert path.is_file(), path
    return str(path)


def current(bae, plugin, version, previous=None):
    """A kept or discarded version does not count as installed."""
    root = Path(bae.home, "plugins", plugin)
    if version is None:
        return not root.exists()
    try:
        record = json.loads((root / "installed.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return False
    if record["version"] != version or not (root / version / "bae-plugin.toml").is_file():
        return False
    return not previous or ((record.get("before") or {}).get("version") == previous
                            and (root / ".before" / previous / "bae-plugin.toml").is_file()
                            and not (root / previous).exists())


def many(picture, color, near=2):
    """How many pixels of `picture` are `color`."""
    from PIL import ImageChops

    parts = [c.point(lambda v, w=w: 255 if abs(v - w) <= near else 0) for c, w in zip(picture.convert("RGB").split(), color)]
    return ImageChops.multiply(ImageChops.multiply(parts[0], parts[1]), parts[2]).histogram()[255]


def seen(color):
    from PIL import ImageGrab

    return many(ImageGrab.grab(), color)


class Person(Market):
    def __init__(self, bae, picture, results):
        super().__init__(bae, picture)
        self.results = results

    def page(self, name):
        self.open_market()
        assert self.push(f"^{name}$"), name
        self.settle()

    def close_market(self):
        """Leave the script and CEP panels open, including those in their own windows."""
        for window in self.floating():
            if any(name == "All Plug-ins" for name, *_ in self.inside(window)):
                U.PostMessageW(window, 0x0010, 0, 0)
                break
        else:
            if self.rects("^All Plug-ins$"):
                self.hand.click(self.middle("^Plug-in Market.*Close$"))
        assert until(lambda: not self.rects("^All Plug-ins$"), 20, None), "the market did not close"
        self.bae.front()

    def search(self, words):
        bar = self.rect("^Install from File")
        self.hand.click((self.rect("^All Plug-ins$")[2] + 120, (bar[1] + bar[3]) / 2))
        press(0x11, 0x41)
        press(0x08)
        write(words)
        self.settle()

    def find_installed(self, name):
        self.page("Installed")
        self.push("^All$")
        self.search(name)

    def install(self, name, plugin, asks):
        """With the button of its card. Whether it is there, and was asked about when it has to be."""
        self.page("All Plug-ins")
        self.push(f"^Install {name}$")
        if asks:
            self.allow(name, plugin)
        there = until(lambda: current(self.bae, plugin, "1.0.0"), 60, None)
        self.settle()
        self.bae.shot(f"installed {name}")
        self.results.add(bool(there), f"{name} is installed from the market")

    def allow(self, name, plugin, previous=None):
        asked = until(lambda: self.rects("^Allow and Install$"), 40, None)
        self.settle()
        self.bae.shot(f"asked about {name}")
        self.results.add(bool(asked) and current(self.bae, plugin, previous), f"{name}: nothing changes before approval")
        if plugin == "com.example.paint":
            title = self.rects(r"^(AE Plug-in|AE 插件)$")
            self.results.add(bool(title), f"{name}: the approval dialog is titled AE Plug-in")
        assert asked and self.push("^Allow and Install$"), f"no approval dialog for {name}"

    def from_file(self, name, plugin, file, version="1.0.0", previous=None, asks=True):
        self.page("Installed")
        self.push("^(Install from File|从文件安装)")
        dialog = until(self.bae.dialog, 30, None)
        assert dialog, "no window for the file"
        time.sleep(1.5)
        write(file)
        time.sleep(0.5)
        press(0x0D)
        if asks:
            self.allow(name, plugin, previous)
        there = until(lambda: current(self.bae, plugin, version, previous), 60, None)
        self.settle()
        self.bae.shot(f"installed {name}")
        self.results.add(bool(there), f"{name} {version} is installed from a file")

    def rollback(self, name, plugin):
        self.find_installed(name)
        self.bae.shot(f"before going back {name}")
        clicked = self.push(r"^Go Back to 1\.0\.0 " + re.escape(name) + "$")
        back = clicked and until(lambda: current(self.bae, plugin, "1.0.0", "1.1.0"), 45, None)
        self.results.add(bool(back), f"{name} goes back to 1.0.0, keeping 1.1.0")
        self.search("")
        self.close_market()

    def remove(self, name, plugin):
        """While it is in use. Windows does not let go of a file somebody has: its folder has to go all the same."""
        self.find_installed(name)
        assert self.push(f"^Remove\\.\\.\\. {name}$"), name
        assert self.push(f"^Remove {name}$"), name
        gone = until(lambda: current(self.bae, plugin, None), 40, None)
        self.settle()
        self.bae.shot(f"removed {name}")
        self.search("")
        self.results.add(bool(gone), f"{name} is removed while it is in use")


def skin(d, r):
    before = seen(NIGHT)
    d.install("Night Harbor", "org.bae.night-harbor", False)
    d.push("^Wear It Night Harbor$")
    worn = until(lambda: seen(NIGHT) > before + 100_000, 30, None)
    d.settle()
    d.bae.shot("worn")
    r.add(bool(worn), f"the interface wears it at once: {before} to {seen(NIGHT)} points of its color")
    d.close_market()
    d.settle()
    d.bae.shot("Night Harbor")
    d.remove("Night Harbor", "org.bae.night-harbor")
    off = until(lambda: seen(NIGHT) < before + 2_000, 30, None)
    r.add(bool(off), f"without it the interface is as it comes: {seen(NIGHT)}")
    d.bae.shot("without the skin")


def font(d, r, update):
    white = lambda: many(viewer(d), (255, 255, 255), 40)  # noqa: E731
    d.close_market()
    d.settle()
    missing = viewer(d)
    d.bae.shot("before the font")
    d.install("Signal Dots", "org.bae.signal-dots", False)
    d.close_market()

    def other():
        """How much of the picture is another one: a text in dots is not one in lines. (Not the frame around a layer.)"""
        from PIL import ImageChops

        now = viewer(d)
        apart = ImageChops.difference(now.convert("L"), missing.convert("L")).point(lambda v: 255 if v > 60 else 0)
        return apart.histogram()[255]

    drawn = until(lambda: other() > 5_000, 60, None)
    d.settle()
    d.bae.shot("the font in a text")
    r.add(bool(drawn), f"a text that has the font is drawn with it at once: {other()} points are others, {white()} are white")
    def loaded(version):
        path = str(ask(d, FONT_FILE)).replace("\\", "/")
        return f"/org.bae.signal-dots/{version}/" in path

    r.add(loaded("1.0.0"), "the active font comes from 1.0.0")
    d.from_file("Signal Dots", "org.bae.signal-dots", update, "1.1.0", "1.0.0", asks=False)
    d.close_market()
    r.add(bool(until(lambda: loaded("1.1.0"), 40, None)), "the active font comes from 1.1.0")
    d.bae.shot("the new font")
    d.rollback("Signal Dots", "org.bae.signal-dots")
    r.add(bool(until(lambda: loaded("1.0.0"), 40, None)), "the active font comes from 1.0.0 again")
    d.bae.shot("the earlier font")
    d.remove("Signal Dots", "org.bae.signal-dots")
    d.close_market()
    back = until(lambda: other() < 2_500, 60, None)
    d.bae.shot("without the font")
    r.add(bool(back), f"without it the text is drawn as before, with another font: {other()}")


def script(d, r):
    d.install("Quick Rename", "org.bae.quick-rename", True)
    d.script(SELECT % "true")
    # (The Window menu is longer than the screen, and it is at its end.)
    d.push("^Open Quick Rename$")
    d.close_market()
    button = until(lambda: d.rects("^Rename$"), 40, None)
    d.settle()
    d.bae.shot("the script panel")
    r.add(bool(button), "the panel of the script opens from its card")
    before = ask(d, NAMES)
    if button:
        d.hand.click(d.middle("^Rename$"))
        until(lambda: ask(d, NAMES) != before, 30, None)
    d.bae.shot("renamed")
    r.add(ask(d, NAMES) == "Layer 01,Layer 02", f"its button works: {before} to {ask(d, NAMES)}")
    d.remove("Quick Rename", "org.bae.quick-rename")
    d.close_market()


def extension(d, r, file):
    d.from_file("Test Page", "com.example.page", file)
    d.close_market()
    before = seen(PAGE)
    d.menu("Window", "Extensions", "Cover one")
    drawn = until(lambda: seen(PAGE) > before + 20_000, 60, None)
    d.settle()
    d.bae.shot("the extension")
    r.add(bool(drawn), f"its page is in Window > Extensions, and is drawn: {seen(PAGE)}")
    d.remove("Test Page", "com.example.page")
    d.close_market()
    gone = until(lambda: seen(PAGE) < before + 500, 30, None)
    said = until(lambda: d.rects("^The extension of this panel is not installed any more"), 20, None)
    d.bae.shot("without the extension")
    r.add(bool(gone) and bool(said), f"the page goes with it, and its panel says why: {seen(PAGE)}")


def effect(d, r, file, update):
    d.from_file("Test Paint", "com.example.paint", file)
    d.close_market()
    d.script(SELECT % "false")
    d.script('var c = app.project.activeItem; c.layer(c.numLayers).selected = true; 1')
    d.settle()
    listed = None
    for _ in range(12):
        try:
            d.menu("Effect", CATEGORY, "Test Paint")
            listed = True
            break
        except AssertionError:
            for _ in range(4):
                press(0x1B)
                time.sleep(0.3)
            time.sleep(5)
    paint = until(lambda: many(viewer(d), PAINT, 6) > 5_000, 60, None)
    d.settle()
    d.bae.shot("the plug-in on a layer")
    r.add(bool(listed), "the effect of the plug-in is in the Effect menu, nothing was started again")
    r.add(bool(paint), f"it draws: {many(viewer(d), PAINT, 6)}")
    d.from_file("Test Paint", "com.example.paint", update, "1.1.0", "1.0.0")
    d.close_market()
    cyan = until(lambda: many(viewer(d), CYAN, 6) > 5_000, 60, None)
    d.bae.shot("the new plug-in")
    r.add(bool(cyan), "1.1.0 draws cyan on the same layer")
    d.rollback("Test Paint", "com.example.paint")
    back = until(lambda: many(viewer(d), PAINT, 6) > 5_000, 60, None)
    d.bae.shot("the earlier plug-in")
    r.add(bool(back), "1.0.0 draws magenta again")
    for enabled in (False, True):
        d.find_installed("Test Paint")
        assert d.push("^Enabled Test Paint$")
        d.search("")
        d.close_market()
        state = "enabled" if enabled else "disabled"
        changed = until(lambda: (many(viewer(d), PAINT, 6) > 5_000) == enabled, 60, None)
        d.bae.shot(f"plug-in {state}")
        r.add(bool(changed) and current(d.bae, "com.example.paint", "1.0.0"), f"Test Paint {state} on the same layer")
    d.remove("Test Paint", "com.example.paint")
    d.close_market()
    gone = until(lambda: max(many(viewer(d), color, 6) for color in (PAINT, CYAN)) < 100, 60, None)
    d.bae.shot("without the plug-in")
    r.add(bool(gone), f"without it the layer is drawn without the effect: {many(viewer(d), PAINT, 6)}")
    print("left to be deleted later:", [p.name for p in Path(d.bae.home, "plugins").glob(".old-*")], flush=True)


def list_of_all(d, r):
    """What is installed, by kinds."""
    d.page("All Plug-ins")
    names = d.names(r"^(Picture|Animation|Text and graphics|Templates|For After Effects|Interface|Tools and connections)$")
    d.bae.shot("the market by kinds")
    r.add(len(names) == 7, f"the left side has the kinds: {sorted(names)}")
    d.page("Installed")
    d.push("^All$")
    d.settle()
    d.bae.shot("what is installed")
    headings = r"^(Effect|Animation preset|Project template)$"
    heads = d.names(headings)
    for _ in range(10):
        if len(heads) >= 2:
            break
        d.hand.wheel(d.cards(), -3)
        d.settle()
        heads.update(d.names(headings))
    r.add(len(heads) >= 2, f"what is installed is in sections: {sorted(heads)}")
    d.close_market()


def controls(d, r):
    """Find one row, pin and unpin it, then use the ordering menu."""
    d.page("Installed")
    d.push("^All$")
    choices = sorted(d.names("^Enabled .+"))
    assert choices, "no installed plug-ins"
    name = choices[0].removeprefix("Enabled ")
    d.search(name)
    row = re.escape(name) + "$"
    enabled = d.rect("^Enabled " + row)
    r.add(d.names("^Enabled .+") == {choices[0]}, f"searched for {name} among installed plug-ins")
    d.hand.go((enabled[0] + 3, enabled[1] + 3))
    d.settle()
    d.push("^Keep at the Top " + row)
    pinned = "^Not at the Top Any More " + row
    r.add(bool(d.rects(pinned)), f"{name} is pinned")
    d.bae.shot("pinned and found")
    d.push(pinned)
    d.search("")
    d.hand.click(d.middle("^By Name$"))
    d.settle()
    d.hand.click(d.middle("^Newest First$"))
    d.settle()
    r.add(bool(d.rects("^Newest First$")), "installed plug-ins are ordered by time")
    d.bae.shot("newest first")
    d.close_market()


def details(d, r):
    d.page("All Plug-ins")
    d.search("Signal Dots")
    d.bae.shot("the card")
    assert d.push("^Signal Dots$")
    d.settle()
    d.bae.shot("languages")
    r.add(bool(d.rects("^Languages$")), "the details list the languages")
    # Back is fixed above the scrollable cards.
    d.hand.click(d.middle("^Back$"))
    assert until(lambda: not d.rects("^Languages$"), 20, None), "the details did not close"
    d.search("")
    d.close_market()


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    exe, out = (os.path.abspath(a) for a in sys.argv[1:3])
    results, work = Results(), os.path.join(out, "made")
    shutil.rmtree(work, ignore_errors=True)
    page, paint = os.path.join(work, "page"), os.path.join(work, "paint")
    made = extension_pages.make(os.path.join(work, "home"), {"one": PAGE}, extension_pages.FIELD, 360)
    shutil.copytree(made, os.path.join(page, "extension"))
    packer = os.path.join(work, "packer")
    panel = MANIFEST.format(id="page", name="Test Page", more='[[ae_extension]]\nid = "page"\nname = "Test Page"\nfolder = "extension"\n')
    page_file = package(exe, packer, page, panel)
    native = MANIFEST.format(id="paint", name="Test Paint", more='platforms = ["windows-x86_64"]\n[[ae_plugin]]\nid = "paint"\nname = "Test Paint"\nwindows = "windows"\n')
    paints = []
    for version, color in [("1.0.0", PAINT), ("1.1.0", CYAN)]:
        plug_in("Test Paint", color, os.path.join(paint, "windows", "TestPaint.aex"))
        paints.append(package(exe, packer, paint, native.replace("1.0.0", version)))
    dots = shutil.copytree(Path(HERE).parents[1] / "plugins/market/signal-dots", Path(work, "signal-dots"))
    manifest = (dots / "bae-plugin.toml").read_text(encoding="utf-8")
    font_file = package(exe, packer, dots, manifest.replace('version = "1.0.0"', 'version = "1.1.0"'))
    bae = Bae(exe, out, SETTINGS)
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        d = Person(bae, os.path.join(out, "picture.png"), results)
        print("comp:", d.script(COMP)[:200], flush=True)
        d.settle()
        parts = [list_of_all, skin, lambda d, r: font(d, r, font_file), script,
                 lambda d, r: extension(d, r, page_file), lambda d, r: effect(d, r, *paints), controls, details]
        for part in parts:
            try:
                part(d, results)
            except Exception as error:  # (The next kind is another matter.)
                bae.shot("stopped")
                results.add(False, f"{getattr(part, '__name__', 'part')}: {type(error).__name__} {str(error)[:300]}")
                if bae.process.poll() is not None:
                    raise
                for _ in range(4):
                    press(0x1B)
                    time.sleep(0.3)
                try:
                    d.close_market()
                except AssertionError:
                    pass
        results.add(bae.process.poll() is None, "BAE still runs")
    except BaseException:
        bae.shot("stopped")
        bae.process.kill()
        raise
    results.end(bae)


if __name__ == "__main__":
    main()
