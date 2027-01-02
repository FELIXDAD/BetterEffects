r"""Layers from After Effects to BAE and back, as a person does it (Windows).

    python round_trip.py path\to\bae.exe out_folder [--ae ...\AfterFX.exe]

Starts an After Effects and a BAE of its own (another AE may be open: BAE has to ask the one that
copied then), copies eleven layers in AE, presses
Ctrl+V in BAE's window, sends them back with Alt+Shift+E, and compares: the picture of each (AE's,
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
from bae_window import CTRL, HOME_NEW_PROJECT, PLACES, SHIFT, C, K, Results, U, W, click, press, start, until  # noqa: E402

ALT = 0x12
# The topmost first: AE and BAE paste layers in the order they were selected in.
TEN = ["Light", "Camera", "Adjustment", "Null", "Precomp", "Film", "Still", "Shape", "Text", "Animated", "Solid"]
TIMES = [0, 0.52, 1, 2]
PICTURES_AND_FILES = {2, 8, 15, 17}


class Ae:
    """An After Effects of this test's, that runs scripts."""

    def __init__(self, folder, process):
        self.folder, self.process = folder, process

    @staticmethod
    def open(exe, folder):
        """Starts one, beside those that are open, and gives its process."""
        folder.mkdir(parents=True)
        script = f"$.global.BAE_TURNS='{folder.as_posix()}';$.evalFile('{(HERE / 'turns.jsx').as_posix()}');"
        pid = subprocess.Popen([exe, "-m", "-so", script]).pid
        (folder / "process.txt").write_text(str(pid), encoding="ascii")
        return pid

    def windows(self, others=False):
        """Its main windows, or those of the others, the topmost first."""
        return [w for w in windows("AE_CApplication") if (process_of(w) == self.process) != others]

    def run(self, body, wait=60):
        """What `body` puts into `r`; without `wait` it is only begun."""
        # (Whoever started it may have had it run some.)
        turn = 1 + max([int(f.stem[4:]) for f in self.folder.glob("run-*.jsx")], default=0)
        name, d = f"run-{turn}", self.folder.as_posix()
        part = self.folder / f"{name}.tmp"
        part.write_text(
            "(function(){var r='';try{" + body + "}catch(e){r='! '+e.message+' (line '+e.line+')';}"
            f"var f=new File('{d}/{name}.part');f.encoding='UTF-8';f.open('w');f.write(String(r));f.close();f.rename('{name}.txt');}})();",
            encoding="utf-8-sig")
        part.rename(self.folder / f"{name}.jsx")
        if not wait:
            return None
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

    def front(self):
        """Windows keeps a program from taking the front of another one, unless it has its input."""
        window, me = self.windows()[0], K.GetCurrentThreadId()
        for _ in range(20):
            now = U.GetForegroundWindow()
            if process_of(now) == self.process:
                return True
            others = {U.GetWindowThreadProcessId(W.HWND(w), None) for w in (now, window) if w} - {0, me}
            for thread in others:
                U.AttachThreadInput(me, thread, True)
            U.BringWindowToTop(W.HWND(window))
            U.SetForegroundWindow(W.HWND(window))
            for thread in others:
                U.AttachThreadInput(me, thread, False)
            time.sleep(0.5)
        return False

    def press(self, *keys):
        """Presses them in its window, and nowhere else."""
        there = self.front()
        if there:
            press(*keys)
        return there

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
        return [w for w in windows("#32770") if process_of(w) == self.process]

    def close_dialogs(self):
        for window in self.dialogs():
            U.SwitchToThisWindow(window, True)
            time.sleep(0.5)
            press(0x0D)
            time.sleep(0.5)

    def end(self):
        """As with the x of its window: `app.quit()` does nothing in a script that comes again and again."""
        self.close_dialogs()
        self.run("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.exitAfterLaunchAndEval=true;")
        time.sleep(1.5)
        for _ in range(5):
            for window in self.windows()[:1]:
                U.PostMessageW(window, 0x10, 0, 0)
            if until(lambda: self.process not in processes(), 10, None):
                return
        print("After Effects does not end: close it by hand", flush=True)


def process_of(window):
    process = W.DWORD()
    U.GetWindowThreadProcessId(window, C.byref(process))
    return process.value


def windows(kind):
    """Those there are of a class that begins so, the topmost first."""
    found = []

    def each(window, _):
        name = C.create_unicode_buffer(64)
        U.GetClassNameW(window, name, 64)
        if name.value.startswith(kind) and U.IsWindowVisible(window):
            found.append(window)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0)
    return found


def processes():
    """The After Effects that run."""
    out = subprocess.run(["tasklist", "/fi", "imagename eq AfterFX.exe", "/fo", "csv", "/nh"],
                         capture_output=True, text=True, errors="replace", creationflags=0x08000000).stdout
    return [int(line.split('","')[1]) for line in out.splitlines() if line.lower().startswith('"afterfx.exe')]


def below(window, other):
    """Puts a window under another one, without either coming to the front."""
    U.SetWindowPos(W.HWND(window), W.HWND(other), 0, 0, 0, 0, 0x13)
    time.sleep(0.5)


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
    ask.add_argument("--reference", type=Path, help="reuse the original ae-0.png to ae-3.png from a previous run")
    ask.add_argument("--process", type=int, help="of the After Effects that `Ae.open` has started in <out>-ae")
    ask.add_argument("--which", action="store_true", help="see which one gets a script where another is open: that one may")
    a = ask.parse_args()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        sys.exit("use a new empty output folder")
    talk = out.with_name(out.name + "-ae")
    if a.process:
        mark = talk / "process.txt"
        if not mark.is_file() or mark.read_text(encoding="ascii") != str(a.process) or a.process not in processes():
            sys.exit("no matching After Effects started by this test")
    elif talk.exists():
        sys.exit("use a new output folder without an existing -ae folder")
    seen = None
    if a.reference:
        seen = [picture((a.reference / f"ae-{i}.png").read_bytes()) for i in range(len(TIMES))]
    clip.material(out)
    os.environ["BAE_LANG"] = "zh"
    results, desk = Results(), clip.Desk()
    users, owner = desk.read(illustrator_too=False)
    if owner.lower().startswith("illustrator") or any(n == "ExcludeClipboardContentFromMonitorProcessing" for n, _ in users):
        sys.exit("cannot safely save and restore this clipboard")
    lost = [n for n, d in users if clip.number_of(n) in PICTURES_AND_FILES or (clip.number_of(n) not in clip.MADE and d is None)]
    if lost:
        sys.exit(f"the user's clipboard could not be put back as it is: {lost}")
    users = [(n, d) for n, d in users if d is not None and clip.number_of(n) not in clip.MADE]
    clip.keep(out / "users", users)  # (`clipboard.py put-back --out`, where this is cut off.)
    ae, bae = Ae(talk, a.process or Ae.open(a.ae, talk)), None
    if not a.process:
        until(ae.windows, 120, "After Effects")
        time.sleep(12)

    def log():
        return Path(bae.log.name).read_text(encoding="utf-8", errors="replace")

    def says(text, why, act):
        """`act`, and BAE says `text` for it."""
        before = len(log())
        act()
        found = until(lambda: re.search(text, log()[before:]), 40, None)
        results.add(found, f"{why}: “{found and found[0]}”")

    def paste():
        bae.front()
        click(*bae.at(PLACES["the timeline"]))
        time.sleep(0.4)
        press(CTRL, ord("V"))
        return time.time()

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
        first = ae.told("BAE_SCENE")
        if seen is None:
            seen = ae.pictures("BAE_SCENE", "ae")

        others = ae.windows(others=True)
        print("other After Effects:", [process_of(w) for w in others], "this test's:", ae.process, flush=True)
        if others and a.which:
            # A script goes to the one on top, not to the one that was started last.
            below(ae.windows()[0], others[-1])
            who = out / "who.txt"
            subprocess.Popen([a.ae, "-so", f"var f=new File('{who.as_posix()}');f.open('w');f.write(typeof BAE_SCENE);f.close();"])
            until(who.exists, 20, "the script that goes to one of two")
            time.sleep(0.5)
            results.add(who.exists() and who.read_text() == "undefined", "a script goes to the After Effects on top")

        # From After Effects.
        ae.select(TEN, copy=False)
        before = U.GetClipboardSequenceNumber()
        ae.press(CTRL, ord("C"))
        copied = until(lambda: U.GetClipboardSequenceNumber() != before, 10, None)
        results.add(copied, "Ctrl+C in After Effects")
        if not copied:
            ae.select(TEN)
        owner = process_of(U.GetClipboardOwner())
        results.add(owner == ae.process, "the clipboard is that of the After Effects that copied")
        print("made in:", [(d or b"").split(b"\0")[0] for n, d in desk.read(illustrator_too=False)[0] if "MadeInAE" in n], "process", ae.process, flush=True)
        if others:
            below(ae.windows()[0], others[-1])
            on_top = process_of(windows("AE_CApplication")[0])
            results.add(on_top != ae.process, "another After Effects is above the one that copied")
        state = "r=[app.project.dirty,app.project.revision,app.project.file].join();"
        before, there = ae.run(state), bae.layers()
        began = paste()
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
        selected = json.loads(bae.tool("selection_get"))["layers"]
        bae.shot("before-send")
        print("selected before Alt+Shift+E:", selected, flush=True)
        if len(selected) != len(TEN) or set(selected) != set(now) or U.GetForegroundWindow() != bae.window:
            sys.exit("the expected layers are not selected in the foreground BAE window")
        before = len(log())
        press(ALT, SHIFT, ord("E"))
        until(lambda: re.search(r"copied to After Effects:|motion\.edit\.copy_to_after_effects:", log()[before:]), 40, None)
        response = log()[before:]
        print(response[-1000:], flush=True)
        if "copied to After Effects:" not in response:
            bae.shot("send-failed")
            sys.exit("Alt+Shift+E did not confirm delivery")
        time.sleep(1)
        order = ae.run("var o=[];for(var i=1;i<=BACK.numLayers;i++)o.push(BACK.layer(i).name);r=o.join('|');")
        expected = "|".join(["over", *TEN, "under"])
        results.add(order == expected, f"in the comp in AE: {order}")
        if order != expected:
            sys.exit("unexpected layers in the target comp, skipping undo")
        print("items before and after:", items, ae.run("r=app.project.numItems;"), flush=True)
        second = ae.told("BACK")
        for name in TEN:
            off = compare(first[name], second.get(name, {}))
            results.add(not off, f"{name}: {len(first[name])} values, {len(off)} not the same")
            for what, one, two in off[:12]:
                print("   ", what, "|", one, "->", two, flush=True)
        for t, one, two in zip(TIMES, seen, ae.pictures("BACK", "back")):
            mean, most = difference(one, two)
            results.add(mean < 0.6, f"the picture at {t} s back in AE: {mean} on average, {most} at most")
        ae.press(CTRL, ord("Z"))
        time.sleep(1)
        left = ae.run("r=BACK.numLayers+' '+app.project.numItems;")
        results.add(left == f"2 {items}", f"Ctrl+Z once in AE: {left}, before {items} items")

        # What cannot be done is said.
        ae.select(["Solid", "Text"])
        ae.select(["Animated"], copy=False)
        says("AE 里的选择变了", "another selection", paste)
        ae.select(["Solid"])
        ae.select([], copy=False)
        says("没有选中图层", "no selection", paste)
        ae.select(["Solid"])
        ae.run("alert('BAE test');", wait=0)
        until(ae.dialogs, 10, "dialog in After Effects")
        says("对话框", "a dialog is open", paste)
        ae.close_dialogs()
        ae.run("var c=app.project.items.addComp('Long',640,360,1,120,25);var s=c.layers.addSolid([1,0,0],'x',640,360,1);"
               "s.property('ADBE Effect Parade').addProperty('ADBE Fractal Noise');var q=app.project.renderQueue.items.add(c);"
               f"q.outputModule(1).file=new File('{d}/long');app.project.renderQueue.render();", wait=0)
        time.sleep(4)
        says("正忙|没有回答", "it is rendering", paste)
        ended = until(lambda: ae.run("r='x';", 5), 240, "end of the render")
        print("the render ended:", bool(ended), [f.name for f in out.glob("long*")], flush=True)
        ae.close_dialogs()
        ae.select(["Solid"])
        ae.run("BAE_SCENE.remove();for(var i=app.project.numItems;i>0;i--)if(app.project.item(i) instanceof CompItem)app.project.item(i).remove();")
        says("没有打开合成", "no comp is open", paste)
        ae.end()
        if not others:
            says("没有打开", "After Effects is closed", lambda: (bae.front(), press(CTRL, ord("A")), press(ALT, SHIFT, ord("E"))))
    finally:
        try:
            if ae.process in processes():
                ae.end()
        finally:
            if sys.exc_info()[0] is not None and bae and bae.process.poll() is None:
                bae.process.kill()
            desk.put(users)
            shutil.rmtree(out / "users", ignore_errors=True)
        print("the user's clipboard is back:", [n for n, _ in users], "After Effects runs:", ae.process in processes(), flush=True)
    results.end(bae)


if __name__ == "__main__":
    main()
