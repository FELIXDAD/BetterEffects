"""Blender 5.1 factory-window regression using only this Better preview-tour's queue.

Start a fresh empty Better window with BETTER_TOUR, then run this script. The
Blender region measured 982 x 694 pt. Keep angular gestures in points, compare
film-plane lengths as fractions of the long edge and pan in physical pixels.
"""
import json
import math
from pathlib import Path
import sys
import time

from blend_window import open_scene, view
from transfer_window import EVENT, send
from cycles_window import capture


def record(out):
    def save(name, item=None):
        v = view() if item is None else item
        out[name] = {k: v.get(k) for k in ("body", "camera", "matrix", "origin", "nav", "ortho", "selected")}
        return v

    def at(action, pt):
        send(f"{action} {pt[0]} {pt[1]}", .11)

    def keys(*seq):
        for key in seq:
            send(key, .12)

    def drag(name, button, dx, dy, start=None):
        x, y = start or centre
        at("move", (x, y))
        at(button + "down", (x, y))
        if name == "camera":
            save("camera_press")
        if not button:
            x += dx / 10
            y += dy / 10
            at("move", (x, y))
        at("move", (x + dx, y + dy))
        at(button + "up", (x + dx, y + dy))
        if name:
            save(name)

    base = save("base", open_scene())
    capture("factory")
    l, t, r, b = base["body"]
    centre = x, y = ((l + r) / 2, (t + b) / 2)
    extent = max(r - l, b - t)
    scale = extent / 982
    assert t + 347 < b
    for name, dx, dy in [("right",100,0), ("left",-100,0), ("up",0,-100), ("down",0,100)]:
        drag(name, "middle-", dx, dy)
        drag(None, "middle-", -dx, -dy)
    for name, dx, dy in [("ball",100,0), ("ballup",0,-100)]:
        ball = view()["nav"]["ball"]
        drag(name, "", dx, dy, ball)
        drag(None, "", -dx, -dy, ball)
    print("orbit and gizmo", flush=True)

    def wheel(n):
        keys(f"wheel {x} {y} 0 {n}")

    for name, factor in [("pan", 1), ("near", 2)]:
        n = math.log(factor, 1.2)
        if n:
            wheel(n)
        save(name + "_start")
        drag(name, "shift-middle-", 100, -100)
        drag(None, "shift-middle-", -100, 100)
        if n:
            wheel(-n)
    for name, dy in [("ctrlup", -100), ("ctrldown", 100)]:
        before = view()["nav"]["distance"]
        drag(name, "ctrl-middle-", 0, dy, (x, t + 347))
        wheel(math.log(out[name]["nav"]["distance"] / before, 1.2))
    for name, n in [("WHEELUPMOUSE", 1), ("WHEELDOWNMOUSE", -1)]:
        wheel(n)
        save(name)
        wheel(-n)
    for name, key, undo in [
        ("NUMPAD_2", "F28", "F34"), ("NUMPAD_4", "F30", "F32"),
        ("NUMPAD_6", "F32", "F30"), ("NUMPAD_8", "F34", "F28"),
        ("NUMPAD_5", "F31", "F31"), ("NUMPAD_9", "F35", "F35"),
        ("NUMPAD_PLUS", "F23", "F24"), ("NUMPAD_MINUS", "F24", "F23"),
        ("ctrl-NUMPAD_4", "ctrl-F30", "ctrl-F32"), ("ctrl-NUMPAD_6", "ctrl-F32", "ctrl-F30"),
        ("ctrl-NUMPAD_2", "ctrl-F28", "ctrl-F34"), ("ctrl-NUMPAD_8", "ctrl-F34", "ctrl-F28"),
    ]:
        keys(key)
        save(name)
        keys(undo)

    # Blender's event_simulate gives the current minus previous coordinates
    # (20, 20) in backing pixels, with no physical-scroll inversion flag.
    n = 10 if base["nav"].get("natural", True) else -10
    keys(f"scroll {x} {y} {-n} {n}")
    save("panpad")
    keys(f"scroll {x} {y} {n} {-n}", f"shift-scroll {x} {y} 10 -10")
    save("shiftpad")
    keys(f"shift-scroll {x} {y} -10 10")
    # Magnification is encoded on X only. Keep the pointer at the same Y
    # for the whole gesture (including the preceding move).
    at("move", (x, t+337))
    for name, pixels in (("pinch", -20.2), ("spread", 20)):
        before = view()["nav"]["distance"]
        keys(f"pinch {x} {t+337} {math.exp(pixels/125)}")
        save(name)
        wheel(math.log(out[name]["nav"]["distance"] / before, 1.2))
    print("pan, dolly, wheel, keypad and trackpad", flush=True)
    at("click", view()["origin"])
    keys("G", "X", "key-2", "Enter", "G", "Y", "key-1", "Enter", "Alt+A")
    save("unselected_start")
    drag("unselected", "middle-", 100, 0)
    drag(None, "middle-", -100, 0)
    at("click", view()["origin"])
    save("selected_start")
    drag("selected", "middle-", 100, 0)
    drag(None, "middle-", -100, 0)

    def toggle():
        at("click", view()["nav"]["viewMenu"])
        time.sleep(.2)
        at("click", view()["nav"]["orbitToggle"])
        keys("Escape")
        at("move", centre)

    toggle()
    save("around_start")
    drag("around", "middle-", 100, 0)
    drag(None, "middle-", -100, 0)
    toggle()
    keys("Cmd+Z", "Cmd+Z")
    save("restored")
    keys("F26")
    save("camera_start")
    drag("camera", "middle-", 100, 0)
    keys("F26")
    save("camera_again")
    keys("F26")
    save("camera_back")
    print("selection centre and camera exit", flush=True)

    for i, axis in enumerate("XYZ"):
        for sign in (-1, 1):
            nav = view()["nav"]
            dx, dy = nav["axes"][i]
            bx, by = nav["ball"]
            at("click", (bx + sign * dx * 26, by + sign * dy * 26))
            save(axis + str(sign))
            at("move", centre)
            # Known oblique view keeps the next axis clear of the centre.
            keys("F27", "F32", "F34")
    for n in (1, 3, 7):
        keys("F" + str(26+n))
        save("NUMPAD_" + str(n))
        keys("F35")
        save("NUMPAD_" + str(n) + "-9")
    keys("F33")
    drag("top", "middle-", 100, 0)
    keys("ctrl-F33")
    drag("bottomUp", "middle-", 0, -100)
    keys("F27", "F25")
    save("NUMPAD_PERIOD")
    capture("aligned")
    print("axis clicks and framing", flush=True)

    # Frame the cube and undo the zoom change to restore startup distance.
    wheel(math.log(view()["nav"]["distance"] / base["nav"]["distance"], 1.2))
    at("click", view()["origin"])
    for axis, key in [("front","F27"), ("side","F29"), ("back","ctrl-F27"), ("bottom","ctrl-F33")]:
        keys(key)
        v = save(axis)
        ox, oy = v["origin"]
        # Measured offsets of the projected cube centre in the Blender region.
        u, w = {"front":(.76743,.02484), "side":(1.70691,.02484),
                "back":(-.76743,.02484), "bottom":(.76743,1.70691)}[axis]
        start = (ox + (70-u)*scale, oy + (-40-w)*scale)
        for mode in ("G","GX","GY","GZ","R","S"):
            for direct, dx, dy in [("right",100,0),("up",0,-100)]:
                at("move", start)
                keys(*mode)
                at("move", (start[0] + dx*scale, start[1] + dy*scale))
                save(axis + mode + direct)
                keys("Escape")
        print(axis, flush=True)


def verify(out):
    failures = []

    def check(name, values, expected, tolerance=.01):
        if math.dist(values, expected) > tolerance * max(math.hypot(*expected), .01):
            failures.append((name, values, expected))

    base = out["base"]
    nav = base["nav"]
    density = nav["density"]
    l, t, r, b = base["body"]
    extent = max(r-l, b-t)
    check("lens", [nav["zoom"] * nav["scale"] / extent], [25/36])
    check("pivot", nav["pivot"], [957.930675, 539.933057, -4.602547], .00001)
    assert not nav["active"]
    # Measured Blender 5.1.0 inverse view matrices. Read column 2 in Blender axes.
    def back(name):
        m = out[name]["camera"]
        return [-m[8], -m[10], m[9]]

    for name, axis in {
        "base":(.8188282,-.3616649,.445779), "right":(.394785,-.8033839,.4457789),
        "left":(.8597,.2493,.4458), "up":(.8893712,-.3928227,-.2339003),
        "down":(.3651,-.1613,.9169), "NUMPAD_2":(.896467,-.395957,.198909),
        "NUMPAD_4":(.697322,-.56127,.445779), "NUMPAD_6":(.884533,-.137413,.445779),
        "NUMPAD_8":(.685388,-.302726,.662269), "NUMPAD_9":(-.818828,.361665,.445779),
        "NUMPAD_1":(0,-1,0), "NUMPAD_3":(1,0,0), "NUMPAD_7":(0,0,1),
        "NUMPAD_1-9":(0,1,0), "NUMPAD_3-9":(-1,0,0), "NUMPAD_7-9":(0,0,-1),
        "bottomUp":(0,.642788,-.766044), "panpad":(.810759,-.292377,.507135),
        "camera_press":(.651558,-.61417,.445271), "camera":(.104342,-.889295,.445271),
    }.items():
        check(name, back(name), axis, .002)
    for i, axis in enumerate("XYZ"):
        for sign in (-1, 1):
            check(axis+str(sign), back(axis+str(sign)), [sign*(j == i) for j in range(3)])
    for key in ("ball","ballup","X1","X-1","Y1","Y-1","Z1","Z-1"):
        assert out[key]["selected"] == base["selected"], key
    check("gizmo horizontal", back("ball"), back("right"))
    check("gizmo vertical", back("ballup"), back("up"))
    check("top roll", out["top"]["camera"][:3], [.766044,0,-.642788])
    assert out["NUMPAD_5"]["ortho"] and not out["right"]["ortho"]
    for name, expected in {
        "pan":(100,-100), "near":(100,-100), "shiftpad":(10,-10),
        "ctrl-NUMPAD_4":(32/density,0), "ctrl-NUMPAD_6":(-32/density,0),
        "ctrl-NUMPAD_2":(0,-25/density), "ctrl-NUMPAD_8":(0,25/density),
        "around":(0,0),
    }.items():
        initial = out.get(name+"_start",base)["origin"]
        shift = [a-b for a,b in zip(out[name]["origin"], initial)]
        check(name, shift, expected if name!="around" else (0,0), .01 if name!="around" else 1.)
    for name in ("selected", "unselected"):
        check(name, out[name]["nav"]["pivot"], nav["pivot"], .00001)
    assert out["selected"]["selected"] and not out["unselected"]["selected"]
    assert out["around"]["nav"]["around"]
    check("selection", out["around"]["nav"]["pivot"], [937.96869,539.93307,149.75747], .00001)
    assert out["camera_start"]["nav"]["active"] and not out["camera_press"]["nav"]["active"]
    for key in ("camera_press","camera","camera_again","camera_back"):
        check("scene camera " + key, out[key]["nav"]["sceneCamera"], nav["sceneCamera"], 1e-8)
    check("camera exit", out["camera_press"]["camera"], out["camera_start"]["camera"], 1e-6)
    check("camera return", out["camera_back"]["camera"], out["camera"]["camera"], 1e-6)
    start = 18.38804817
    edge = 347 - 1 / density + 5 * density
    pinch = 20 / density
    for name, expected in {
        "base":start, "WHEELUPMOUSE":start/1.2, "WHEELDOWNMOUSE":start*1.2,
        "NUMPAD_PLUS":start/1.2, "NUMPAD_MINUS":start*1.2,
        "ctrlup":start*(1-200/edge), "ctrldown":start*(1+200/edge),
        "pinch":start*(1+2*pinch/(edge-10-pinch)),
        "spread":start*(1-2*pinch/(edge-10+pinch)), "camera":11.24107,
        "NUMPAD_PERIOD":1.4*50/36*extent/min(r-l,b-t)
    }.items():
        check(name, [out[name]["nav"]["distance"]/100], [expected])

    for side, right, up, depth, rot, size in [
        ("front", (1,0,0), (0,0,1), 1, (.957688,.832364), (2.174592,1.953308)),
        ("side", (0,1,0), (0,0,1), 0, (.956328,.83266), (2.18535,1.968113)),
        ("back", (-1,0,0), (0,0,1), 1, (.959802,.831987), (2.157331,1.929739)),
        ("bottom", (1,0,0), (0,-1,0), 2, (.95517,.839656), (2.156473,1.951323)),
    ]:
        for i, direct in enumerate(("right","up")):
            for mode in ("G","GX","GY","GZ"):
                name = side + mode + direct
                m = out[name]["matrix"]
                move = [(m[12]-960)/100, m[14]/100, (540-m[13])/100]
                expected = [n*2.696414 for n in (right,up)[i]]
                if mode != "G":
                    axis = "XYZ".index(mode[1])
                    if axis == depth:
                        expected[axis] = -29.0826*i
                    expected = [v if j==axis else 0 for j,v in enumerate(expected)]
                check(name, move, expected)
            m = out[side+"R"+direct]["matrix"]
            # Positive screen-right movement from the upper-right quadrant rotates clockwise.
            axis = [right[0], -right[2], right[1]]
            vertical = [up[0], -up[2], up[1]]
            rotated = [sum(m[j*4+n]*v for j,v in enumerate(axis)) for n in range(3)]
            check(side+"R"+direct,
                  [sum(v*a for v,a in zip(rotated,basis)) for basis in [axis,vertical]],
                  [rot[i], (-1 if i==0 else 1)*math.sqrt(1-rot[i]**2)])
            check(side+"S"+direct, out[side+"S"+direct]["matrix"][0:11:5], [size[i]]*3)
    assert not failures, failures
    print("PASS Blender 5.1 navigation and transforms", flush=True)


if __name__ == "__main__":
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else EVENT.with_suffix(".navigation.json")
    out = {}
    try:
        record(out)
        verify(out)
    finally:
        path.write_text(json.dumps(out))
        print(len(out), "measured states", flush=True)
