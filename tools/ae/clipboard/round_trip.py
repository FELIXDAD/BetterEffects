r"""Layers from After Effects to BAE and back, as a person does it (Windows).

    python round_trip.py path\to\bae.exe out_folder [--ae ...\AfterFX.exe]

Starts an After Effects and a BAE of its own (needs AE closed), copies ten kinds of layers in AE, presses
Ctrl+V in BAE's window, sends them back with Ctrl+Alt+Shift+A, and compares: the picture of each (AE's,
BAE's, AE's again) and every property AE's scripts can read. Then what BAE says where it cannot be done.
Takes the keyboard, the mouse and the clipboard: only while nobody uses the computer. Needs Pillow, and
tools\windows\bae_window.py beside it or in the repository.
"""

import argparse
import base64
import io
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[1] / "windows")]
import clipboard as clip  # noqa: E402
from bae_window import CTRL, HOME_NEW_PROJECT, PLACES, SHIFT, C, Results, U, W, click, press, start, until  # noqa: E402

ALT = 0x12
TEN = ["Solid", "Animated", "Text", "Shape", "Still", "Film", "Precomp", "Null", "Adjustment", "Camera", "Light"]
TIMES = [0, 0.52, 1, 2]


class Ae:
    """An After Effects of this test's, that runs scripts."""

    def __init__(self, exe, folder, desk):
        self.exe, self.folder, self.desk, self.n = exe, folder, desk, 0
        if os.environ.get("AE_IS_OPEN"):  # Whoever starts this has opened one for it.
            return
        if clip.running():
            sys.exit("After Effects is open: not this test's")
        subprocess.Popen([exe])
        until(lambda: clip.Ae.window(None), 120, "After Effects")
        time.sleep(12)

    def run(self, body, wait=60):
        """What `body` puts into `r`."""
        self.n += 1
        name, d = f"run-{self.n}", self.folder.as_posix()
        (self.folder / f"{name}.jsx").write_text(
            "(function(){var r='';try{" + body + "}catch(e){r='! '+e.message+' (line '+e.line+')';}"
            f"var f=new File('{d}/{name}.part');f.encoding='UTF-8';f.open('w');f.write(String(r));f.close();f.rename('{name}.txt');}})();",
            encoding="utf-8-sig")
        subprocess.Popen([self.exe, "-so", f"$.evalFile('{d}/{name}.jsx')"])
        end, said = time.time() + wait, self.folder / f"{name}.txt"
        while time.time() < end:
            if said.exists():
                text = said.read_text(encoding="utf-8-sig")
                if text.startswith("! "):
                    print("in After Effects:", text, flush=True)
                return text
            time.sleep(0.01)
        print("After Effects does not answer", flush=True)
        return None

    def select(self, names, copy=True):
        """Selects these layers of the scene, in this order, and copies them."""
        body = "for(var i=1;i<=BAE_SCENE.numLayers;i++)BAE_SCENE.layer(i).selected=false;"
        body += "".join(f"BAE_SCENE.layer({json.dumps(n)}).selected=true;" for n in names)
        return self.run("BAE_SCENE.openInViewer();" + body + ("app.findMenuCommandId('Copy');app.executeCommand(19);" if copy else ""))

    def pictures(self, comp, name):
        """Its frames at TIMES."""
        d = self.folder.as_posix()
        self.run("".join(f"{comp}.saveFrameToPng({t},new File('{d}/{name}-{i}.png'));" for i, t in enumerate(TIMES)))
        files = [self.folder / f"{name}-{i}.png" for i in range(len(TIMES))]
        until(lambda: all(f.exists() and f.stat().st_size for f in files), 30, f"pictures of {name}")
        return [picture(f.read_bytes()) for f in files]

    def told(self, comp):
        return {json.loads(layer[".name"]): layer for layer in json.loads(self.run(f"r=BAE_TELL({comp});"))}

    def dialogs(self):
        found = []

        def each(window, _):
            name = C.create_unicode_buffer(64)
            U.GetClassNameW(window, name, 64)
            if name.value == "#32770" and U.IsWindowVisible(window) and clip.program(window).lower() == "afterfx.exe":
                found.append(window)
            return True
        U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0)
        return found

    def close_dialogs(self):
        for window in self.dialogs():
            U.SwitchToThisWindow(window, True)
            time.sleep(0.5)
            press(0x0D)
            time.sleep(0.5)

    def end(self):
        self.run("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.scheduleTask('app.quit()',500,false);")
        until(lambda: not clip.running(), 60, "end of After Effects")


def picture(data):
    from PIL import Image
    return Image.open(io.BytesIO(data)).convert("RGBA")


def difference(one, two, straight=False):
    """The mean and the greatest difference of two pictures, of 255, over black. AE's have their colors
    multiplied by the alpha; `straight`: those of `two` are not."""
    from PIL import Image, ImageChops, ImageStat
    if one.size != two.size:
        return 255, 255
    if straight:
        two = Image.alpha_composite(Image.new("RGBA", two.size, (0, 0, 0, 255)), two)
    off = ImageChops.difference(one.convert("RGB"), two.convert("RGB"))
    return round(max(ImageStat.Stat(off).mean), 3), max(high for _, high in off.getextrema())


def compare(first, second):
    """What is not the same of two layers: [(what, one, other)]."""
    keys = sorted(set(first) | set(second))
    return [(k, first.get(k), second.get(k)) for k in keys if first.get(k) != second.get(k)]


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("bae")
    ask.add_argument("out", type=Path)
    ask.add_argument("--ae", default=clip.AE)
    a = ask.parse_args()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    for f in out.glob("*.*"):
        f.unlink()
    clip.material(out)
    os.environ["BAE_LANG"] = "zh"
    results, desk = Results(), clip.Desk()
    users, _ = desk.read(illustrator_too=False)
    users = [(n, d) for n, d in users if d is not None and clip.number_of(n) not in clip.MADE]
    clip.keep(out / "users", users)  # (`clipboard.py put-back --out`, where this is cut off.)
    ae, bae = Ae(a.ae, out, desk), None

    def log():
        return Path(bae.log.name).read_text(encoding="utf-8", errors="replace")

    def says(text, why, act):
        """`act`, and BAE says `text` for it."""
        before = len(log())
        act()
        found = until(lambda: text in log()[before:], 40, None)
        results.add(found, f"{why}: “{text}”")

    def paste():
        bae.front()
        click(*bae.at(PLACES["the timeline"]))
        time.sleep(0.4)
        press(CTRL, ord("V"))

    try:
        d = out.as_posix()
        bae = start(a.bae, str(out / "bae"))
        bae.prepared()
        # (Keys go nowhere while the welcome page is there.)
        bae.front()
        click(*bae.at_points(HOME_NEW_PROJECT))
        time.sleep(4)
        bae.tool("script_run", source='app.project.items.addComp("Here", 320, 180, 1, 4, 25).openInViewer(); 1')
        time.sleep(2)
        # Not saved, never was, and no comp is open.
        ae.run(f"$.evalFile('{(HERE / 'tell.jsx').as_posix()}');$.global.BAE_CLIP={{dir:'{d}',does:'build'}};$.evalFile('{(HERE / 'in_ae.jsx').as_posix()}');")
        ae.run("BAE_SCENE.layer('Sound').remove();")
        first, seen = ae.told("BAE_SCENE"), ae.pictures("BAE_SCENE", "ae")

        # From After Effects.
        ae.select(TEN)
        state = "r=[app.project.dirty,app.project.revision,app.project.file].join();"
        before, there = ae.run(state), bae.layers()
        began = time.time()
        paste()
        while len(bae.layers()) < len(there) + len(TEN) and time.time() < began + 30:
            time.sleep(0.02)
        took = time.time() - began
        results.add(U.GetForegroundWindow() == bae.window, "BAE stays in front")
        now = [p for p in bae.layers() if p not in there and "/here/layers/" in p.lower()]
        results.add(len(now) == len(TEN), f"{len(now)} of {len(TEN)} layers are in BAE, {took * 1000:.0f} ms after the keys")
        results.add(ae.run(state) == before, f"the AE project is as it was: {before}")
        time.sleep(2)
        bae.shot("pasted")
        press(0x1B)
        comp = next(c for c in bae.comps() if c.lower().endswith("/here"))
        for t, one in zip(TIMES, seen):
            got = bae.ask("tools/call", {"name": "render_frame", "arguments": {"comp": comp, "frame": round(t * 25), "scale": 1.0}})
            image = next((c for c in got.get("result", got).get("content", []) if c.get("type") == "image"), None)
            if not image:
                results.add(False, f"BAE's picture at {t} s: {json.dumps(got)[:200]}")
                continue
            data = base64.b64decode(image["data"])
            (out / f"bae-{t}.png").write_bytes(data)
            mean, most = difference(one, picture(data), straight=True)
            results.add(mean < 0.6, f"the picture at {t} s in BAE: {mean} on average, {most} at most")

        # And back, above the layer that is selected there.
        ae.run("var c=app.project.items.addComp('Back',320,180,1,4,25);$.global.BACK=c;c.layers.addNull().name='under';"
               "c.layers.addNull().name='over';c.layer('over').selected=false;c.layer('under').selected=true;c.openInViewer();")
        items = ae.run("r=app.project.numItems;")
        bae.front()
        click(*bae.at(PLACES["the timeline"]))
        press(CTRL, ord("A"))
        time.sleep(0.5)
        before = len(log())
        press(CTRL, ALT, SHIFT, ord("A"))
        done = until(lambda: "copied to After Effects:" in log()[before:], 40, "copy to After Effects")
        print(re.findall(r"copied to After Effects: .*", log()[before:]) if done else log()[before:][-800:], flush=True)
        time.sleep(1)
        order = ae.run("var o=[];for(var i=1;i<=BACK.numLayers;i++)o.push(BACK.layer(i).name);r=o.join('|');")
        results.add(order == "|".join(["over", *TEN, "under"]), f"in the comp in AE: {order}")
        print("items before and after:", items, ae.run("r=app.project.numItems;"), flush=True)
        second = ae.told("BACK")
        for name in TEN:
            off = compare(first[name], second.get(name, {}))
            results.add(not off, f"{name}: {len(first[name])} values, {len(off)} not the same")
            for what, one, two in off[:12]:
                print("   ", what, "|", one, "->", two, flush=True)
        ae.run("BACK.layer('over').enabled=false;BACK.layer('under').enabled=false;")
        for t, one, two in zip(TIMES, seen, ae.pictures("BACK", "back")):
            mean, most = difference(one, two)
            results.add(mean < 0.6, f"the picture at {t} s back in AE: {mean} on average, {most} at most")
        ae.run("app.executeCommand(16);app.executeCommand(16);app.executeCommand(16);")
        left = ae.run("r=BACK.numLayers+' '+app.project.numItems;")
        results.add(left == f"2 {items}", f"undone in AE: {left}, before {items} items")

        # What cannot be done is said.
        ae.select(["Solid", "Text"])
        ae.select(["Animated"], copy=False)
        says("AE 里的选择变了", "another selection", paste)
        ae.select(["Solid"])
        ae.select([], copy=False)
        says("没有选中图层", "no selection", paste)
        ae.select(["Solid"])
        subprocess.Popen([a.ae, "-so", "alert('BAE test')"])
        until(ae.dialogs, 10, "dialog in After Effects")
        says("对话框", "a dialog is open", paste)
        ae.close_dialogs()
        ae.run("var c=app.project.items.addComp('Long',640,360,1,120,25);var s=c.layers.addSolid([1,0,0],'x',640,360,1);"
               "s.property('ADBE Effect Parade').addProperty('ADBE Fractal Noise');var q=app.project.renderQueue.items.add(c);"
               f"q.outputModule(1).file=new File('{d}/long');app.scheduleTask('app.project.renderQueue.render()',1500,false);")
        time.sleep(4)
        says("After Effects", "it is rendering", paste)
        print("said:", re.findall(r"After Effects [^\n]*", log())[-1:], flush=True)
        ended = until(lambda: ae.run("r='x';", 5), 240, "end of the render")
        print("the render ended:", bool(ended), flush=True)
        ae.close_dialogs()
        ae.select(["Solid"])
        ae.run("BAE_SCENE.remove();for(var i=app.project.numItems;i>0;i--)if(app.project.item(i) instanceof CompItem)app.project.item(i).remove();")
        says("没有打开合成", "no comp is open", paste)
        ae.end()
        says("没有打开", "After Effects is closed", lambda: (bae.front(), press(CTRL, ord("A")), press(CTRL, ALT, SHIFT, ord("A"))))
    finally:
        if clip.running():
            ae.close_dialogs()
            ae.end()
        desk.put(users)
        shutil.rmtree(out / "users", ignore_errors=True)
        print("the user's clipboard is back:", [n for n, _ in users], "After Effects runs:", clip.running(), flush=True)
    results.end(bae)


if __name__ == "__main__":
    main()
