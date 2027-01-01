"""Unattended Windows Actions runner only. From the repository root:
python parity_window.py path/to/bae.exe output
"""
import os
from pathlib import Path
import sys
import time
import traceback

if os.name != "nt" or os.getenv("GITHUB_ACTIONS") != "true":
    raise SystemExit("Use an unattended Windows Actions runner.")
sys.path.insert(0, str(Path("tools/windows").resolve()))

from PIL import Image, ImageGrab
from bae_window import Bae, Results, until
from guides_and_axes import result
from use_mouse import FIND, RIGHT, Mouse, press, project_in_front

COMP = FIND.splitlines()[0] + " "


def masks(d, checks):
    d.scene()
    d.ready()
    d.pace()
    for tool, presses in [("Rectangle", 1), ("Ellipse", 2)]:
        d.ready('c.layer("Blue").selected = true')
        if tool == "Rectangle":
            d.tool("Rectangle Tool")
        else:
            for _ in range(presses):
                press("Q")
                d.settle()
        d.rect("^" + tool + " Tool")
        d.look()
        px, py = map(round, d.comp(114, 88))

        def blue():
            area = ImageGrab.grab((px - 2, py - 2, px + 3, py + 3)).convert("RGB")
            return sum(b > 180 and r < 80 and g < 80 for r, g, b in area.getdata()) > 12

        checks.add(blue(), tool + " source visible")
        d.hand.go(d.comp(73, 53))
        d.hand.press()
        time.sleep(0.1 + 2 * d.hand.frame)
        try:
            for label, point, visible in [("small", (91, 71), False), ("grown", (127, 107), True)]:
                started = time.monotonic()
                d.hand.go(d.comp(*point), 14)
                start = time.monotonic()
                while blue() != visible and time.monotonic() - start < 45:
                    time.sleep(.2)
                ok = blue() == visible
                checks.add(bool(ok), f"{tool} {label} held, wait {time.monotonic() - start:.3f}s, total {time.monotonic() - started:.3f}s")
                d.bae.shot("87-" + tool + "-" + label)
        finally:
            d.hand.release()
        d.settle()
        count = COMP + 'c.layer("Blue").property("Masks").numProperties'
        checks.add(str(result(d, count)) == "1", tool + " commits a single mask")
        press("Ctrl+Z")
        d.settle()
        undone = str(result(d, count))
        checks.add(undone == "0" and bool(until(blue, 40, None)), tool + " single undo")


def fonts(d, checks):
    d.tool("Selection Tool")
    d.scene()
    font = COMP + 'var t = c.layer("Words").property("ADBE Text Properties").property("ADBE Text Document"); '
    before = result(d, font + 'var v = t.value; v.font = "ArialMT"; t.setValue(v); t.value.font')
    d.ready('c.layer("Words").selected = true')
    assert "Arial" in before, before
    press("Ctrl+6")
    d.settle()
    for field in ("family", "style"):
        options = d.rects("^Set the font " + field + "$")
        left, top, right, bottom = min(options, key=lambda a: a[2] - a[0])
        point = ((left + right) / 2, (top + bottom) / 2)
        d.hand.wheel(point, -1)
        d.settle()
        after = result(d, font + "t.value.font")
        checks.add(after != before, f"{field} down: {before} to {after}")
        d.bae.shot("36-" + field)
        if after != before:
            press("Ctrl+Z")
            d.settle()
            checks.add(result(d, font + "t.value.font") == before, field + " single undo")
    d.ready()
    target = d.middle("^Set the font family$")
    d.hand.wheel(target, -1)
    d.settle()
    checks.add(result(d, font + "t.value.font") == before, "no selection leaves text alone")
    d.bae.shot("36-no-selection")


def folders(d, checks):
    d.scene()
    d.ready()
    project_in_front(d)
    d.script('var f = app.project.items.addFolder("F"); f.items.addFolder("D"); f.items.addFolder("E");')
    d.settle()
    if not d.rects("^D$"):
        d.hand.click(d.row("F"))
        press("Right")
        d.settle()
    d.hand.click(d.row("D"))
    d.hand.click(d.row("E"), keys=("Ctrl",))
    d.hand.drag(d.row("D"), d.middle("^New Folder$", (0, 680, 330, 740)))
    d.settle()
    d.bae.shot("41-siblings")
    press("Esc")
    d.settle()
    parents = """var found = []; for (var i = 1; i <= app.project.numItems; i++) {
    var p = app.project.item(i);
    if (p.name == "D" || p.name == "E") found.push(p.parentFolder.name + "/" + p.parentFolder.parentFolder.name);
    } found.join("|");"""
    got = str(result(d, parents))
    parts = got.split("|")
    checks.add(len(parts) == 2 and parts[0] == parts[1] and parts[0].endswith("/F"), "shared parent: " + got)
    press("Ctrl+Z")
    d.settle()
    checks.add(str(result(d, parents)).count("F/") == 2, "one undo restores siblings")


def duplicate(d, checks):
    d.scene()
    d.ready()
    d.hand.click(d.middle("^Timeline MOUSE$"))
    d.settle()
    before = result(d, COMP + "c.numLayers")
    d.menu("Edit", "Duplicate")
    checks.add(result(d, COMP + "c.numLayers") == before, "duplicate with nothing selected")
    d.bae.shot("43-no-selection")
    left, top, right, bottom = d.show("Blue", "R", "Rotation$")[0]
    d.hand.click((min(left + 30, (left + right) / 2), (top + bottom) / 2))
    d.settle()
    press("Alt+Shift+=")
    d.settle()
    expr = COMP + 'c.layer("Blue").property("Transform").property("Rotation").expression'
    source = result(d, expr)
    print("editing expression", repr(source), flush=True)
    d.bae.shot("43-editing")
    d.menu("Edit", "Duplicate")
    d.bae.shot("43-copy")
    checks.add(int(result(d, COMP + "c.numLayers")) == int(before) + 1, "duplicate copies layer while editing")


def zoom(d, checks):
    def reads(want):
        d.look()
        return abs(d.view[2] - want) < .04
    d.tool("Selection Tool")
    d.scene()
    d.ready('c.layer("Red").selected = true')
    d.hand.click(d.comp(200, 150))
    d.settle()
    press("/")
    d.settle()
    press(",")
    d.settle()
    checks.add(bool(until(lambda:reads(.5),30,None)), f"composition comma {d.view[2]}")
    for panel, label, expected in [
        ("timeline", "^Timeline MOUSE$", 1.0), ("effect_controls", "^Effect Controls", 1.0),
        ("project", "^Project$", .5), ("effects", "^Effects & Presets$", .5),
    ]:
        if panel == "effect_controls":
            d.hand.click(d.layer("Red"))
            d.effect_controls()
        where = RIGHT if panel == "effects" else ((0, 62, 320, 110) if panel != "timeline" else None)
        left, top, right, bottom = d.rect(label, where)
        d.hand.click((min(left + 30, (left + right) / 2), (top + bottom) / 2))
        d.settle()
        for key, name, want in [(".", "period", expected), (",", "comma", .5)]:
            press(key)
            d.settle()
            until(lambda:reads(want),30,None)
            d.bae.shot("35-" + panel + "-" + name)
            actual = d.view[2]
            checks.add(abs(actual - want) < .04, f"{panel} {name} {actual:.3f} vs {want}")


def main():
    exe, out = (Path(arg).resolve() for arg in sys.argv[1:3])
    out.mkdir(parents=True, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    image = out / "fixture.png"
    Image.new("RGB", (120, 90), (255, 140, 0)).save(image)
    checks = Results()
    bae = Bae(str(exe), str(out), {"previews.cache_frames_when_idle": False,
                                  "startup_repair.enable_home_screen": False})
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, str(image))
        for probe in (masks, fonts, folders, duplicate, zoom):
            if sys.argv[3:] and probe.__name__ not in sys.argv[3:]:
                continue
            try:
                probe(d, checks)
            except Exception as exc:
                traceback.print_exc()
                print("UIA", [item[0] for item in d.panels.read() if len(item[0]) < 72][:150], flush=True)
                checks.add(False, f"{probe.__name__}: {exc}")
                bae.shot(probe.__name__ + "-failure")
                press("Esc")
    except Exception as exc:
        traceback.print_exc()
        checks.add(False, f"startup: {exc}")
        bae.shot("startup-failure")
    finally:
        checks.end(bae)


if __name__ == "__main__":
    main()
