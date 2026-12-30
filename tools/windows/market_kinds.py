"""The newer kinds of the plug-in market in the real window: a skin, a font, a script panel, an extension panel, a plug-in
for After Effects (Windows).

    python tools/windows/market_kinds.py path/to/bae.exe out_folder [project]

Each is installed with clicks, is where the market says, works at once, and goes with a click while it is in use: the skin is
worn, the font is in a text, the page is open, the effect is on a layer. The first three are in the catalog that BAE came
with, the last two are made here and installed from a file. Needs rustc for the plug-in (test_plug_in.rs). Takes the keyboard
and the pointer: only for a computer nobody uses.
"""

import glob
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import extension_pages  # noqa: E402
from bae_window import Bae, Results, press, until, write  # noqa: E402
from own_folders import CATEGORY, plug_in  # noqa: E402
from plugin_market import Market, installed, viewer  # noqa: E402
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
    with open(os.path.join(folder, "LICENSE"), "w", encoding="utf-8") as file:
        file.write("MIT License")
    to = os.path.join(os.path.dirname(folder), "packed")
    os.makedirs(to, exist_ok=True)
    done = subprocess.run([exe, "plugin", "pack", folder, "-o", to, "--json"], env={**os.environ, "BAE_HOME": home}, capture_output=True, text=True,
                          encoding="utf-8", errors="replace")
    print("pack:", done.stdout[:300], done.stderr[:300], flush=True)
    return glob.glob(os.path.join(to, os.path.basename(folder) + "*.baeplugin")) or glob.glob(os.path.join(to, "*" + os.path.basename(folder) + "*.baeplugin"))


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
        self.push(f"^{name}$")
        self.settle()

    def install(self, name, plugin, asks):
        """With the button of its card. Whether it is there, and was asked about when it has to be."""
        self.page("All Plug-ins")
        self.push(f"^Install {name}$")
        if asks:
            self.allow(name, plugin)
        there = until(lambda: installed(self.bae, plugin), 60, None)
        self.settle()
        self.bae.shot(f"installed {name}")
        self.results.add(bool(there), f"{name} is installed from the market")

    def allow(self, name, plugin):
        asked = until(lambda: self.rects("^Allow and Install$"), 40, None)
        self.settle()
        self.bae.shot(f"asked about {name}")
        self.results.add(bool(asked) and not installed(self.bae, plugin), f"{name}: it is asked about before it is installed")
        self.push("^Allow and Install$")

    def from_file(self, name, plugin, file):
        self.page("Installed")
        self.push("^(Install from File|从文件安装)")
        dialog = until(self.bae.dialog, 30, None)
        assert dialog, "no window for the file"
        time.sleep(1.5)
        write(file)
        time.sleep(0.5)
        press(0x0D)
        self.allow(name, plugin)
        there = until(lambda: installed(self.bae, plugin), 60, None)
        self.settle()
        self.bae.shot(f"installed {name}")
        self.results.add(bool(there), f"{name} is installed from a file")

    def remove(self, name, plugin):
        """While it is in use. Windows does not let go of a file somebody has: its folder has to go all the same."""
        self.page("Installed")
        # (It opens where most are. That is not where this one is.)
        self.push("^All$")
        self.push(f"^Remove\\.\\.\\. {name}$")
        self.push(f"^Remove {name}$")
        gone = until(lambda: not installed(self.bae, plugin), 40, None)
        self.settle()
        self.bae.shot(f"removed {name}")
        self.results.add(bool(gone), f"{name} is removed while it is in use")


def skin(d, r):
    before = seen(NIGHT)
    d.install("Night Harbor", "org.bae.night-harbor", False)
    d.push("^Wear It Night Harbor$")
    worn = until(lambda: seen(NIGHT) > before + 100_000, 30, None)
    d.settle()
    d.bae.shot("worn")
    r.add(bool(worn), f"the interface wears it at once: {before} to {seen(NIGHT)} points of its color")
    d.remove("Night Harbor", "org.bae.night-harbor")
    off = until(lambda: seen(NIGHT) < before + 2_000, 30, None)
    r.add(bool(off), f"without it the interface is as it comes: {seen(NIGHT)}")


def font(d, r):
    white = lambda: many(viewer(d), (255, 255, 255), 40)  # noqa: E731
    d.close_market()
    d.settle()
    missing = viewer(d)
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
    said = ask(d, 'var c = app.project.activeItem; for (var i = 1; i <= c.numLayers; i++) if (c.layer(i).name == "Text") c.layer(i).selected = true; app.fonts ? String(app.fonts.getFontsByPostScriptName("SignalDots-Bold").length) : "none"')
    print("the script knows it:", said, flush=True)
    d.settle()
    d.bae.shot("the font in the panel")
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
        d.push("^Rename$")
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
    gone = until(lambda: seen(PAGE) < before + 500, 30, None)
    said = until(lambda: d.rects("^The extension of this panel is not installed any more"), 20, None)
    d.bae.shot("without the extension")
    r.add(bool(gone) and bool(said), f"the page goes with it, and its panel says why: {seen(PAGE)}")
    d.close_market()


def effect(d, r, file):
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
    d.remove("Test Paint", "com.example.paint")
    d.close_market()
    gone = until(lambda: many(viewer(d), PAINT, 6) < 100, 60, None)
    d.bae.shot("without the plug-in")
    r.add(bool(gone), f"without it the layer is drawn without the effect: {many(viewer(d), PAINT, 6)}")
    left = glob.glob(os.path.join(d.bae.home, "**", ".old-*"), recursive=True)
    print("left to be deleted later:", left, flush=True)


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
    heads = d.names(r"^(Effect|Animation preset|Project template)$")
    r.add(len(heads) >= 2, f"what is installed is in sections: {sorted(heads)}")
    d.close_market()


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    exe, out = (os.path.abspath(a) for a in sys.argv[1:3])
    results, work = Results(), os.path.join(out, "made")
    shutil.rmtree(work, ignore_errors=True)
    page, paint = os.path.join(work, "page"), os.path.join(work, "paint")
    made = extension_pages.make(os.path.join(work, "home"), {"one": PAGE}, extension_pages.FIELD, 360)
    shutil.copytree(made, os.path.join(page, "extension"))
    plug_in("Test Paint", PAINT, os.path.join(paint, "windows", "TestPaint.aex"))
    packer = os.path.join(work, "packer")
    files = [
        package(exe, packer, page, MANIFEST.format(id="page", name="Test Page", more='[[ae_extension]]\nid = "page"\nname = "Test Page"\nfolder = "extension"\n')),
        package(exe, packer, paint, MANIFEST.format(id="paint", name="Test Paint", more='platforms = ["windows-x86_64"]\n[[ae_plugin]]\nid = "paint"\nname = "Test Paint"\nwindows = "windows"\n')),
    ]
    results.add(all(files), f"both are packed: {[os.path.basename(f) for one in files for f in one]}")
    bae = Bae(exe, out, SETTINGS)
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        d = Person(bae, os.path.join(out, "picture.png"), results)
        print("comp:", d.script(COMP)[:200], flush=True)
        d.settle()
        parts = [list_of_all, skin, font, script]
        parts += [lambda d, r: extension(d, r, files[0][0])] if files[0] else []
        parts += [lambda d, r: effect(d, r, files[1][0])] if files[1] else []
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
