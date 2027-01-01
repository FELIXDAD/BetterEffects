"""Discover a signed CEP bundle and two scripts of the same name in a fresh test home."""
import json
import re
import time

from PIL import ImageGrab
from extension_pages import where
from market_desktop import ROOT, ALL, S, U, center, note, press, until

COMPASS = "Market Compass"
BEACON = "Market Beacon"
COLORS = [(45, 193, 128), (212, 125, 53)]


def launch(ui):
    assert not ui.app
    ui.home = ROOT / "out" / "tabs-home"
    scripts = ROOT / "out" / "tabs-ae" / "Scripts"
    assert (scripts / "ScriptUI Panels" / (COMPASS + ".jsx")).is_file()
    assert (ui.home / "data/CEP/extensions/market-compass/index.html").is_file()
    config = ui.home / "config" / "preferences.json"
    config.parent.mkdir(parents=True, exist_ok=True)
    data = {**S, "folders.added": str(scripts), "updates.check_automatically": False}
    config.write_text(json.dumps({"kind":"bae-preferences", "version":1, "data":data}), encoding="utf-8")
    ui.start()


def close_market(ui):
    # Keep every floating panel open when dismissing the market window.
    if ui.boxes(ALL):
        for hwnd in ui.d.floating():
            if any(re.search(ALL, r[0]) for r in ui.d.inside(hwnd)):
                U.PostMessageW(hwnd, 0x0010, 0, 0)
                break
        else:
            ui.click("^Plug-in Market.*Close$")
        until(lambda: not ui.boxes(ALL), 12, "market window remained visible")
    ui.app.front()


def menu(ui, tag, path, title, present):
    close_market(ui)
    try:
        ui.d.menu(*path)
        time.sleep(.8)
        rows = [n[0].split("\t")[0] for w in ui.d.menus() for n in ui.d.inside(w)]
        ui.shot(tag, rows)
        assert rows, "no menu"
        if path == ["Window"]:
            assert any(n.startswith("Plug-in Market") for n in rows), rows
        assert rows.count(title) == int(present), (title, rows)
        return rows
    finally:
        for i in range(len(path) + 1):
            press("Esc")
            time.sleep(.18)


def sources(ui):
    ui.open()
    if not ui.boxes("^From After Effects$"):
        ui.click("^Installed$")
    if not ui.boxes("^Search Again$"):
        ui.click("^From After Effects$")
    ui.find("^Search Again$")


def removed_ids(ui):
    file = ui.home / "config/removed-ae-products.json"
    if not file.exists():
        return []
    value = json.loads(file.read_text(encoding="utf-8-sig"))
    return [p["id"] for p in value["data"]["products"]]


def remove(ui, name, ident, which, tag, count):
    sources(ui)
    remove = "^Uninstall " + name + "$"
    existing = removed_ids(ui)
    assert ident not in existing
    items = until(lambda: ui.boxes(remove), 15,
                  "missing discovered product " + name)
    assert len(items) == count, (name, items)
    ui.shot(tag + "-listed")
    ui.click_at(center(items[which][1:]), items[which][0])
    ui.find("^Remove from BAE$")
    ui.shot(tag + "-question")
    ui.click("^Remove from BAE$")
    ui.find("^Removed$")
    until(lambda: len(ui.boxes(remove)) == count-1, 15, "wrong active row count")
    assert set(removed_ids(ui)) == set(existing + [ident]), removed_ids(ui)
    ui.shot(tag + "-removed", removed_ids(ui))
    ui.click("^Search Again$")
    time.sleep(2)
    ui.d.settle(2)
    assert len(ui.boxes(remove)) == count-1 and set(removed_ids(ui)) == set(existing + [ident])
    ui.shot(tag + "-rescanned", removed_ids(ui))
    close_market(ui)


def restore(ui, name, tag, count):
    sources(ui)
    row = "^Restore " + name + "$"
    if not ui.boxes(row):
        ui.click("^Removed$")
    ui.find(row)
    ui.shot(tag + "-restore", removed_ids(ui))
    before = len(removed_ids(ui))
    ui.click(row)
    until(lambda: len(ui.boxes("^Uninstall " + name + "$")) == count and len(removed_ids(ui)) == before-1,
          16, "restored product not in active list")
    ui.shot(tag + "-restored")
    close_market(ui)


def open_script(ui, title):
    ui.d.menu("Window")
    time.sleep(.65)
    labels = [r for w in ui.d.menus() for r in ui.d.inside(w) if r[4] > r[2]]
    target = next(item for item in labels if item[0] == title)
    if target[4] >= U.GetSystemMetrics(1) - 25:
        # Windows scrolls the long Window menu to its final item on End.
        assert max(labels, key=lambda n:n[2])[0] == title
        press("End")
        time.sleep(.55)
        ui.shot("script-scroll")
        press("Enter")
    else:
        ui.click_at(center(target[1:]), title)
    time.sleep(.75)
    ui.last = None


def script(ui):
    title = COMPASS + ".jsx"
    open_script(ui, title)
    ui.click("^Compass 0$", 16)
    ui.find("^Compass 1$")
    ui.shot("script-counter")
    # Discovery publishes the plain script first, then its namesake panel.
    remove(ui, COMPASS, "1:" + title, 0, "plain", 2)
    ui.find("^Compass 1$")
    ui.shot("namesake-survived")
    menu(ui, "plain-gone", ["File", "Scripts"], title, False)
    menu(ui, "namesake-menu", ["Window"], title, True)
    restore(ui, COMPASS, "plain", 2)
    menu(ui, "plain-back", ["File", "Scripts"], title, True)
    ui.find("^Compass 1$")
    remove(ui, COMPASS, "2:" + title, 1, "script", 2)
    until(lambda: not ui.boxes("^Compass [01]$"), 10, "ScriptUI panel still open")
    ui.shot("script-closed")
    menu(ui, "script-gone", ["Window"], title, False)
    menu(ui, "plain-survived", ["File", "Scripts"], title, True)
    restore(ui, COMPASS, "script", 2)
    open_script(ui, title)
    ui.find("^Compass 0$", 16)
    assert not ui.boxes("^Compass 1$")
    ui.shot("script-reopened")


def beacon(index):
    image = ImageGrab.grab().convert("RGB")
    f, count = where(image, COLORS[index])
    return f if f and count > 300 else None


def cep(ui):
    close_market(ui)
    ui.d.menu("Window", "Extensions", BEACON)
    initial = until(lambda: beacon(0), 18, "Beacon 0 did not open")
    ui.shot("cep-open", initial)
    ui.click_at(center(initial), "Beacon 0")
    changed = until(lambda: beacon(1), 8, "Beacon counter did not change")
    ui.shot("cep-counter", changed)
    ui.app.front()
    ui.d.menu("Window", "Plug-in Market")
    ui.last = None
    remove(ui, BEACON, "cep:org.example.beacon", 0, "cep", 1)
    until(lambda: not (beacon(1) or beacon(0)), 10, "CEP still open")
    ui.shot("cep-closed")
    top = menu(ui, "cep-window-menu", ["Window"], BEACON, False)
    if "Extensions" in top:
        menu(ui, "cep-gone", ["Window", "Extensions"], BEACON, False)
    restore(ui, BEACON, "cep", 1)
    ui.d.menu("Window", "Extensions", BEACON)
    box = until(lambda: beacon(0), 18, "Beacon 0 not restored")
    ui.shot("cep-reopened", box)


def exercise(ui):
    if not ui.run("start-tabs", lambda: launch(ui)):
        return
    bar = ui.d.middle("^Window$", (0,20,700,50))
    middle = ui.d.middle
    ui.d.middle = lambda pattern, *args: bar if pattern == "^Window$" else middle(pattern,*args)
    if not ui.run("script-tabs", lambda: script(ui)):
        press("Esc")
        time.sleep(.4)
    ui.run("cep-tabs", lambda: cep(ui))
    ui.run("exit-tabs", ui.stop)
