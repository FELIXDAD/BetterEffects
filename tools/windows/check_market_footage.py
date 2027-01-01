"""Disposable GitHub Windows runner only. Usage: python tools/windows/check_market_footage.py bae.exe OUT."""
import json
import os
from pathlib import Path
import runpy
import sys
import time

from bae_window import Bae, U, until, write
from change_scale import scale
from market_built_in import Chinese, COMP, SETTINGS
from presets import ask
from use_mouse import RIGHT, press


def exercise(exe, folder, language):
    os.environ["BAE_LANG"] = language
    home = folder / "home"
    (home / "config").mkdir(parents=True)
    package = home / "plugins/org.example.footage-picture"
    (package / "locales").mkdir(parents=True)
    grid = runpy.run_path("plugins/examples/footage/make.py")["grid"]
    (package / "grid.png").write_bytes(grid())
    (package / "locales/zh-CN.toml").write_text('[data.sample]\nname = "双色网格"\n', encoding="utf-8")
    (package / "bae-plugin.toml").write_text('''schema_version = 1
[plugin]
id = "org.example.footage-picture"
version = "1.0.0"
name = "Grid"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"
[[data]]
id = "sample"
kind = "picture"
name = "Two-tone grid"
file = "grid.png"
''', encoding="utf-8")
    name = "双色网格" if language == "zh-CN" else "Two-tone grid"
    header = "^效果和预设$" if language == "zh-CN" else "^Effects & Presets$"
    app = Bae(exe, str(folder), SETTINGS, home=str(home))
    try:
        until(app.endpoint, 75, "agent")
        app.prepared()
        app.front()
        d = Chinese(app, str(folder / "panel.png"))
        d.script(COMP)
        d.settle()
        for dpi in [100, 150]:
            scale(dpi)
            assert until(lambda: app.scale() == dpi / 100, 30, "DPI")
            d.settle()
            x0, y0, x1, y1 = d.rect(header, RIGHT)
            d.hand.click(((x0 + x1) / 2, (y0 + y1) / 2))
            d.settle()
            x0, y0, x1, y1 = d.rect(header, RIGHT)
            d.hand.click((x0 + 50 * app.scale(), y1 + 13 * app.scale()))
            press("Ctrl+A")
            write(name)
            assert until(lambda: d.rects("^" + name + "$", RIGHT), 20, "entry")
            d.settle()
            app.shot(f"browser-{dpi}")
            if dpi == 100:
                # The icon is also labelled for accessibility. Drag the name, not the icon.
                box = max(d.rects("^" + name + "$", RIGHT), key=lambda r: r[2]-r[0])
                d.hand.drag(((box[0]+box[2])/2,(box[1]+box[3])/2),
                            (U.GetSystemMetrics(0)*0.46,U.GetSystemMetrics(1)*0.35))
                count = 'var n=-1;for(var i=1;i<=app.project.numItems;i++)if(app.project.item(i).name=="C")n=app.project.item(i).numLayers;n;'
                assert until(lambda: str(ask(d, count)) == "2", 30, "a layer")
                d.settle()
                app.shot("dragged")
                found = list((home / "data/BAE Footage").glob("*.png"))
                assert len(found) == 1 and found[0].read_bytes() == grid()
                saved = folder / "Film.bae"
                ask(d, f'app.project.save(new File({json.dumps(saved.as_posix())}));1;')
                assert until(saved.exists, 30, "first save")
                assert [p.read_bytes() for p in (folder / "BAE Footage").glob("*.png")] == [grid()]
        print("PASS", language, flush=True)
    except BaseException:
        app.shot("failed")
        raise
    finally:
        app.process.kill()
        app.process.wait(20)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    original = scale()
    try:
        for locale in ("en", "zh-CN"):
            scale(100)
            time.sleep(2)
            exercise(str(Path(sys.argv[1]).resolve()), Path(sys.argv[2]).resolve() / locale, locale)
    finally:
        scale(original)
