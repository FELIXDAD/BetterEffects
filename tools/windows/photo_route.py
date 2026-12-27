"""One small piece of work in BPS from its beginning to its end, done for real in its window (Windows).

    python tools/windows/photo_route.py path/to/bps.exe out_folder picture.psd [--lang zh]

Opens a .psd from the Home screen, changes its layers, selects, paints and erases, goes back in the
history, saves a .psd and the project, ends BPS and opens both again. Every step is a click or a key
that SendInput sends, as a hand would. After each it says whether the project is as it should be
(asked for over the agent port), and of what is not made yet whether BPS says so. Takes the keyboard and
the pointer: only for a computer nobody uses. Prints a RESULT line for each; ends with 1 where one is not
as it should be.
"""

import argparse
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bae_window import Bae, Results, until, write  # noqa: E402
from press_keys import Panels, press  # noqa: E402
from use_mouse import Mouse  # noqa: E402

# The panels at the right, the canvas: of 1920 x 1032 points.
RIGHT = (1500, 80, 1920, 1032)
CANVAS = (50, 80, 1600, 1032)


class Route(Mouse):
    def __init__(self, bae, results):
        super().__init__(bae, bae.home)
        self.results = results

    def photos(self):
        return self.found("Photo")

    def photo_layers(self):
        return self.found("PhotoLayer")

    def found(self, kind):
        text = self.bae.tool("prim_find", prim_type=kind, limit=500)
        try:
            return [m["path"] for m in json.loads(text)["matches"]]
        except (ValueError, KeyError):
            return []

    def said(self, path):
        """All that the project says of `path`."""
        return self.bae.tool("stage_describe", root=path, detail="full", max_chars=200000)

    def named(self, name):
        """The path of the layer with this name."""
        for path in self.photo_layers():
            if f'"{name}"' in self.bae.tool("stage_describe", root=path, detail="full", max_chars=4000):
                return path
        return None

    def step(self, text, good):
        self.results.add(bool(good), text)
        self.bae.shot(re.sub(r"\W+", "_", text)[:40])
        return good

    def changes(self, text, does, want=None, undo=True):
        """`does` changes the document: what it says is another then, has `want` in it, and is as it was
        after Ctrl+Z."""
        photo = self.photos()[0]
        before = self.said(photo)
        does()
        after = until(lambda: (now := self.said(photo)) != before and now, 20, None)
        self.settle()
        after = self.said(photo) if after else None
        good = after and (want is None or re.search(want, after))
        self.step(text, good)
        if after and not good:
            print("what it says now:", self.differ(before, after), flush=True)
        if after and undo:
            press("Ctrl+Z")
            back = until(lambda: self.said(photo) == before, 20, None)
            self.step(f"{text}: Ctrl+Z", back)
            press("Ctrl+Shift+Z")
            again = until(lambda: self.said(photo) == after, 20, None)
            self.step(f"{text}: Ctrl+Shift+Z", again)
        return after

    @staticmethod
    def differ(a, b):
        a, b = a.splitlines(), b.splitlines()
        return [line for line in b if line not in a][:12]

    def file(self, asks, path):
        """Writes `path` into the system's window for files that `asks` opens. Whether it came."""
        asks()
        if not until(self.bae.dialog, 40, "window to choose a file"):
            self.bae.shot("no_dialog")
            return False
        time.sleep(2)
        write(path)
        time.sleep(1)
        self.bae.shot("file")
        press("Enter")
        return True

    def canvas(self):
        """The panel's picture: of all that is called so the largest."""
        all_ = self.rects("^(Canvas|画布)$", CANVAS)
        return max(all_, key=lambda r: (r[2] - r[0]) * (r[3] - r[1]))

    def field(self, pattern):
        """A control whose name stands before it, too: the one at the right."""
        left, top, right, bottom = max(self.rects(pattern, RIGHT), key=lambda r: r[0])
        return (left + right) / 2, (top + bottom) / 2

    def home_open(self):
        """Open on the Home screen, by its name."""
        self.hand.click(self.middle("^(Open project|Open file|打开项目|打开文件)$"))

    def on(self, x, y):
        """A place of the canvas panel, in parts of it."""
        left, top, right, bottom = self.canvas()
        return left + (right - left) * x, top + (bottom - top) * y

    def color(self, at):
        from PIL import ImageGrab

        x, y = int(at[0]), int(at[1])
        return ImageGrab.grab((x, y, x + 1, y + 1)).convert("RGB").getpixel((0, 0))

    def seen(self):
        """The picture of the canvas."""
        from PIL import ImageGrab

        self.hand.put(5, 5)
        self.settle()
        return ImageGrab.grab(tuple(int(v) for v in self.canvas())).convert("RGB")

    def shows(self, text):
        """The document is on the screen, not only open: how long that took, which is a second at most."""
        began = time.time()

        def there():
            seen = self.seen()
            seen.thumbnail((200, 200))
            ground = seen.getpixel((3, 3))
            other = sum(1 for p in seen.get_flattened_data() if not near(p, ground))
            return other > seen.size[0] * seen.size[1] * 0.2

        came = until(there, 120, None)
        self.settle(12)
        took = time.time() - began
        # (Looking takes a second or two by itself, and there is no graphics card here.)
        self.step(f"{text}: on the screen after {took:.0f} s", came and took < 12)
        return came

    def notice(self, pattern, seconds=8):
        return until(lambda: [n for n, *_ in self.panels.read() if re.search(pattern, n)], seconds, None)


def near(a, b, by=6):
    return all(abs(x - y) <= by for x, y in zip(a, b))


def same(a, b):
    """How many pixels of two pictures are not the same."""
    from PIL import ImageChops

    if a.size != b.size:
        return max(a.size[0] * a.size[1], b.size[0] * b.size[1])
    return sum(1 for p in ImageChops.difference(a, b).get_flattened_data() if max(p) > 2)


def start(exe, out, *more):
    """A new BPS in front; `more`: what is on its command line."""
    os.makedirs(out, exist_ok=True)
    bae = Bae(os.path.abspath(exe), out)
    until(bae.endpoint, 60, "endpoint")
    bae.prepared()
    bae.front()
    bae.shot("start")
    return bae


def quits(route, bae, text, answer=None):
    """Alt+F4. `answer`: the button of the question that has to come; none: no question comes."""
    press("Alt+F4")
    if answer:
        asked = route.notice(answer, 20)
        route.step(f"{text}: BPS asks before it ends", asked)
        if not asked:
            return
        route.hand.click(route.middle(answer))
    ended = until(lambda: bae.process.poll() is not None, 40, None)
    route.results.add(bool(ended), f"{text}: BPS ends")


def tries(d, text, does):
    """A part of the walk: where it cannot go on it says so, and the next part begins."""
    try:
        return does(d)
    except Exception as e:  # noqa: BLE001 (whatever it is, the rest is to be seen, too)
        d.step(f"{text}: {e!r}"[:300], False)
        print("the window names:", [n[0] for n in d.panels.read()], flush=True)
        return None


def layers(d):
    base = "^base · (Visibility|可见性)$"
    d.step("the layers are in the panel", d.rects("· (Visibility|可见性)$", RIGHT))
    d.changes("an eye clicked", lambda: d.hand.click(d.middle(base, RIGHT)))
    d.changes("and once more", lambda: d.hand.click(d.middle(base, RIGHT)), undo=False)
    d.hand.click(d.middle("^base$", RIGHT))
    d.settle()

    def opacity():
        d.hand.click(d.field("^(Opacity:|不透明度：)$"))
        d.settle()
        write("40")
        press("Enter")

    d.changes("opacity typed", opacity, "40|0\\.4")

    def blending():
        d.hand.click(d.field("^(Blending Mode|混合模式)$"))
        d.settle()
        d.hand.click(d.middle("^(Multiply|正片叠底)$"))

    d.changes("a blending mode chosen", blending, "multiply")

    def order():
        x, y = d.middle("^base$", RIGHT)
        top = d.rects("· (Visibility|可见性)$", RIGHT)[0]
        d.hand.drag((x, y), (x, top[1] + 2))

    d.changes("a layer dragged to the top", order)


def paints(d):
    new = "^(Create a new layer|创建新图层)$"
    d.changes("a new layer", lambda: d.hand.click(d.middle(new, RIGHT)), undo=False)
    press("M")
    d.settle()
    d.hand.drag(d.on(0.40, 0.40), d.on(0.60, 0.60))
    d.settle()
    d.bae.shot("selected")
    left, top, right, bottom = d.rect("^(Color Field|颜色场)$", RIGHT)
    d.step(f"the field of colors is {right - left:.0f} pixels wide", right - left > 100)
    d.hand.click((right - 4, top + 4))
    d.settle()
    press("B")
    for _ in range(6):
        press("]")
    d.settle()
    places = d.on(0.50, 0.50), d.on(0.70, 0.50)
    inside, outside = map(d.color, places)
    d.changes("a stroke of the brush", lambda: d.hand.drag(d.on(0.30, 0.50), d.on(0.75, 0.50)))
    d.hand.put(5, 5)
    d.settle()
    now = [d.color(place) for place in places]
    print("inside", inside, "->", now[0], "outside", outside, "->", now[1], flush=True)
    d.step("the brush paints inside the selection", not near(now[0], inside))
    d.step("and not outside of it", near(now[1], outside))
    press("Ctrl+D")
    press("E")
    d.settle()
    d.changes("a stroke of the eraser", lambda: d.hand.drag(d.on(0.50, 0.42), d.on(0.50, 0.58)))


def history(d):
    photo = d.photos()[0]
    painted = d.said(photo)
    steps = d.rects("^(Brush Stroke|画笔描边|Paint|绘画|Brush Tool|画笔工具)$", RIGHT)
    if not d.step("the strokes are in the history", steps):
        print("the right side names:", [n[0] for n in d.panels.read() if n[1] > 1400 * d.bae.scale()], flush=True)
        return
    left, top, right, bottom = steps[0]
    d.hand.click(((left + right) / 2, (top + bottom) / 2))
    d.step("a click in the history goes back", until(lambda: d.said(photo) != painted, 15, None))
    for _ in range(12):
        press("Ctrl+Shift+Z")
    d.step("and forward again", until(lambda: d.said(photo) == painted, 20, None))


def not_made(d):
    press("G")
    d.step("a tool that is not made says so", d.notice("not done yet|还没做"))
    press("Ctrl+T")
    d.step("a command that is not made says so", d.notice("cannot do|not done yet|还没做|还不能"))
    d.settle()
    d.bae.shot("before_the_menus")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("exe")
    p.add_argument("out")
    p.add_argument("picture")
    p.add_argument("--lang", default="en")
    a = p.parse_args()
    os.environ["BAE_LANG"] = a.lang
    out, picture = os.path.abspath(a.out), os.path.abspath(a.picture)
    results = Results()
    bae = start(a.exe, os.path.join(out, "1"))
    d = Route(bae, results)

    opened = tries(d, "Home: Open", lambda d: d.file(d.home_open, picture))
    d.step("Home: Open shows the system's window", opened)
    if not opened:
        # (To see the rest.)
        d.file(lambda: press("Ctrl+O"), picture)
    there = until(d.photo_layers, 60, None)
    d.step(f"the .psd is a document with {len(there or [])} layers", there)
    if not there:
        print("the window names:", [n[0] for n in d.panels.read()])
        results.end(bae)
    print("the document:", d.said(d.photos()[0])[:3000], flush=True)
    d.shows("the document")
    d.seen().save(os.path.join(out, "as_opened.png"))
    for text, part in (("layers", layers), ("painting", paints), ("history", history), ("what is not made", not_made)):
        tries(d, text, part)

    last = d.seen()
    last.save(os.path.join(out, "as_saved.png"))
    psd, project = os.path.join(out, "saved.psd"), os.path.join(out, "route.bps")
    written = lambda path: until(lambda: os.path.exists(path) and os.path.getsize(path) > 1000, 60, None)  # noqa: E731

    def saves(d):
        d.file(lambda: press("Ctrl+Alt+S"), psd)
        d.step("Save a Copy writes a .psd", written(psd))
        d.step("and says so", d.notice("saved|存好"))
        d.file(lambda: press("Ctrl+S"), project)
        d.step("Save writes the project", written(project))
        time.sleep(3)
        quits(d, bae, "nothing unsaved")

    tries(d, "saving", saves)
    bae.process.kill()

    for n, (name, file) in enumerate((("the project", project), ("the .psd", psd)), 2):
        if not os.path.exists(file):
            continue
        bae = start(a.exe, os.path.join(out, str(n)))
        d = Route(bae, results)

        def again(d, name=name, file=file):
            d.file(d.home_open, file)
            until(d.photo_layers, 60, None)
            d.shows(name)
            now = d.seen()
            now.save(os.path.join(out, f"again_{n}.png"))
            off = same(last, now)
            few = last.size[0] * last.size[1] * 0.001
            d.step(f"{name} opened again looks the same ({off} pixels do not)", off < few)
            if file == psd:
                press("Ctrl+A")
                press("Alt+Backspace")
                time.sleep(4)
                quits(d, bae, "something unsaved", "^(Don.t Save|不保存)")

        tries(d, f"{name} again", again)
        bae.process.kill()
    print("RESULT failed:", results.failed, flush=True)
    sys.exit(1 if results.failed else 0)


if __name__ == "__main__":
    main()
