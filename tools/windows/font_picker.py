"""Font search in the real Windows UI. Run on an unattended runner only.

    python tools/windows/font_picker.py path/to/bae.exe output [en|zh]
"""

import os
import sys
import traceback

from PIL import Image

from bae_window import Bae, Results, until, write
from guides_and_axes import result
from use_mouse import FIND, Mouse, press


def exercise(d, results, zh):
    label = "^设置字体系列$" if zh else "^Set the font family$"
    favorites = "^只看收藏$" if zh else "^Show Favorite Fonts Only$"
    variable = "^只看可变字体$" if zh else "^Show Variable Fonts Only$"
    star = "^添加到收藏: Bahnschrift$" if zh else "^Add to Favorites: Bahnschrift$"
    starred = "^取消收藏: Bahnschrift$" if zh else "^Remove from Favorites: Bahnschrift$"
    font = FIND.splitlines()[0] + ' var t = c.layer("Words").property("ADBE Text Properties").property("ADBE Text Document");'
    d.scene()
    before = result(d, font + ' var v = t.value; v.font = "ArialMT"; v.fontSize = 48; t.setValue(v); t.value.font')
    d.ready('c.layer("Words").selected = true')
    assert "Arial" in before, before
    d.bae.shot("properties")
    left, top, right, bottom = d.rect(label)
    d.hand.click((left + 20, (top + bottom) / 2))
    until(lambda: d.rects(favorites), 30, "font menu")
    write("bahn-sch")
    until(lambda: d.rects(star), 30, "Bahnschrift in the filtered list")
    d.settle()
    d.bae.shot("search")
    d.hand.go(d.middle("^Bahnschrift$"))
    d.settle()
    d.bae.shot("preview")
    results.add(result(d, font + " t.value.font") == before, "hover leaves the document alone")
    d.hand.click(d.middle(star))
    until(lambda: d.rects(starred), 15, "favorite marked")
    d.hand.click(d.middle(favorites))
    d.settle()
    d.hand.click(d.middle(variable))
    d.settle()
    results.add(bool(d.rects(starred)), "the favorite is a variable font")
    d.bae.shot("both-filters")
    press("Enter")
    d.settle()
    after = result(d, font + " t.value.font")
    results.add("Bahnschrift" in after, f"Enter picks the first match ({after})")
    press("Ctrl+Z")
    d.settle()
    results.add(result(d, font + " t.value.font") == before, "one undo restores the font")
    press("Ctrl+6")
    d.settle()
    left, top, right, bottom = d.rect(label)
    d.hand.click((right - 9, (top + bottom) / 2))
    until(lambda: d.rects(starred), 15, "saved favorite in Character")
    d.settle()
    d.bae.shot("character")
    write("Arial")
    d.settle()
    press("Down")
    d.settle()
    d.bae.shot("keyboard")
    press("Esc")
    d.settle()
    results.add(result(d, font + " t.value.font") == before, "Escape cancels the keyboard preview")
    press("Ctrl+T")
    d.settle()
    x, y = d.middle(label, (0, 0, 1920, 80))
    d.hand.click((x, y))
    until(lambda: d.rects(favorites), 10, "Type toolbar")
    write("bahnschrift")
    until(lambda: d.rects(starred), 15, "same favorite in the toolbar")
    d.settle()
    d.bae.shot("toolbar")
    press("Esc")


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    exe, out = (os.path.abspath(arg) for arg in sys.argv[1:3])
    lang = sys.argv[3] if len(sys.argv) > 3 else "en"
    os.environ["BAE_LANG"] = lang
    os.makedirs(out, exist_ok=True)
    picture = os.path.join(out, "picture.png")
    Image.new("RGB", (120, 90), (255, 140, 0)).save(picture)
    results = Results()
    bae = Bae(exe, out, {"previews.cache_frames_when_idle": False, "startup_repair.enable_home_screen": False})
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, picture)
        exercise(d, results, lang == "zh")
    except Exception as error:
        traceback.print_exc()
        results.add(False, str(error))
        bae.shot("failed")
    results.end(bae)


if __name__ == "__main__":
    main()
