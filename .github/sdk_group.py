"""An effect that needs its options dialog when it is added, and takes a key in its own control, in BAE's real
window (Windows): what each answer in the dialog does, that nothing asks again, and which keys are whose.

    python tools/windows/plugin_asks.py path/to/bae.exe out_folder project.aep --plugin path/to/asks_first.dll

The plug-in is one of BAE's own (`crates/bae-aex-runner/examples/asks_first.rs`): `cargo build -p bae-aex-runner
--examples` makes `target/debug/examples/asks_first.dll`. Takes the keyboard and the pointer: only for a computer
nobody uses. Prints a RESULT line for each thing; ends with 1 where one is not as it should be.
"""

import argparse
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bae_window import C, Bae, Results, U, W, until  # noqa: E402
from plugin_menus import windows_called  # noqa: E402
from press_keys import press  # noqa: E402
from use_mouse import Mouse, picked  # noqa: E402

# What the box is called, and the effect.
NAME, EFFECT = "BAE Asks First", "Asks First"
# The layers from the top, and what the effects of each are and have as their first value.
SEEN = """var o = [], c; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "MOUSE") c = app.project.item(i);
for (var i = 1; i <= c.numLayers; i++) { var f = c.layer(i).property("Effects"), t = c.layer(i).name;
for (var k = 1; f && k <= f.numProperties; k++) t += " + " + f.property(k).name + (f.property(k).name.indexOf("Asks") >= 0 ? " " + f.property(k).property(1).value : ""); o.push(t); } o.join(", ");"""


def button(box, name):
    """The middle of the button of a message box that says `name`."""
    one = None
    while one := U.FindWindowExW(box, one, "Button", None):
        text = C.create_unicode_buffer(60)
        U.GetWindowTextW(one, text, 60)
        if text.value.replace("&", "") == name:
            r = W.RECT()
            U.GetWindowRect(one, C.byref(r))
            return (r.left + r.right) / 2, (r.top + r.bottom) / 2
    return None


def menu_is_open():
    """The menu bar has the keyboard: whatever is typed next is the menu's."""
    info = (C.c_uint32 * 20)()
    info[0] = 72
    U.GetGUIThreadInfo(U.GetWindowThreadProcessId(U.GetForegroundWindow(), None), info)
    return bool(info[1] & 0x4)


def bar():
    """Where the plug-in's bar is on the screen: left, top, right, bottom."""
    from PIL import ImageGrab

    seen = ImageGrab.grab().convert("RGB")
    w, h = seen.size
    seen = seen.crop((0, 0, w // 2, h * 2 // 3))
    w, h = seen.size
    places = [i for i, (r, g, b) in enumerate(seen.getdata()) if r > 249 and abs(g - 128) < 6 and b < 6]
    if len(places) < 60:
        return None
    xs, ys = [i % w for i in places], [i // w for i in places]
    return min(xs), min(ys), max(xs) + 1, max(ys) + 1


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    p = argparse.ArgumentParser()
    p.add_argument("exe")
    p.add_argument("out")
    p.add_argument("project")
    p.add_argument("--plugin", required=True)
    a = p.parse_args()
    from PIL import Image

    out = os.path.abspath(a.out)
    plugins = os.path.join(out, "Plug-ins")
    shutil.rmtree(plugins, ignore_errors=True)
    os.makedirs(plugins)
    shutil.copy(a.plugin, os.path.join(plugins, "asks_first.aex"))
    picture = os.path.join(out, "picture.png")
    Image.new("RGB", (120, 90), (0, 160, 160)).save(picture)
    log = os.path.join(out, "plugin.txt")
    for old in (log, os.path.splitext(log)[0] + ".editor"):
        if os.path.exists(old):
            os.remove(old)
    os.environ.update(BAE_AEX_PLUGIN_PATH=plugins, BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_TEST_ASKS=log)
    results = Results()
    add = results.add
    bae = Bae(os.path.abspath(a.exe), out, {"previews.cache_frames_when_idle": False}, "info")
    until(bae.endpoint, 60, "endpoint")
    bae.prepared()
    bae.front()
    d = Mouse(bae, picture)

    def layers():
        return d.script(SEEN).partition('"result":"')[2].partition('"')[0]

    def becomes(good, seconds=20):
        """What the layers are once `good` says so of them, or after a while."""
        until(lambda: good(layers()), seconds, None)
        d.settle()
        return layers()

    def ours():
        return U.GetForegroundWindow() == bae.window

    def put_on(name):
        """The effect by the menu, and the answer `name` in its box."""
        d.ready(picked("Blue"))
        d.menu("Effect", "BAE", EFFECT)
        box = until(lambda: windows_called(NAME), 30, None)
        add(box, f"{name}: the effect's dialog comes when it is added")
        if not box:
            bae.shot("no box")
            return
        time.sleep(1)
        bae.shot("box")
        add(U.GetForegroundWindow() == box[0], f"{name}: it is in front and has the keys")
        d.hand.click(button(box[0], name))
        add(until(lambda: not windows_called(NAME), 10, None), f"{name}: it is gone")
        add(until(ours, 15, None), f"{name}: BAE has the keys again")
        time.sleep(1)
        add(not menu_is_open(), f"{name}: and its menu bar does not")

    def nobody_asks(what, seconds=3):
        time.sleep(seconds)
        box = windows_called(NAME)
        add(not box, f"{what}: the dialog does not come again")
        if box:
            bae.shot(what)
            d.hand.click(button(box[0], "OK"))

    def said():
        """What the plug-in wrote down: the process, and what."""
        if not os.path.exists(log):
            return []
        with open(log, encoding="utf-8") as file:
            return [line.split(" ", 1) for line in file.read().splitlines()]

    def editor():
        """Its control opens an editor when the button is let go."""
        with open(os.path.splitext(log)[0] + ".editor", "w") as file:
            file.write("opens")
        d.ready(picked("Blue"))
        at = until(bar, 20, None)
        add(at, f"editor: the control is there: {at}")
        if not at:
            return
        middle = (at[0] + at[2]) / 2, (at[1] + at[3]) / 2
        d.hand.go(middle)
        time.sleep(2)
        add(not windows_called(NAME), "editor: it does not come before a click")
        before = layers()

        def opened(what):
            began, lines = time.time(), len(said())
            d.hand.click(middle)
            box = until(lambda: windows_called(NAME), 60, None)
            add(box, f"{what}: it comes, after {time.time() - began:.1f} s")
            bae.shot(what)
            if box:
                add(until(lambda: U.GetForegroundWindow() == box[0], 10, None), f"{what}: it is in front")
                # (Where nobody sees it, it was tried first.)
                pid = said()[-1][0]
                own = [w for p, w in said()[lines:] if p == pid]
                add(own == ["press", "opens"], f"{what}: the plug-in had the whole press: {said()[lines:]}")
            return box and (box[0], pid)

        def answers(box, name, what):
            d.hand.click(button(box, name))
            add(until(lambda: not windows_called(NAME), 10, None), f"{what}: {name} closes it")
            add(until(ours, 15, None), f"{what}: BAE has the keys again")

        first = opened("editor")
        if not first:
            return
        d.hand.click(middle)
        time.sleep(1)
        there = windows_called(NAME)
        add(len(there) == 1 and U.GetForegroundWindow() == first[0],
            f"editor: another click on the control brings it to the front: {len(there)}")
        answers(first[0], "Cancel", "editor")
        now = becomes(lambda s: s != before, 3)
        add(now == before, f"editor: Cancel leaves all as it was: {now!r}")
        nobody_asks("editor", 2)
        second = opened("editor again")
        if not second:
            return
        add(second[1] == first[1], "editor again: the plug-in was not started another time")
        answers(second[0], "OK", "editor again")
        want = before.replace(f"{EFFECT} 11", f"{EFFECT} 16")
        now = becomes(lambda s: s == want)
        add(now == want != before, f"editor again: OK changes the layer: {now!r}")
        press("Ctrl+Z")
        now = becomes(lambda s: s == before)
        add(now == before, f"editor again: one Ctrl+Z takes it back: {now!r}")
        press("Ctrl+Shift+Z")
        now = becomes(lambda s: s == want)
        add(now == want, f"editor again: redo: {now!r}")

    print("comps:", d.open(os.path.abspath(a.project)))
    bae.front()
    d.scene()
    until(lambda: d.rects("“Blue” · Duration Bar$"), 30, "layer in the Timeline")
    d.ready()
    was = layers()
    print("layers:", was, flush=True)

    put_on("OK")
    now = becomes(lambda s: EFFECT in s)
    assert EFFECT in now, now
    d.ready(picked("Blue"))
    bae.shot("group-start")
    label = d.rect("Preset tools")
    print("group label", label, flush=True)
    def toggle(expand):
        for offset in (5, 8, 3, 10):
            d.hand.click((label[0] - offset * bae.scale(), (label[1] + label[3])/2))
            d.settle()
            if until(lambda: bool(bar()) == expand, 3, None):
                return
        bae.shot("toggle-failed")
        raise AssertionError(("toggle", expand, label, bar()))
    if until(bar,12,None) is None:
        toggle(True)
    pos = bar()
    print("expanded", pos, flush=True)
    assert pos and pos[1] >= label[3]-1 and pos[3]-pos[1] <= 42 * bae.scale()
    bae.shot("group-expanded")
    toggle(False)
    time.sleep(1)
    assert bar() is None
    bae.shot("group-collapsed")
    print("collapsed",bar(),flush=True)
    toggle(True)
    assert bar()==pos
    print("reopened at original position",bar(),flush=True)
    from PIL import ImageGrab
    def green():
        colors = ImageGrab.grab().convert("RGB").getcolors(3000000)
        return sum(n for n, (r,g,b) in colors if abs(r-19)<3 and abs(g-213)<3 and abs(b-102)<3)
    if green()<100:
        press("Ctrl+2")
        d.settle()
    bae.shot("info-panel")
    print("info swatch",green(),flush=True)
    assert green()>=100, "missing colour from the UI update"
    results.end(bae)

if __name__ == "__main__":
    main()
