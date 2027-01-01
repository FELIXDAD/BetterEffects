"""Read the same timeline keys through ScriptUI and CEP on an idle Windows test desktop.

    python tools/windows/selected_curves.py path/to/bae.exe unused_output_folder [--panels-only]
"""

import difflib
import json
import os
from pathlib import Path
import re
import sys
from types import SimpleNamespace

from bae_window import Bae, until
from covered_panel import COLORS, SIDE, Screen
from extension_pages import make
from guides_and_axes import result
from panel_checks import unsigned
from seal_dialogs import click_menu
from use_mouse import Mouse, TIMELINE, press

COMPAT = Path(__file__).resolve().parents[2] / "crates/bae-script/tests/compat"
READ = """(function () {
    var c = app.project.activeItem, rows = c.selectedProperties, keys = [];
    for (var i = 0; i < rows.length; i++) {
        var p = rows[i];
        if (p.propertyType === PropertyType.PROPERTY && p.propertyValueType === PropertyValueType.OneD &&
            p.matchName === "ADBE Time Remapping" && p.isInterpolationTypeValid(KeyframeInterpolationType.BEZIER))
            keys.push(p.selectedKeys.join(","));
    }
    return c.selectedLayers.length + " layers " + keys.sort().join(" / ");
})()"""
PANEL = """(function (host) {
    var b = host.add("button", undefined, "Read curves");
    b.onClick = function () { b.text = """ + READ + """; };
    host.layout.layout(true);
})(this);"""
PAGE = """<!doctype html><meta charset="utf-8">
<body style="background:rgb{color}">Click to read curves
<script>
addEventListener("click", function () {{
    __adobe_cep__.evalScript(SOURCE, function (answer) {{
        document.body.innerText = answer;
        cep.fs.writeFile({file}, answer);
    }});
}});
</script></body>""".replace("SOURCE", json.dumps(READ).replace("{", "{{").replace("}", "}}"))


def reference(d):
    def canonical(rows):
        # The menu effect and its first property have one shared, per-instance ID.
        return re.sub(r"(Pseudo/@@[^,|]+),\1-0001", "menu,menu-0001", rows).splitlines()

    expected = canonical((COMPAT / "selected-curves.ae.txt").read_text())
    actual = canonical(result(d, (COMPAT / "selected-curves.jsx").read_text()))
    print("\n".join(actual), flush=True)
    assert expected == actual, "\n".join(difflib.unified_diff(expected, actual, "AE", "BAE"))
    print("Matched", len(actual), "AE property rows", flush=True)


def check(d, folder, panels_only):
    def selected(label, want):
        d.settle()
        got = result(d, READ)
        print(label, got, flush=True)
        assert got == want, (label, got, want, d.selection())

    assert result(d, """
        var sub = app.project.items.addComp("Nested", 400, 300, 1, 4, 25);
        var c = app.project.items.addComp("Read", 400, 300, 1, 6, 25);
        var a = c.layers.add(sub), b = c.layers.add(sub);
        a.name = "Other"; b.name = "Retimed";
        a.timeRemapEnabled = true; b.timeRemapEnabled = true;
        a.selected = false; b.selected = true;
        c.openInViewer(); c.time = 1; "made";
    """) == "made"
    if panels_only:
        assert result(d, """
            app.project.activeItem.layer(1).timeRemap.setSelectedAtKey(2, true); "first";
        """) == "first"
    else:
        timeline_selection(d, selected)
    assert result(d, """
        var c = app.project.activeItem;
        c.layer(2).timeRemap.setSelectedAtKey(1, true); "second";
    """) == "second"
    want = "2 layers 1 / 2"
    selected("keys from two precomps", want)
    try:
        script_panel(d, want)
        selected("ScriptUI focus", want)
    finally:
        if d.menus():
            press("Esc Esc")
        extension_panel(d, folder, want)
        selected("CEP focus", want)


def timeline_selection(d, selected):
    assert until(lambda: d.rects("“Retimed” · Duration Bar$"), 30, "the layer in the Timeline")
    d.pace()
    keys = d.show("Retimed", "U", "Time Remap · Keyframe")
    d.settle()
    x, end = sorted((r[0] + r[2]) / 2 for r in keys)
    y = (keys[0][1] + keys[0][3]) / 2
    unit = d.bae.scale()
    d.hand.click(d.layer("Retimed"))
    d.hand.click((end, y))
    selected("layer then key", "1 layers 2")
    d.hand.drag((end + 28 * unit, y - 5 * unit), (x - 3 * unit, y + 6 * unit))
    selected("marquee without a row click", "1 layers 1,2")
    d.bae.shot("marquee")
    d.hand.click(d.middle("^Graph Editor$", TIMELINE))
    d.settle()
    _, top, _, bottom = max(d.rects("^Graph Editor$"), key=lambda r: r[2] - r[0])
    y = top + 14 * unit + (bottom - top - 28 * unit) / 22
    d.hand.click((end, y))
    selected("graph key", "1 layers 2")
    d.hand.click(d.middle("^Graph Editor$", TIMELINE))
    d.settle()
    press("U")
    assert until(lambda: not d.rects("“Retimed” · Time Remap · Keyframe", TIMELINE), 10, "collapse")
    selected("collapsed row", "1 layers 2")


def script_panel(d, want):
    # Read the native menu's highlighted item. UI Automation also returns
    # off-screen coordinates for scrolled items on a 1080p desktop.
    click_menu(SimpleNamespace(d=d, app=d.bae), "Window/ReadCurves.jsx")
    assert until(lambda: d.rects("^Read curves$"), 30, "ScriptUI button")
    d.hand.click(d.middle("^Read curves$"))
    assert until(lambda: d.rects("^" + want + "$"), 15, "ScriptUI readback")
    d.settle()
    d.bae.shot("script-panel")


def extension_panel(d, folder, want):
    def page():
        box, count = Screen().of("green")
        return box if count > 1000 else None

    click_menu(SimpleNamespace(d=d, app=d.bae), "Window/Extensions/Cover green")
    box = until(page, 60, "CEP page")
    assert box
    d.settle()
    left, top, right, bottom = page()
    d.hand.click(((left + right) / 2, (top + bottom) / 2))
    answer = folder / "green.txt"
    assert until(lambda: answer.exists() and answer.stat().st_size, 30, "CEP readback")
    assert answer.read_text() == want, answer.read_text()
    d.settle()
    d.bae.shot("extension-panel")


def main():
    exe, out = [Path(p).resolve() for p in sys.argv[1:3]]
    home = out / "home"
    (home / "config").mkdir(parents=True)
    folder = Path(make(str(home), {"green": COLORS["green"]}, PAGE, SIDE))
    panel = exe.parent / "Scripts/ScriptUI Panels/ReadCurves.jsx"
    panel.parent.mkdir(parents=True, exist_ok=True)
    with panel.open("x", encoding="utf-8") as script:
        script.write(PANEL)
    os.environ["BAE_LANG"] = "en"
    previous = unsigned("1")
    bae = None
    try:
        prefs = {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False}
        bae = Bae(str(exe), str(out), prefs, home=str(home))
        assert until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, "")
        panels_only = "--panels-only" in sys.argv
        if not panels_only:
            reference(d)
        check(d, folder, panels_only)
    except Exception:
        if bae:
            bae.shot("failed")
        raise
    finally:
        if bae:
            bae.process.kill()
            bae.process.wait(timeout=15)
        unsigned(previous)
        panel.unlink()


if __name__ == "__main__":
    main()
