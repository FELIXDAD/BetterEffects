"""Use the two installed examples. Only setup and readback use the project API."""
import ctypes as C
from ctypes import wintypes as W
import re
import time

from PIL import ImageGrab

from market_desktop import U, center, note, press, until

PAIR = """
var c=app.project.items.addComp("Panel check", 960, 540, 1, 4, 25);
var a=c.layers.addSolid([.11,.46,.78],"Blue",195,105,1,4);
var b=c.layers.addSolid([.95,.36,.19],"Orange",195,105,1,4);
a.property("Transform").property("Position").setValue([310,156]);
b.property("Transform").property("Position").setValue([650,391]);
c.openInViewer(); a.selected=true; b.selected=true; "pair"
"""
READ = """
var c=app.project.activeItem;
var a=c.layer(1).property("Transform").property("Position").value;
var b=c.layer(2).property("Transform").property("Position").value;
["WALK",a[0],a[1],b[0],b[1]].join(",")
"""
RIBBON = """
var c=app.project.items.addComp("Tool check", 960, 540, 1, 4, 25);
var l=c.layers.addSolid([.11,.46,.78],"Ribbon",680,250,1,4);
c.openInViewer(); l.selected=true; "ribbon"
"""
PATH = """
var l=app.project.activeItem.layer(1),ms=l.property("ADBE Mask Parade");
var v=ms.numProperties?ms.property(1).property("ADBE Mask Shape").value.vertices:[];
["WALK",ms.numProperties,v.length].concat(v).join(",")
"""


def numbers(ui, source):
    text = ui.script(source)
    raw = re.search(r"WALK,([-0-9.,]+)", text)
    assert raw and raw[1], text[:220]
    return [float(v) for v in raw[1].strip(",").split(",")]


def browsers(ui):
    candidates = set()
    def visit(window, _):
        if not U.IsWindowVisible(window):
            return True
        title = C.create_unicode_buffer(256)
        U.GetClassNameW(window, title, len(title))
        if title.value.startswith(("Chrome_WidgetWin", "Chrome_RenderWidgetHostHWND")):
            r = W.RECT()
            U.GetWindowRect(window, C.byref(r))
            if 165 < r.right-r.left < 880 and r.bottom-r.top > 75:
                candidates.add((r.left, r.top, r.right, r.bottom))
        return True
    visit = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(visit)
    for window in [ui.app.window] + ui.d.floating():
        U.EnumChildWindows(window, visit, 0)
    return sorted(candidates)


def align(ui):
    ui.close()
    ui.app.front()
    ui.script(PAIR)
    ui.d.settle(3)
    before = numbers(ui, READ)
    assert before[0] != before[2]
    ui.shot("before-panel", before)
    if not ui.find("^Align X$", .5, required=False):
        ui.d.menu("Window", "Extensions", "Align positions")
    button = ui.find("^Align X$", 10, required=False)
    windows = browsers(ui)
    ui.shot("panel-opened", windows)
    if button:
        ui.click_at(center(button[1:]), "Align X")
    else:
        # Some WebView2 builds omit child controls from the outer UIA tree.
        # The test page has a 12 px margin, 18 px label and an 8 px gap.
        assert len(windows) == 1, ("no unique panel webview", windows)
        x, y, r, b = windows[0]
        ui.click_at((x + (r-x) / 4, y + 51 * ui.app.scale()), "Align X in named test panel")
    def aligned():
        values = numbers(ui, READ)
        return values if values[0] == values[2] else None
    after = until(aligned, 10, "panel did not align both positions")
    assert before[1::2] == after[1::2] and after[0] in before[::2], (before, after)
    ui.shot("aligned", after)


def ribbon():
    image = ImageGrab.grab().convert("RGB")
    rows = []
    for y in range(120, min(image.height - 70, 790), 4):
        xs = []
        for x in range(320, min(image.width - 230, 1600), 4):
            r, g, b = image.getpixel((x, y))
            if b > 133 and b > g + 25 and g > r + 25:
                xs.append(x)
        if len(xs) > 40 and len(xs) * 4 > .83 * (xs[-1] - xs[0]):
            rows.append((xs[0], y, xs[-1]))
    if len(rows) > 9:
        i = len(rows) // 2
        return sorted(r[0] for r in rows)[i], rows[0][1], sorted(r[2] for r in rows)[i], rows[-1][1]


def draw(ui):
    ui.close()
    ui.app.front()
    press("Esc")
    ui.script(RIBBON)
    ui.d.settle(3)
    left, top, right, bottom = until(ribbon, 13, "no blue test layer")
    assert numbers(ui, PATH)[:2] == [0, 0]
    ui.shot("tool-target", [left, top, right, bottom])
    pen = ui.find(r"^Pen Tool(?:\s*\(.*\))?$")
    ui.click_at(center(pen[1:]), "Pen Tool", button="right")
    ui.shot("tool-flyout")
    item = ui.find("B.Spline Pen", 3, required=False)
    if not item:
        ui.d.hand.go(center(pen[1:]))
        ui.d.hand.press()
        time.sleep(.92)
        ui.d.hand.release()
        ui.last = None
        ui.shot("tool-hold")
        item = ui.find("B.Spline Pen")
    ui.click_at(center(item[1:]), item[0])
    def at(x, y):
        return left+(right-left)*x, top+(bottom-top)*y
    for u,v in ((.1,.7),(.28,.18),(.55,.75),(.86,.2)):
        point = at(u, v)
        note("control", xy=point)
        ui.d.hand.go(point)
        ui.d.hand.press()
        time.sleep(.35)
        ui.d.hand.release()
        ui.d.settle(1.2)
    made = numbers(ui, PATH)
    ui.shot("tool-path", made)
    assert made[0] == 1 and made[1] >= 4, ("no spline mask", made)
    ui.d.hand.drag(at(.55,.75), at(.61,.88))
    ui.d.settle(2)
    moved = numbers(ui, PATH)
    ui.shot("tool-edited", moved)
    press("Ctrl+Z")
    ui.d.settle(2)
    undo = numbers(ui, PATH)
    ui.shot("tool-undo", undo)
    assert made != moved and undo == made, ("drag/undo", made, moved, undo)
    press("V")
