"""Exercise the Blender-style viewport of an empty Better preview-tour window.

Start with --safe-mode, an isolated BAE_HOME and the same BETTER_TOUR file as the running build.
All input is scoped to the application's own event queue, including on macOS.
"""

from math import cos, dist, isclose, radians, sin
import sys
import time

from transfer_window import click, inspect, send


def near(a, b):
    return len(a) == len(b) and all(isclose(x, y, abs_tol=1e-4) for x, y in zip(a, b))


def view():
    state = inspect()
    probe = state.get("blend")
    assert probe, (state["workspace"], state["items"][:7], state["labels"][:8])
    return probe


def keys(*chords):
    for key in chords:
        send(key)
    return view()


def at(action, p):
    send(f"{action} {p[0]} {p[1]}")


def gesture(prefix, a, b):
    at("move", a)
    at(prefix + "down", a)
    at("move", b)
    at(prefix + "up", b)
    return view()


def open_scene():
    send("6", 0.85)
    state = inspect()
    if state["workspace"] == "blend":
        # Windows puts the two layout icons in the custom caption, left of
        # its three window buttons. macOS places them in the toolbar.
        width = state["width"]
        click((width - 3 * 46 - 54, 16) if sys.platform == "win32" else (width - 54, 44))
        time.sleep(1.5 if sys.platform == "win32" else 0.75)
    return view()


def navigation(base):
    x, y = base["origin"]
    centre = x, y
    orbit = gesture("middle-", centre, (x + 80, y + 30))
    assert not near(orbit["camera"][:12], base["camera"][:12]), orbit
    pan = gesture("shift-middle-", centre, (x + 42, y - 28))
    assert near(orbit["camera"][:12], pan["camera"][:12]), pan
    assert near(pan["origin"], (orbit["origin"][0] + 42, orbit["origin"][1] - 28)), pan
    zoom = gesture("ctrl-middle-", centre, (x, y - 40))
    assert near(zoom["camera"][:12], pan["camera"][:12]), zoom
    assert not near(zoom["camera"][12:], pan["camera"][12:]), zoom
    wheel = keys(f"wheel {x} {y} 0 1")
    assert not near(wheel["camera"], zoom["camera"]), wheel
    assert near(wheel["matrix"], base["matrix"]), wheel
    print("PASS orbit, pan, drag zoom and wheel", flush=True)
    for key, direction in [
        ("F27", [0, 0, 1]), ("ctrl-F27", [0, 0, -1]),
        ("F29", [-1, 0, 0]), ("ctrl-F29", [1, 0, 0]),
        ("F33", [0, 1, 0]), ("ctrl-F33", [0, -1, 0]),
        ("F35", [0, 1, 0]),
    ]:
        axis = keys(key)
        assert axis["ortho"] and near(axis["camera"][8:11], direction), (key, axis)
    assert not keys("F31")["ortho"]
    aligned = keys("F27", "F25")
    camera = keys("F26")
    assert camera["nav"]["active"] and near(camera["camera"], base["nav"]["sceneCamera"])
    assert near(keys("F26")["camera"], aligned["camera"])
    print("PASS keypad views, opposite, projection, frame and camera", flush=True)
    return aligned


def selection(state):
    x, y = state["origin"]
    left, top, _, _ = state["body"]
    blank = left + 85, top + 92
    assert len(keys("A")["selected"]) == 3
    assert not keys("Alt+A")["selected"]
    assert len(keys("ctrl-I")["selected"]) == 3
    click(blank)
    assert not view()["selected"]
    click((x, y))
    assert view()["selected"] == [state["mesh"]], view()
    at("shift-click", (x, y))
    assert not view()["selected"]
    send("B")
    box = gesture("", (x - 35, y - 35), (x + 35, y + 35))
    assert state["mesh"] in box["selected"], box
    click((x, y))
    at("move", (x + 53, y + 12))
    print("PASS object selection, clear, toggle, invert and box", flush=True)


def transforms(base):
    matrix = base["matrix"]
    moved = keys("G", "X", "key-1", "Period", "key-5", "Enter")
    assert near(moved["matrix"][12:15], [matrix[12] + 150, *matrix[13:15]]), moved
    assert near(keys("Cmd+Z")["matrix"], matrix)
    assert near(keys("G", "Z", "Minus", "key-2", "Escape")["matrix"], matrix)
    rotated = keys("R", "Z", "key-4", "key-5", "Enter")
    assert not near(rotated["matrix"][:3], matrix[:3]), rotated
    assert near(keys("Cmd+Z")["matrix"], matrix)
    scaled = keys("S", "X", "F28", "Enter")
    assert near(scaled["matrix"][:3], [2 * n for n in matrix[:3]]), scaled
    assert near(scaled["matrix"][4:], matrix[4:]), scaled
    assert near(keys("Cmd+Z")["matrix"], matrix)
    send("S")
    send("key-5")
    at("right-click", base["origin"])
    assert near(view()["matrix"], matrix)
    print("PASS numeric G/R/S, axis lock, escape, right-click and undo", flush=True)


def edit(base):
    editing = keys("Tab")
    assert editing["edit"] and editing["vertices"] > 0, editing
    assert keys("Alt+A")["vertices"] == 0
    assert keys("A")["vertices"] == editing["vertices"]
    moved = keys("G", "Y", "key-1", "Enter")
    assert moved["offsets"] > 0 and near(moved["matrix"], base["matrix"]), moved
    assert not keys("Tab")["edit"]
    assert keys("Cmd+Z")["offsets"] == 0
    print("PASS edit mode, vertex movement and undo", flush=True)


def calibration(base):
    """Blender 5.1 factory settings, obtained in a separate native window."""
    x, y = base["origin"]
    at("move", (x, y))
    front = keys("F27", "F25")
    assert front["ortho"]
    x, y = front["origin"]
    horizontal = gesture("middle-", (x, y), (x + 40, y))
    a = radians(16)
    assert near(horizontal["camera"][8:11], (sin(a), 0, cos(a))), horizontal
    assert not horizontal["ortho"]
    send("F27")
    vertical = gesture("middle-", (x, y), (x, y - 40))
    assert near(vertical["camera"][8:11], (0, -sin(a), cos(a))), vertical
    b = radians(15)
    for key, direction in [
        ("F28", (0, -sin(b), cos(b))), ("F34", (0, sin(b), cos(b))),
        ("F30", (sin(b), 0, cos(b))), ("F32", (-sin(b), 0, cos(b))),
    ]:
        stepped = keys("F27", key)
        assert stepped["ortho"] and near(stepped["camera"][8:11], direction), (key, stepped)
    eye = keys("F27", "F31")
    pivot = front["camera"][12:15]
    def depth(v):
        return dist(pivot, v["camera"][12:15])
    wheel = keys(f"wheel {x} {y} 0 1")
    assert isclose(depth(eye) / depth(wheel), 1.2, rel_tol=1e-5), wheel
    # Drag up 20 points at two different offsets from the header.
    for offset in (183.5, 343.5):
        y = front["body"][1] + offset
        prior = view()
        dolly = gesture("ctrl-middle-", (x, y), (x, y - 20))
        density = front["nav"]["density"]
        length = offset - 1 / density + 5 * density
        assert isclose(depth(dolly) / depth(prior), 1 - 40 / length, rel_tol=1e-5), dolly
    print("PASS measured turntable, keypad pitch/yaw, dolly and wheel ratio", flush=True)


def focus_and_planes(base):
    x, y = base["origin"]
    centre = base["matrix"][12:15]
    at("move", (base["body"][2] + 45, y))
    send("G")
    at("move", (x + 54, y))
    assert near(view()["matrix"], base["matrix"])
    print("PASS panel hover owns the key", flush=True)
    keys("G", "Z", "Minus", "Period", "key-5")
    at("click", (x + 56, y))
    moved = view()
    assert near(moved["matrix"][12:15], (centre[0], centre[1] + 50, centre[2])), moved
    assert near(keys("Cmd+Z")["matrix"], base["matrix"])
    print("PASS signed Z, click confirm and undo", flush=True)
    keys("S", "Shift+Z", "key-2", "Enter")
    s = view()
    assert near([s["matrix"][i] for i in [0, 5, 10]], [2., 1., 2.]), s
    print("PASS constrained XY plane", flush=True)
    assert near(keys("Cmd+Z")["matrix"], base["matrix"])


def run():
    base = open_scene()
    aligned = navigation(base)
    selection(aligned)
    transforms(aligned)
    edit(aligned)
    calibration(view())
    focus_and_planes(view())


if __name__ == "__main__":
    run()
