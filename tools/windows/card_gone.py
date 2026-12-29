"""The graphics card is gone: BAE goes on with it when it is back, and else loses nothing and says so (Windows).

    python tools/windows/card_gone.py path/to/bae.exe out_folder [untitled saved aep team no_card comes_back]

The device is removed as the system removes it (BAE_DEBUG_LOSE_CARD), and no other is found. With 0.2.7 BAE
was gone at once, without a word, and with it what was not saved. It has to say what happened in a message of
the system, end, and offer the project at the next start: one that was never saved, one with a file, an .aep,
and one that two people have open. Then a computer where BAE finds no card at all: it says that. And one where
the card is there again: BAE goes on with it, and gives up when it is lost over and over; only
with a real card, the processor in its place cannot be had again. About eight minutes. See bae_window.py: only for a computer nobody uses.
"""

import glob
import gzip
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from auto_save import Session, holds  # noqa: E402
from bae_window import ENTER, OPEN_FIRST_COMP, PLACES, Bae, Results, open_project, press, until  # noqa: E402
from press_keys import Panels  # noqa: E402

SWITCH = "BAE_DEBUG_LOSE_CARD"
COMP = 'var c = app.project.items.addComp("%s", 640, 360, 1, 5, 25); c.layers.addSolid([1, 0, 0], "red", 90, 90, 1); c.openInViewer(); c.name;'
# A layer beside the middle with an outer glow, solid and cyan: styles have to come back, too.
STYLE = (
    'var w = c.layers.addSolid([1, 1, 1], "glow", 100, 100, 1); w.position.setValue([110, 110]); '
    'var s = w.property("ADBE Layer Styles").property("outerGlow/enabled"); s.enabled = true; '
    's.property("outerGlow/color").setValue([0, 1, 1, 1]); s.property("outerGlow/mode2").setValue(1); '
    's.property("outerGlow/opacity").setValue(100); s.property("outerGlow/blur").setValue(40); '
    's.property("outerGlow/chokeMatte").setValue(100); '
)
SAMPLE = os.path.join(HERE, "..", "..", "crates", "bae-interop-ae", "tests", "aep", "ae18.aep.gz")


def words(window):
    """What a message of the system says."""
    return " ".join(name for name, *_ in Panels(window).read())


class Message:
    """Finds the system's message of a process that may have no window of its own any more."""

    def __init__(self, process):
        self.process = process

    find = Bae.dialog

    def wait(self, seconds):
        return until(self.find, seconds, None)


def made_file(exe, path):
    """A project with a file, made without a window."""
    ask = ('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},'
           '"clientInfo":{"name":"card-gone","version":"1"}}}\n{"jsonrpc":"2.0","method":"notifications/initialized"}\n'
           '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"script_run","arguments":{"source":'
           '"app.project.items.addComp(\\"FIRST\\", 640, 360, 1, 5, 25).name"}}}\n')
    subprocess.run([exe, "--safe-mode", "mcp", path, "--create", "--permission", "any-layer"], input=ask.encode(), stdout=subprocess.DEVNULL, timeout=120, check=False)


def case(kind, exe, out, r):
    out = os.path.join(out, kind)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    switch, project = os.path.join(out, "switch.txt"), os.path.join(out, "Film.bae")
    Session.home, Session.count = None, 0
    os.environ[SWITCH] = switch
    first = Session(exe, out)
    del os.environ[SWITCH]
    if kind == "untitled":
        first.new_project()
    elif kind == "aep":
        project = os.path.join(out, "Film.aep")
        with gzip.open(SAMPLE) as packed, open(project, "wb") as file:
            shutil.copyfileobj(packed, file)
        open_project(first.bae, project)
    else:
        made_file(exe, project)
        open_project(first.bae, project)
    want, second = ["UNSAVED"], None
    if kind == "team":
        home, Session.home = Session.home, None
        second = Session(exe, out)
        open_project(second.bae, project)
        print("the other one:", second.bae.tool("script_run", source=COMP % "OTHER")[:120], flush=True)
        Session.home = home
        r.add(bool(until(lambda: any("OTHER" in c for c in first.bae.comps()), 90, None)), "team: what the other one makes is there")
        want.append("OTHER")
        first.bae.front()
    print(first.bae.tool("script_run", source=COMP % "UNSAVED")[:120], flush=True)
    time.sleep(3)
    with open(switch, "w", encoding="utf-8") as file:
        file.write("gone")
    began, message = time.time(), Message(first.bae.process)
    try:
        # (Something to draw: the device is taken away after a frame.)
        first.bae.tool("script_run", source=OPEN_FIRST_COMP)
    except OSError as gone:
        print("no answer:", gone)
    window = message.wait(60)
    first.bae.shot("message")
    said = words(window) if window else ""
    r.add(bool(window), f"{kind}: it says why it ends, after {time.time() - began:.0f} s: {said[:260]!r}")
    r.add("not saved is kept" in said or "留了一份" in said, f"{kind}: and that a copy is kept")
    if window:
        press(ENTER)
    r.add(until(lambda: first.bae.process.poll() is not None, 40, None) is not None, f"{kind}: then it ends, with {first.bae.process.poll()}")
    copies = [f for f in glob.glob(os.path.join(out, "**", "*crash recovery*.bae"), recursive=True)]
    if kind != "untitled":
        r.add(os.path.isfile(project) and os.path.abspath(project) not in map(os.path.abspath, copies), f"{kind}: beside the project, not in its place")
    r.add(len(copies) == 1 and all(holds(exe, copies[0], name) for name in want), f"{kind}: the copy has {want}: {[os.path.relpath(c, out) for c in copies]}")
    if second:
        r.add(second.bae.process.poll() is None and any("UNSAVED" in c for c in second.bae.comps()), "team: the other one goes on, with all of it")
        second.kill()
    if first.bae.process.poll() is None:
        first.kill()

    again = Session(exe, out)
    asked = until(lambda: [n[0] for n in again.panels.read() if "last session" in n[0] or "上次打开" in n[0]], 30, None)
    again.bae.shot("next_start")
    r.add(bool(asked) and any("graphics driver" in a or "显卡" in a for a in asked), f"{kind}: the next start says it was the card: {asked}")
    r.add(again.button("Open Project|打开项目"), f"{kind}: and offers the project")
    r.add(bool(until(lambda: any("UNSAVED" in c for c in again.bae.comps()), 90, None)), f"{kind}: it opens with what was not saved: {again.bae.comps()}")
    time.sleep(3)
    again.bae.shot("recovered")
    again.kill()


def comes_back(exe, out, r):
    out = os.path.join(out, "comes_back")
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    switch, project = os.path.join(out, "switch.txt"), os.path.join(out, "Film.bae")
    Session.home, Session.count = None, 0
    os.environ[SWITCH] = switch
    bae = Session(exe, out).bae
    del os.environ[SWITCH]
    log = lambda: open(bae.log.name, encoding="utf-8", errors="replace").read()  # noqa: E731
    if "Basic Render Driver" in log():
        bae.process.kill()
        return r.skipped("comes_back: this computer has no graphics card")
    copies = lambda: glob.glob(os.path.join(out, "**", "*crash recovery*.bae"), recursive=True)  # noqa: E731
    made_file(exe, project)
    open_project(bae, project)
    paint = 'var c = app.project.items.addComp("%s", 640, 360, 1, 5, 25); c.layers.addSolid(%s, "all", 640, 360, 1); ' + STYLE + 'c.openInViewer(); "made";'
    colors = {"BLUE": (0, 0, 255), "GREEN": (0, 255, 0), "RED": (255, 0, 0), "BLACK": None}
    shone = 0
    for times, (name, color) in enumerate(colors.items()):
        if times:
            with open(switch, "w", encoding="utf-8") as file:
                file.write(str(times if color else 9))
        try:
            print(bae.tool("script_run", source=paint % (name, [c / 255 for c in color or (0, 0, 0)]))[:120], flush=True)
        except OSError as gone:
            print("no answer:", gone)
        if color:
            back = not times or until(lambda n=times: log().count("it goes on after") == n, 40, None)
            r.add(bool(back), f"comes_back: lost {times} times, there again {log().count('it goes on after')} times")
            if times == 1:
                time.sleep(3)
                bae.shot("told")
                press(ENTER)  # It says so, once.
            seen = until(lambda c=color: shows(bae, c), 30, None)
            bae.shot(name)
            r.add(bool(seen), f"comes_back: and the composition is drawn, in {name}")
            shone = shone or glow(bae)
            r.add(shone > 1 and abs(glow(bae) - shone) < shone / 10, f"comes_back: with the glow of its layer: {glow(bae):.1f}, at first {shone:.1f}")
            r.add(bae.process.poll() is None and not copies(), f"comes_back: BAE runs, no copy stays: {copies()}")
    window = Message(bae.process).wait(60)
    bae.shot("message")
    r.add(bool(window) and len(copies()) == 1, f"comes_back: lost once more it ends, and keeps a copy: {words(window)[:200] if window else ''!r}")
    if window:
        press(ENTER)
    if until(lambda: bae.process.poll() is not None, 40, None) is None:
        bae.process.kill()
    r.add(len(copies()) == 1 and all(holds(exe, copies()[0], n) for n in ("BLUE", "GREEN", "RED")), "comes_back: all of it is in the copy")


def glow(bae):
    """How much of the screen has the colour of the layer style, in thousandths."""
    from PIL import ImageGrab
    points = ImageGrab.grab().convert("RGB").resize((960, 540)).getdata()
    return 1000 * sum(r < 60 and g > 195 and b > 195 for r, g, b in points) / len(points)


def shows(bae, color):
    """Whether the middle of the Composition panel has the colour."""
    from PIL import ImageGrab
    at = tuple(int(v) for v in bae.at(PLACES["the composition"]))
    pixel = ImageGrab.grab((at[0], at[1], at[0] + 1, at[1] + 1)).convert("RGB").getpixel((0, 0))
    return all(abs(have - want) < 40 for have, want in zip(pixel, color))


def no_card(exe, out, r):
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "no_card.txt"), "wb") as log:
        env = {**os.environ, "BAE_HOME": os.path.join(out, "no card"), "BAE_GPU_BACKEND": "metal"}
        process = subprocess.Popen([exe], stdout=log, stderr=log, env=env)
        window = Message(process).wait(60)
        said = words(window) if window else ""
        r.add("no graphics card" in said or "能用的显卡" in said, f"no card: it says so: {said[:260]!r}")
        if window:
            press(ENTER)
        r.add(until(lambda: process.poll() is not None, 30, None) is not None, f"no card: then it ends, with {process.poll()}")
        if process.poll() is None:
            process.kill()


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    exe, out, r = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), Results()
    # (run_all.py gives a project, too.)
    kinds = [kind for kind in sys.argv[3:] if not kind.endswith(".aep")]
    for kind in kinds or ["untitled", "saved", "aep", "team", "no_card", "comes_back"]:
        print("==", kind, flush=True)
        try:
            if kind in ("no_card", "comes_back"):
                {"no_card": no_card, "comes_back": comes_back}[kind](exe, out, r)
            else:
                case(kind, exe, out, r)
        except Exception as error:  # noqa: BLE001 (the other kinds are still tried)
            r.add(False, f"{kind}: {error!r}")
    print("RESULT failed:", r.failed, flush=True)
    sys.exit(1 if r.failed else 0)


if __name__ == "__main__":
    main()
