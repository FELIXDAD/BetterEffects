"""Use real Windows input and an isolated profile for four graph editor checks."""

import json
import os
import sys
import time
from pathlib import Path

from bae_window import Bae, until
from guides_and_axes import comp_named, result
from use_mouse import Mouse, TIMELINE, press


def click(d, pattern, where=None):
    d.hand.click(d.middle(pattern, where))
    d.settle()


def picture(d, name):
    d.hand.go(d.bae.at((0.42, 0.27)))
    time.sleep(2)
    d.settle()
    d.bae.shot(name)


def menu_picture(d, target, name):
    d.hand.go(d.middle(target))
    time.sleep(2)
    d.settle()
    d.bae.shot(name)


def show_menu(d, name):
    click(d, "^Choose graph type and options$")
    menu_picture(d, "^Edit Speed Graph$", name)
    press("Esc")
    d.settle()


def read(d):
    return json.loads(result(d, comp_named("Curves") + """
        var p = g.layer(1).rotation, e = p.keyInTemporalEase(2)[0];
        JSON.stringify([p.keyTime(2), p.keyValue(2), e.speed, e.influence]);
    """))


def rotation(d):
    made = result(d, """
        var c = app.project.items.addComp("Curves", 400, 300, 1, 6, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "Box", 70, 70, 1);
        var p = l.rotation;
        p.setValuesAtTimes([1,4], [0,180]);
        p.setTemporalEaseAtKey(2, [new KeyframeEase(0, 0.1)]);
        c.openInViewer(); c.time = 0; "made";
    """)
    assert made == "made", made
    until(lambda: d.rects("“Box” · Duration Bar$"), 30, "the rotation layer")
    d.pace()
    keys = d.show("Box", "R", "Rotation · Keyframe")
    d.settle()
    _, end = sorted((r[0] + r[2]) / 2 for r in keys)
    click(d, "^Graph Editor$", TIMELINE)
    picture(d, "layer-only")
    click(d, "^Choose which properties are shown in the graph editor$")
    menu_picture(d, "^Show Selected Properties$", "filters")
    press("Esc")
    d.settle()
    click(d, "“Box” · Rotation$", TIMELINE)
    click(d, "^Choose graph type and options$")
    click(d, "^Edit Speed Graph$")
    picture(d, "rotation")
    assert len(json.loads(d.selection())["keyframes"]) == 2, d.selection()
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    unit = d.bae.scale()
    y = bottom - 14 * unit - (bottom - top - 28 * unit) / 22
    before = read(d)
    d.hand.click((end, y))
    d.settle()
    assert len(json.loads(d.selection())["keyframes"]) == 1, d.selection()
    arm = end - 6 * unit
    d.hand.go((arm, y))
    d.hand.press()
    try:
        time.sleep(0.1 + 2 * d.hand.frame)
        d.hand.go((arm, y - 5 * unit), 3)
        time.sleep(2 * d.hand.frame)
        d.hand.go((arm, y - 25 * unit), 16)
        time.sleep(2)
        d.settle()
        d.bae.shot("held")
    finally:
        d.hand.release()
    d.settle()
    after = read(d)
    print("0.1% arm", before, "->", after, flush=True)
    picture(d, "short-drag")
    assert before[:2] == after[:2] and after[2] > 0 and abs(after[3] - 0.1) < 0.01
    press("Ctrl+Z")
    d.settle()
    assert read(d) == before
    click(d, "^Graph Editor$", TIMELINE)
    click(d, "^Graph Editor$", TIMELINE)
    show_menu(d, "reopen")
    made = result(d, """
        var c = app.project.items.addComp("Other", 400, 300, 1, 6, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "OtherLayer", 70, 70, 1);
        l.rotation.setValuesAtTimes([1,4], [0,180]);
        c.openInViewer(); c.time = 0; "other";
    """)
    assert made == "other", made
    d.settle()
    if not d.rects("^Choose graph type and options$"):
        click(d, "^Graph Editor$", TIMELINE)
    show_menu(d, "another-comp")


def expression(d):
    made = result(d, """
        var c = app.project.items.addComp("Doubled", 400, 300, 1, 6, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "Scaled", 70, 70, 1);
        var p = l.scale;
        p.setValuesAtTimes([1,4], [[50,50],[350,350]]);
        var a = new KeyframeEase(200, 100/3), b = new KeyframeEase(0, 100/3);
        p.setTemporalEaseAtKey(1, [a,a,a]); p.setTemporalEaseAtKey(2, [b,b,b]);
        p.expression = "value*2";
        c.openInViewer(); c.time = 0; "made";
    """)
    assert made == "made", made
    until(lambda: d.rects("“Scaled” · Duration Bar$"), 30, "the animated scale")
    d.pace()
    d.show("Scaled", "S", "Scale · Keyframe")
    d.settle()
    click(d, "“Scaled” · Scale$", TIMELINE)
    if not d.rects("Show Post-Expression Graph$"):
        click(d, "Scale · Expression Text$", TIMELINE)
    click(d, "^Graph Editor$", TIMELINE)
    show_menu(d, "restart")
    picture(d, "original")
    click(d, "Scale · Show Post-Expression Graph$", TIMELINE)
    picture(d, "speed")
    click(d, "^Choose graph type and options$")
    click(d, "^Edit Value Graph$")
    picture(d, "value")
    print("scale", result(d, comp_named("Doubled") + """
        var p = g.layer(1).scale;
        JSON.stringify([p.keyValue(1), p.keyOutTemporalEase(1)[0].speed,
                        p.valueAtTime(1,false), p.valueAtTime(4,false)]);
    """), flush=True)


def saved(home):
    def states(obj):
        if isinstance(obj, dict):
            if isinstance(obj.get("graph"), dict):
                yield obj["graph"]
            for val in obj.values():
                yield from states(val)
        elif isinstance(obj, list):
            for val in obj:
                yield from states(val)
    found = []
    for path in Path(home).rglob("*.json"):
        try:
            found.extend(states(json.loads(path.read_text(encoding="utf-8"))))
        except (ValueError, OSError):
            pass
    print("saved settings", found, flush=True)
    return found


if __name__ == "__main__":
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    profile = None
    errors = []
    for check, kind in [(rotation, "speed"), (expression, "value")]:
        bae = Bae(exe, out, {"startup_repair.enable_home_screen": False,
                            "previews.cache_frames_when_idle": False}, home=profile)
        try:
            until(bae.endpoint, 60, "endpoint")
            bae.prepared()
            bae.front()
            d = Mouse(bae, os.path.join(out, "picture.png"))
            check(d)
        except Exception as exc:
            import traceback
            traceback.print_exc()
            bae.shot(check.__name__ + "-failure")
            errors.append(str(exc))
        finally:
            d.script("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES); app.quit(); 1")
            try:
                bae.process.wait(40)
            except Exception:
                bae.shot("quit-failure")
                bae.process.kill()
                raise
            profile = bae.home
            bae.log.close()
        if not any(item.get("type") == kind and item.get("selected") and item.get("set")
                   and not item.get("animated") for item in saved(profile)):
            errors.append("missing saved graph settings: " + kind)
    assert not errors, errors
