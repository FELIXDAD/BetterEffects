"""Commit errors in the Chinese editor on an idle Windows test desktop.

    python tools/windows/expression_diagnostics.py path/to/bae.exe output [--before]
"""

import os
import subprocess
import sys
import time

from bae_window import Bae, until, write
from guides_and_axes import comp_named, result
from use_mouse import Mouse, press


def check(d, before):
    assert result(d, """
        var c = app.project.items.addComp("Expr", 320, 180, 1, 5, 25);
        var l = c.layers.addSolid([0.3,0.5,0.8], "Card", 80, 40, 1);
        c.openInViewer(); c.time = 0; "made";
    """) == "made"
    d.hand.frame = 0.45
    layer = "^图层 1.*Card”$"
    until(lambda: d.rects(layer), 30, "the layer in the Timeline")
    d.hand.click(d.middle(layer))
    d.settle()
    press("P")
    watch = "“Card” · 位置.*秒表"
    until(lambda: d.rects(watch), 12, "Position")
    d.hand.go(d.middle(watch))
    press("`")
    until(lambda: d.rects(watch) and d.middle(watch)[1] < 500, 15, "maximized Timeline")
    d.settle()
    d.hand.click(d.middle(watch), keys=("Alt",))
    d.settle()
    press("Ctrl+A")
    write("42")
    d.hand.click((900, 600))
    d.settle()
    time.sleep(2)
    d.bae.shot("timeline-only")
    warning = "位置.*表达式中存在错误"
    reveal = "^显示出错的表达式$"
    assert result(d, comp_named("Expr") + 'g.layer(1).position.expression;') == "42"
    assert not d.rects(reveal)
    if not before:
        assert d.rects(warning + ".*第 1 行.*2 维")
        d.hand.click(d.middle(warning))
        d.settle()
        d.bae.shot("from-triangle")
        d.hand.click((900, 600))
    press("`")
    until(lambda: d.rects(reveal), 15, "restored viewer and banner")
    d.settle()
    d.hand.click(d.middle(reveal))
    d.settle()
    press("Ctrl+A")
    # One paste, so automatic closing of parentheses cannot repair the error.
    source = "var x = 1;\nvar y = Math.sin(x;\n[x,y]"
    subprocess.run(["clip.exe"], input=source.encode("utf-16-le"), check=True)
    press("Ctrl+V")
    d.settle()
    d.hand.click((930, 974))
    d.settle()
    d.bae.shot("collapsed")
    actual = result(d, comp_named("Expr") + 'g.layer(1).position.expression;')
    assert actual.replace("\r", "") == source, actual
    if not before:
        assert d.rects("Card.*位置.*第 2 行")
    d.hand.click(d.middle(reveal))
    d.settle()
    d.bae.shot("line-two")
    if not before:
        press("Ctrl+Home")
        d.settle()
        triangle = d.middle(warning + ".*第 2 行", (1600, 90, 1920, 1032))
        d.hand.click(triangle)
        d.settle()
        d.bae.shot("from-properties")
        write("//")
        d.hand.click((930, 974))
        d.settle()
        edited = result(d, comp_named("Expr") + 'g.layer(1).position.expression;')
        assert edited.splitlines()[1].startswith("//"), edited


if __name__ == "__main__":
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "zh"
    bae = Bae(exe, out, {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False})
    try:
        until(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        check(Mouse(bae, os.path.join(out, "picture.png")), "--before" in sys.argv)
    except Exception:
        bae.shot("failed")
        raise
    finally:
        bae.process.kill()
