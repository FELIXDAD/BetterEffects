"""Walk both kinds of BAE menus by hovering. Do not invoke menu entries."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import traceback

DISPLAYS = ((1920, 1080, 100), (1920, 1080, 150), (1366, 768, 100))
ROOTS = {
    "bar": ("File", "Edit", "Composition", "Layer", "Effect", "Animation", "View", "Window", "Help"),
    "popup": ("Project", "Layer", "Keyframe", "Viewer", "Effect Controls", "Text", "Dropdown"),
}


def name(display):

    return "%dx%d-%d" % display


@dataclass(frozen=True)
class Row:
    index: int
    title: str
    enabled: bool
    child: int = 0
    rect: tuple = ()


def targets(rows):
    # Disabled entries cannot take focus. Preserve their names in the evidence.
    on = [r for r in rows if r.enabled]
    return [r for r in on if r == on[0] or r == on[-1] or r.child]


def center(rect):
    l, t, r, b = rect
    return (l+r)//2, (t+b)//2


def arrow(frame, dpi, up):
    # On a tall Windows menu the scroll arrow is in the checkmark gutter.
    l, t, _, b = frame
    return l + round(26*dpi/96), t + round(11*dpi/96) if up else b - round(11*dpi/96)


def require(good, detail):
    if not good:
        raise AssertionError(str(detail))


def poll(fn, seconds=1.6):
    end = time.monotonic() + seconds
    while True:
        result = fn()
        if result or time.monotonic() >= end:
            return result
        time.sleep(.045)


class Evidence:
    def __init__(self, out):
        self.out, self.seq = out, 0

    def write(self, path, detail, ok=True, shot=None):
        self.seq += 1
        picture = ""
        if shot is not None:
            picture = f"{self.seq:04}.png"
            shot.save(self.out / picture)
        print(self.seq, ok, path, detail, flush=True)
        with (self.out / "menus.jsonl").open("a", encoding="utf-8") as file:
            file.write(json.dumps(dict(path=path, ok=ok, detail=str(detail), image=picture), ensure_ascii=False)+"\n")

    def fail(self, path, error):
        from PIL import ImageGrab
        traceback.print_exc()
        self.write(path, f"{type(error).__name__} {error}", False, ImageGrab.grab())


class Native:
    """Inspect the live HMENU, including Windows' own idea of the hot item."""
    def __init__(self, walk, log):
        from bae_window import U
        self.u, self.d, self.win, self.log = U, walk.d, walk.app.window, log
        U.GetMenu.restype = U.GetSubMenu.restype = W.HMENU
        U.GetMenu.argtypes = [W.HWND]
        U.GetSubMenu.argtypes = [W.HMENU, C.c_int]
        U.GetMenuItemCount.argtypes = [W.HMENU]
        U.GetMenuStringW.argtypes = [W.HMENU, W.UINT, W.LPWSTR, C.c_int, W.UINT]
        U.GetMenuState.argtypes = [W.HMENU, W.UINT, W.UINT]
        U.GetMenuItemRect.argtypes = [W.HWND, W.HMENU, W.UINT, C.POINTER(W.RECT)]
        U.MenuItemFromPoint.argtypes = [W.HWND, W.HMENU, W.POINT]
        U.SendMessageTimeoutW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, C.POINTER(C.c_size_t)]

    def popups(self):
        found = {}
        for window in self.d.menus():
            m = C.c_size_t()
            if self.u.SendMessageTimeoutW(window, 0x1e1, 0, 0, 2, 300, C.byref(m)) and m.value:
                found[m.value] = window
        return found

    def rows(self, menu):
        rows = []
        for i in range(self.u.GetMenuItemCount(menu)):
            label = C.create_unicode_buffer(512)
            self.u.GetMenuStringW(menu, i, label, len(label), 0x400)
            state = self.u.GetMenuState(menu, i, 0x400)
            if state == -1 or state & 0x800 and not self.u.GetSubMenu(menu, i):
                continue
            title = label.value.partition("\t")[0].replace("&", "") or f"#{i}"
            rows.append(Row(i, title, not (state & 3), self.u.GetSubMenu(menu, i)))
        return rows

    def rect(self, menu, row, window=None):
        r = W.RECT()
        require(self.u.GetMenuItemRect(window, menu, row.index, C.byref(r)), f"no rect {row.title}")
        return r.left, r.top, r.right, r.bottom

    def point(self, menu, row):
        window = self.popups().get(menu)
        require(window, f"popup closed before {row.title}")
        frame = W.RECT()
        self.u.GetWindowRect(window, C.byref(frame))
        from press_keys import press
        dpi = self.u.GetDpiForWindow(self.win)
        bounds = frame.left, frame.top, frame.right, frame.bottom
        start = time.monotonic()
        l,t,r,b = self.rect(menu,row)
        x,y = center((l,t,r,b))
        if (frame.top <= t < b <= frame.bottom and 0 <= t < b <= self.d.hand.size[1]
                and self.u.MenuItemFromPoint(None,menu,W.POINT(x,y)) == row.index):
            return x,y
        rows = self.rows(menu)
        def hot():
            return [q.index for q in rows if (s := self.u.GetMenuState(menu,q.index,0x400)) != -1 and s & 0x80]
        # Drive the native selection itself, including wrap at the first item.
        # Home/End can leave the old row highlighted. Read back every move.
        ids = [q.index for q in rows]
        route = []
        for attempt in range(len(ids)+3):
            current = hot()
            route.append(current)
            if current == [row.index]:
                break
            key = "Down"
            if len(current)==1:
                dist = (ids.index(row.index)-ids.index(current[0]))%len(ids)
                key = "Up" if dist > len(ids)//2 else "Down"
            press(key)
            poll(lambda: hot()!=current, .22)
        print("Keyboard route", row.title, row.index, route, self.rect(menu, row), flush=True)
        require(hot()==[row.index], f"could not select {row.title} using arrow keys: {route}")
        if self.log is None:
            # The dialog survey only navigates to a fixed allowlist of commands.
            return None
        from PIL import ImageGrab
        time.sleep(.15)
        self.log.write(["Keyboard",row.title],f"#{row.index} selected in {menu} with arrow keys",
                       shot=ImageGrab.grab())
        # The menu survey additionally checks a genuine mouse highlight.
        # Never pass a row on keyboard selection alone.
        height = b-t
        pad = max(8, round(21*dpi/96))
        bottom = min(frame.bottom,self.d.hand.size[1])-pad
        top = max(frame.top,0)+pad
        require(bottom-top>2*height,f"short popup {bounds}")
        ys = list(range(bottom, top, -max(3,height//3)))
        hit = lambda p:self.u.MenuItemFromPoint(None,menu,W.POINT(x,p))
        hits = [p for p in ys if hit(p)==row.index]
        print("Menu scan", row.title, [(p,hit(p)) for p in ys[::4]], flush=True)
        self.d.hand.put(x,(top+bottom)//2)
        time.sleep(.1)
        if hot() == [row.index]:
            self.d.hand.put(x,(top+bottom)//2+height)
            time.sleep(.12)
        require(hot()!=[row.index], f"could not move away from {row.title}")
        if hits:
            ys.insert(0,hits[len(hits)//2])
        for p in ys:
            self.d.hand.put(x,p)
            time.sleep(.045)
            if hot() == [row.index]:
                time.sleep(.06)
                if hot() == [row.index]:
                    return x,p
        raise AssertionError(f"keyboard reached {row.title} but no mouse highlight at {l,t,r,b}")

    def visit(self, menu, path):
        from PIL import ImageGrab
        from press_keys import press
        require(poll(lambda: menu in self.popups()), f"submenu did not open: {path}")
        rows = self.rows(menu)
        require(rows, f"empty menu {path}")
        if len(path) == 1 and path[0] in SIGNATURES:
            require(all(any(t in r.title for r in rows) for t in SIGNATURES[path[0]]),
                    f"wrong menu for {path}, got {[r.title for r in rows]}")
        self.log.write(path, f"{len(rows)} 项，禁用 {[r.title for r in rows if not r.enabled]}", shot=ImageGrab.grab())
        for row in targets(rows):
            trail = [*path, row.title]
            try:
                x, y = self.point(menu, row)
                self.d.hand.put(x, y)
                def hot():
                    return [r for r in rows if (s := self.u.GetMenuState(menu, r.index, 0x400)) != -1 and s & 0x80]
                poll(lambda: hot() == [row])
                actual = hot()
                require(actual == [row], f"expected {row.title} #{row.index} at {x,y}, lit {actual}")
                time.sleep(.065)
                self.log.write(trail, f"#{row.index} → {actual[0].title} {x,y}", shot=ImageGrab.grab())
                if row.child:
                    self.visit(row.child, trail)
            except Exception as error:
                self.log.fail(trail, error)
            finally:
                if row.child and row.child in self.popups():
                    press("Esc")
                    poll(lambda: row.child not in self.popups())

    def bar(self):
        from PIL import ImageGrab
        from press_keys import press
        menu = self.u.GetMenu(self.win)
        rows = self.rows(menu)
        require(rows, "no native menu bar")
        for row in rows:
            try:
                require(row.child and row.enabled, f"unavailable menu title {row}")
                self.log.write([row.title], "展开前", shot=ImageGrab.grab())
                self.d.hand.click(center(self.rect(menu, row, self.win)))
                self.visit(row.child, [row.title])
            except Exception as error:
                self.log.fail([row.title], error)
            finally:
                press("Esc Esc Esc")
                time.sleep(.15)


# Mark the menus that must be present. A blank panel's menu is not evidence for a layer.
SIGNATURES = {
    "Project": ("New Comp from Selection", "Rename"),
    "Layer": ("Transform", "Scene Edit Detection"),
    "Keyframe": ("Go To Keyframe Time", "Keyframe Assistant"),
    "Viewer": ("New", "Composition Mini-Flowchart"),
    "Effect Controls": ("Reset", "Remove Effect"),
    "Text": ("Edit Text", "Reveal Source Text"),
}
def submenus(rows):
    # The drawn submenu's accessible name includes the BAE arrow. Leaf
    # names can also occur in the bar (File..., Effect, Transform).
    return [r for r in rows if r.enabled and r.title.rstrip().endswith("›")]


def distinct(nodes, baseline):
    return [n for n in nodes if (n.title, n.rect) not in baseline]


def identities(rows):
    return {(r.title, r.rect) for r in rows}


def canonical(text):
    return text.split("\t")[0].strip(" ›….")


class Drawn:
    """AccessKit supplies the names/rectangles. The pixels verify actual hover."""
    def __init__(self, walk, log, native):
        self.walk, self.log, self.native = walk, log, native
        self.hand = walk.d.hand
        self.panels = walk.d.panels
        self.panels.request.AddProperty(30010)  # UIA_IsEnabledPropertyId
        self.deadline = 0
        self.seen = set()
        self.controls = set()
        self.visited = set()

    def nodes(self):
        try:
            return self.read_once()
        except C.COMError as error:
            if error.hresult != -2147220991:
                raise
            print("Refresh the stale UIA cache",error)
            time.sleep(.5)
            return self.read_once()

    def read_once(self):

        a = self.panels
        root = a.a.ElementFromHandle(a.window)
        found = root.FindAllBuildCache(4, a.a.CreateTrueCondition(), a.request)
        rows = []
        for i in range(found.Length):
            node = found.GetElement(i)
            r, title = node.CachedBoundingRectangle, node.CachedName
            if (not title or title.startswith("paste-keys") or r.bottom <= r.top or r.right <= r.left):
                continue
            rows.append(Row(node.CachedControlType, title, bool(node.CachedIsEnabled),
                            rect=(r.left, r.top, r.right, r.bottom)))
        return rows

    def lines(self, before, parent=None):
        rows = distinct(self.nodes(), before)
        # Exclude window captions, accessibility hints and underlying layout shifts.
        menu = [r for r in rows if r.index in (50000, 50002, 50007, 50011, 50013, 50019, 50024)
                and 3 < r.rect[3]-r.rect[1] < 70]
        if parent:
            menu = [r for r in menu if r.rect[2] <= parent.rect[0]+14 or r.rect[0] >= parent.rect[2]-14]
            # An informational submenu (e.g. effect About) contains only static text.
            if not menu and canonical(parent.title) == "About":
                menu = [Row(r.index, r.title, False, rect=r.rect) for r in rows if r.index == 50020]
        return list(dict.fromkeys(menu))

    def reveal(self, item, before, parent, force=0):
        # The accessibility tree can include rows outside the clip rectangle.
        window = self.walk.bounds(self.walk.app.window)
        width, height = self.hand.size
        top = round(43*self.walk.app.scale())
        bottom = min(window[3], height)-9
        for _ in range(7):
            x, y = center(item.rect)
            if not force and 0 < x < width and top <= y < bottom:
                return item
            previous = item.rect
            up = force > 0 if force else y < top
            # Work inside the scrolling column, including when a submenu
            # starts half-way down the screen.
            visible = [r for r in self.lines(before, parent) if r.rect[0] <= x < r.rect[2]
                       and top+6 < center(r.rect)[1] < bottom-6]
            require(visible, f"no visible row in {item.title} column")
            anchor = visible[min(3, len(visible)//2)]
            self.hand.put(*center(anchor.rect))
            time.sleep(.16)
            for _ in range(8):
                self.hand.event(0x800, 120 if up else -120)
                time.sleep(.045)
            time.sleep(.55)
            matches = [r for r in self.lines(before, parent) if r.title == item.title]
            if not matches or matches[0].rect == previous:
                break
            item, force = matches[0], 0
        raise AssertionError(f"unreachable {item.title} at {item.rect} in {window}")

    def edge(self, row, rows, path):
        from PIL import ImageChops, ImageGrab
        at = center(row.rect)
        l, t, r, b = row.rect
        # A radio or check mark only lights the small glyph on the left.
        icon = row.index in (50002, 50013)
        area = (l+1, t+1, min(r-1, l+b-t) if icon else r-1, b-1)
        # Clear an existing highlight before moving back into the target.
        neighbours = [n for n in rows if n.rect != row.rect and n.rect[0] == l and
                      0 < center(n.rect)[1] < self.hand.size[1]-45 and not n.title.endswith("›")]
        near = min(neighbours, key=lambda n: abs(n.rect[1]-t), default=None)
        # Virtual GPUs may present the preceding cursor position a frame late.
        # Wait for the neighbour's highlight to settle, then move inside the target.
        from bae_window import U
        away = center(near.rect) if near else (l-2, at[1])
        def glide(point):
            x,y = point
            self.hand.put(x-1,y)
            time.sleep(.10)
            self.hand.put(x+1,y)
            time.sleep(.13)
            self.hand.put(x,y)
            time.sleep(.26)
        def selected(image):
            # A blue selected row remains blue while the pointer is over other rows.
            return sum(b > 180 and b > g + 40 and g > r + 35
                       for r,g,b in image.convert("RGB").getdata()) > .35 * image.width * image.height
        away = center(next((n for n in reversed(rows)
                            if n.enabled and n.rect != row.rect and n.rect[0]==l and not n.title.endswith("›")),
                           near).rect) if near else away
        glide(away)
        # Keep moving within a different enabled row until the virtual GPU
        # has actually had a chance to clear the original highlight.
        for dx in (-5, 5, -4, 4, 0):
            self.hand.put(away[0]+dx,away[1])
            time.sleep(.32)
        time.sleep(1.0)
        ImageGrab.grab().save(self.log.out/f"away-{self.log.seq+1:04d}.png")
        before = ImageGrab.grab(area)
        if selected(before):
            before.save(self.log.out/f"prior-{self.log.seq+1:04d}.png")
        glide(at)
        def marked():
            after = ImageGrab.grab(area)
            diff = ImageChops.difference(after, before).convert("L")
            count = sum(diff.histogram()[6:])
            if count > .12 * diff.width * diff.height:
                return f"变化 {count} 像素"
            if selected(before) and selected(after):
                # Confirm the target at the real cursor in the provider's hit test.
                from comtypes.gen import UIAutomationClient as A
                pt = W.POINT()
                require(U.GetCursorPos(C.byref(pt)), "GetCursorPos")
                require(max(abs(pt.x-at[0]),abs(pt.y-at[1])) <= 2, (pt.x,pt.y,at))
                native_pt = A.tagPOINT(pt.x,pt.y)
                hit = self.panels.a.ElementFromPoint(native_pt)
                box = hit.CurrentBoundingRectangle
                reported = box.left,box.top,box.right,box.bottom
                if hit.CurrentName==row.title and reported == row.rect and hit.CurrentIsEnabled:
                    return f"蓝色选中态不变，光标下读回 {hit.CurrentName} {reported}"
            return False
        def approach():
            self.hand.put(at[0]+1,at[1])
            time.sleep(.10)
            self.hand.put(*at)
            return marked()
        for dx in (-5, 5, -4, 4, 0):
            self.hand.put(at[0]+dx,at[1])
            time.sleep(.28)
        changed = marked() or poll(approach, 3.5)
        actual = [r.title for r in self.nodes() if r.rect == row.rect]
        require(changed and row.title in actual,
                f"expected {row.title} at {at}, visible {actual}, hover changed pixels={changed}")
        self.log.write([*path, row.title], f"{at} → {actual}, {changed}", shot=ImageGrab.grab())


    def visit(self, path, before, rows, parent=None):
        from PIL import ImageGrab
        require(len(path) <= 9, f"recursive popup {path}")
        require(rows, f"no popup rows for {path}")
        print("POPUP", path, rows, flush=True)
        self.visited.add(tuple(map(canonical, path)))
        self.log.write(path, f"{len(rows)} 项，禁用 {[r.title for r in rows if not r.enabled]}", shot=ImageGrab.grab())
        on = [r for r in rows if r.enabled and r.index != 50019]
        if len(path) == 1:
            for title in SIGNATURES.get(path[0], ()):
                if not any(title in r.title for r in rows):
                    self.log.write(path, f"missing {title}, got {[r.title for r in rows]}", False)
        title = {"Viewer":"New ›", "Effect Controls":"Reset"}.get(path[0])
        if title:
            targets=[x for x in on if x.title==title]
            require(len(targets)==1, (title,on))
        elif path[-1]=="Fill Color ›":
            targets=on[:1]+on[-1:]
            require([x.title for x in targets]==["RGB","Opacity"],targets)
        else:
            targets=[]
        for item in targets:
            try:
                current = self.reveal(item, before, parent)
                live = self.lines(before, parent) if current.rect != item.rect else rows
                try:
                    self.edge(current, live, path)
                except AssertionError:
                    # An interior clip can hide a row even within screen bounds.
                    if len(rows) < 14:
                        raise
                    current = self.reveal(current, before, parent, 1 if item == on[0] else -1)
                    self.edge(current, self.lines(before, parent), path)
            except Exception as error:
                self.log.fail([*path, item.title], error)

        if path[0]!="Text" or path[-1]=="Fill Color ›":
            return
        wanted="Animate Text ›" if len(path)==1 else "Fill Color ›"
        candidates=[x for x in submenus(on) if x.title==wanted]
        require(len(candidates)==1,(wanted,on))
        for item in candidates:
            if time.monotonic() >= self.deadline:
                self.log.write(path, f"超过本入口时限，未展开 {item.title}", False)
                return
            try:
                now = self.lines(before, parent)
                current = next((r for r in now if r.title == item.title), item)
                current = self.reveal(current, before, parent)
                self.hand.put(*center(current.rect))
                time.sleep(.55)
                baseline = before | identities(rows) | identities(
                    r for r in now if abs(r.rect[0]-current.rect[0]) < 18)
                child = poll(lambda: self.lines(baseline, current), 1.3)
                if child:
                    self.visit([*path, current.title], baseline, child, current)
                else:
                    self.log.write([*path, item.title], "未弹出子菜单", False, ImageGrab.grab())
            except Exception as error:
                self.log.fail([*path, item.title], error)

    def open(self, path, at, right=True):
        from PIL import ImageGrab
        from press_keys import press
        try:
            self.deadline = time.monotonic() + (520 if path[0] == 'Layer' else 120)
            self.walk.d.settle(seconds=1)
            before = identities(self.nodes())
            self.log.write(path, f"展开前 {at}", shot=ImageGrab.grab())
            self.walk.click(at, right=right)
            poll(lambda: self.walk.d.menus(), .42)
            if self.walk.d.menus():
                menu, = self.native.popups()
                self.native.visit(menu, path)
            else:
                poll(lambda: self.lines(before), 2)
                time.sleep(.48)
                self.visit(path, before, self.lines(before))
        except Exception as error:
            self.log.fail(path, error)
        finally:
            press("Esc Esc Esc")
            time.sleep(.8)


    def text(self):
        from PIL import ImageChops, ImageGrab
        self.walk.js('var c=app.project.activeItem;var t=c.layers.addText("TEST");t.name="Title";'
                     'var p=t.property("ADBE Text Properties").property("ADBE Text Document");'
                     'var v=p.value;v.fontSize=44;v.fillColor=[1,1,0];p.setValue(v);'
                     't.position.setValue([280,190]);t.selected=true;1;')
        self.walk.tap("^Layer 1 .*Title”$")
        if self.walk.find("^Horizontal Type Tool"):
            self.walk.tap("^Horizontal Type Tool")
        else:
            self.walk.key("Ctrl+T")
        time.sleep(1)
        def glyph():
            screen = ImageGrab.grab().convert("RGB")
            w, h = screen.size
            left, top = int(w*.3), int(h*.16)
            r, g, b = screen.crop((left, top, int(w*.7), int(h*.61))).split()
            glyphs = ImageChops.subtract(ImageChops.darker(r, g), b).point(lambda n: 255 if n > 140 else 0)
            box = glyphs.getbbox()
            if box and sum(glyphs.histogram()[1:])>60:
                x,y = center(box)
                inside = ((xx,yy) for yy in range(box[1]+1,box[3]-1) for xx in range(box[0]+1,box[2]-1)
                          if all(glyphs.getpixel((xx+dx,yy+dy)) for dx,dy in [(0,0),(-1,0),(1,0),(0,1),(0,-1)]))
                point = min(inside, key=lambda a: (a[0]-x)**2+(a[1]-y)**2, default=None)
                if point:
                    print("text bounds",left,top,box,point, flush=True)
                    return left+point[0],top+point[1]
        point = poll(glyph, 15)
        require(point, "no yellow text in viewer")
        return point

    def dropdowns(self, stage):
        extra = {"Fast Previews", "Show Channel and Color Management Settings", "Choose Grid and Guide Options"}
        width, height = self.hand.size
        fields = [r for r in self.nodes() if r.enabled and (
            r.index == 50003 or r.title in extra or re.search(r'(?:Seal|Red”) · (Label|Mode|Parent & Link|Track Matte)$', r.title)
        ) and 0 < center(r.rect)[0] < width and 0 < center(r.rect)[1] < height-35]
        print("FIELDS", stage, fields)
        for field in fields:
            key = field.title, field.rect
            if key in self.controls:
                continue
            # Re-read before each click. A collapsed panel can move its neighbours.
            if field not in self.nodes():
                self.log.write(["Dropdown", field.title], f"moved since enumeration: {field.rect}", False)
                continue
            self.controls.add(key)
            self.seen.add(field.title)
            self.open(["Dropdown", field.title], center(field.rect), right=False)

    def animator(self):
        # The nested font-axis case in motion_menus.py. Create an animator in
        # the fixture so we never invoke an action by clicking a menu item.
        from bae_window import write
        from use_mouse import TIMELINE
        w = self.walk
        w.js('var c=app.project.activeItem;var t=c.layers.addText("Axes");t.name="Axes";'
             'var tp=t.property("ADBE Text Properties");var p=tp.property("ADBE Text Document");'
             'var v=p.value;v.font="Bahnschrift";p.setValue(v);'
             'var a=tp.property("ADBE Text Animators").addProperty("ADBE Text Animator");'
             'a.property("ADBE Text Selectors").addProperty("ADBE Text Selector");'
             'a.property("ADBE Text Animator Properties").addProperty("ADBE Text Rotation");'
             't.selected=true;1;')
        w.tap("^Layer 1 .*Axes”$")
        w.click(w.d.middle("^Search$", TIMELINE))
        w.key("Ctrl+A")
        write("Range Selector")
        w.d.settle()
        at = w.d.middle("“Axes” · Add:$", TIMELINE)
        self.open(["Dropdown", "Animator Add"], at, right=False)
        require(("Dropdown", "Animator Add", "Property", "Variable Font Axes") in self.visited,
                "Add > Property > Variable Font Axes was not reached")

    def popup(self):
        w = self.walk
        red = r"Layer \d+ .*Red”$"
        for root in ROOTS["popup"]:
            try:
                if root == "Project":
                    at = center(w.box("^Seal$"))
                elif root == "Layer":
                    w.tap(red)
                    at = center(w.box(red))
                elif root == "Keyframe":
                    w.tap(red)
                    if not w.find("Position · Keyframe"):
                        w.key("U")
                    at = center(w.box("Position · Keyframe", -1))
                elif root == "Viewer":
                    width, height = self.hand.size
                    at = round(width*.44), round(height*.34)
                elif root == "Effect Controls":
                    w.tap(red)
                    if not w.find("Fill.*· Effect$"):
                        w.key("F3")
                    fx = w.box("Fill.*· Effect$")
                    # The FX checkbox is beside the title. Only the title owns the menu.
                    at = center(next(box for box in w.find("^Fill$") if abs(center(box)[1]-center(fx)[1]) < 8))
                elif root == "Text":
                    at = self.text()
                    require(at, "missing text target")
                else:
                    w.key("V")
                    w.tap(red)
                    self.dropdowns("switches")
                    if not w.find("Red.* · Mode$"):
                        w.key("F4")
                    w.box("Red.* · Mode$")
                    self.dropdowns("modes")
                    require(any(n.endswith(" · Mode") for n in self.seen), f"missing Mode {self.seen}")
                    continue
                self.open([root], at)
                if root == "Project":
                    self.dropdowns("project")
            except Exception as error:
                self.log.fail([root], error)
                w.key("Esc")
        return
        try:
            self.animator()
        except Exception as error:
            self.log.fail(["Dropdown", "Animator Add"], error)


def scan(args, display):
    from bae_window import U
    from seal_cases import Walk
    from change_scale import scale
    from PIL import ImageGrab
    from seal_014 import resolution
    log = Evidence(args.out)
    walk = Walk(args.exe, args.out)
    try:
        width, height, percent = display
        resolution(width, height)
        time.sleep(1)
        if scale() != percent:
            scale(percent)
        time.sleep(2)
        walk.scene('l.position.setValueAtTime(0,[100,80]);l.position.setValueAtTime(1,[420,200]);'
                   'l.property("Effects").addProperty("ADBE Fill");l.selected=true;')
        actual = (U.GetSystemMetrics(0), U.GetSystemMetrics(1), U.GetDpiForWindow(walk.app.window))
        require(actual == (width, height, percent*96//100), f"requested {display}, got {actual}")
        walk.before()
        log.write(["Start"], f"{actual} {os.getenv('SEAL_REV', '')}")
        native = Native(walk, log)
        if args.lane == "bar":
            native.bar()
        else:
            Drawn(walk, log, native).popup()
        log.write(["End"], "完成", shot=ImageGrab.grab())
    except Exception as error:
        log.fail(["Desktop"], error)
    finally:
        walk.stop()


def run(args):
    from bae_window import U
    from change_scale import scale
    from seal_014 import resolution
    original = (U.GetSystemMetrics(0), U.GetSystemMetrics(1), scale())
    try:
        for index, display in enumerate(DISPLAYS):
            out = args.out / (args.lane + "-" + name(display))
            out.mkdir(parents=True)
            with (out / "walk.log").open("w", encoding="utf-8") as file:
                child = subprocess.Popen([sys.executable, "-u", __file__, args.exe, out,
                                          "--lane", args.lane, "--display", str(index)],
                                         stdout=file, stderr=subprocess.STDOUT)
                try:
                    code = child.wait(1200)
                    require(code == 0, f"exit {code}")
                except subprocess.TimeoutExpired:
                    subprocess.run(["taskkill", "/T", "/F", "/PID", str(child.pid)], timeout=15)
                    Evidence(out).write(["Timeout"], "1200 s", False)
                except Exception as error:
                    Evidence(out).write(["Runner"], str(error), False)
    finally:
        if scale() != original[2]:
            scale(original[2])
        resolution(*original[:2])


def check_folder(folder, lane):
    entries = []
    output = folder / "menus.jsonl"
    if output.is_file():
        for line in output.read_text(encoding="utf-8").splitlines():
            entries.append(json.loads(line))
    missing = []
    for root in ("Start", *ROOTS[lane], "End"):
        if not any(r["path"][0] == root for r in entries):
            missing.append(root)
    for root in ROOTS[lane]:
        found = [r for r in entries if r["path"][0] == root]
        if found and not any(len(r["path"]) >= 2 + int(root == "Dropdown") for r in found):
            missing.append(root + " 高亮读回")
    if not (folder / "before.png").is_file():
        missing.append("before.png")
    for item in entries:
        if item["image"] and not (folder / item["image"]).is_file():
            missing.append(item["image"])
    return entries, missing


def report(out, lanes):
    ok = True
    content = ["# Windows 菜单走查", "", "|分组|屏幕与缩放|逐项记录|失败|缺失|", "|---|---|---:|---:|---|"]
    for lane in lanes:
        for display in DISPLAYS:
            key = lane + "-" + name(display)
            folders = [p for p in out.rglob(key) if p.is_dir()]
            folder = folders[0] if len(folders) == 1 else out / "missing"
            entries, missing = check_folder(folder, lane)
            errors = [r for r in entries if not r["ok"]]
            if missing or errors:
                ok = False
            content.append(f"|{lane}|{name(display)}|[{len(entries)}]({folder.relative_to(out)}/lines.md)|"
                           f"{len(errors)}|{', '.join(missing)}|")
            if entries:
                rows = [f"# {key}", ""]
                for r in entries:
                    detail = " / ".join(r["path"]) + "　" + r["detail"]
                    link = f"[截图]({r['image']})" if r["image"] else ""
                    rows.append(f"- {'通过' if r['ok'] else '失败'} {detail} {link}")
                (folder / "lines.md").write_text("\n".join(rows)+"\n", encoding="utf-8")
    (out / "menus.md").write_text("\n".join(content)+"\n", encoding="utf-8")
    print("\n".join(content))
    return 0 if ok else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--lane", choices=tuple(ROOTS))
    parser.add_argument("--display", type=int, choices=range(len(DISPLAYS)))
    parser.add_argument("--report", action="store_true")
    args = parser.parse_args()
    if args.report:
        return report(args.out, ROOTS)
    if not (args.lane and sys.platform == "win32" and os.getenv("GITHUB_ACTIONS") == "true"):
        parser.error("Use a disposable Windows CI desktop")
    if args.display is not None:
        scan(args, DISPLAYS[args.display])
        return 0
    run(args)
    return report(args.out, [args.lane])


if __name__ == "__main__":
    sys.exit(main())
