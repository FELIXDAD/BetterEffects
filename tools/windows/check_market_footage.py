"""Disposable GitHub Windows runner only. Usage: python tools/windows/check_market_footage.py bae.exe OUT."""
import json
import os
from pathlib import Path
import runpy
import traceback
import sys
import time

from bae_window import Bae, U, until, write
from change_scale import scale
from market_built_in import Chinese, COMP, SETTINGS
from presets import ask
from use_mouse import press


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
            # The right dock changes width with desktop size. Locate its title by name.
            x0, y0, x1, y1 = d.rect(header)
            if dpi == 100:
                if not d.rects("^(Animation Presets|动画预设|3D Channel|3D 通道)$"):
                    d.hand.click(((x0 + x1) / 2, (y0 + y1) / 2))
                    d.settle()
                x0, y0, x1, y1 = d.rect(header)
                d.hand.click((x0 + 50 * app.scale(), y1 + 14 * app.scale()))
                press("Ctrl+A")
                # A partial query keeps the search box out of exact-name matches.
                write("双色" if language == "zh-CN" else "two-tone")
                d.settle()
            def rows():
                return [r for r in d.rects("^" + name + "$") if r[1] > y1 + 16 * app.scale()]
            matches = until(rows, 16, "installed picture")
            if not matches:
                print("Visible browser labels:", [(n, a, b) for n,a,b,*rest in d.panels.read()
                      if a >= x0 - 20 and b > y0][:26], flush=True)
                raise AssertionError("Missing picture " + name)
            app.shot(f"browser-{dpi}")
            if dpi == 100:
                box = max(matches, key=lambda r: r[2]-r[0])
                print("Dragging", name, "from", box, flush=True)
                d.hand.drag(((box[0]+box[2])/2,(box[1]+box[3])/2),
                            (U.GetSystemMetrics(0)*0.46,U.GetSystemMetrics(1)*0.35))
                count = 'var n=-1;for(var i=1;i<=app.project.numItems;i++)if(app.project.item(i).name=="C")n=app.project.item(i).numLayers;n;'
                assert until(lambda: str(ask(d, count)) in ("2", "2.0"), 30, "a layer")
                d.settle()
                app.shot("dragged")
                found = list((home / "data/BAE Footage").glob("*.png"))
                assert len(found) == 1 and found[0].read_bytes() == grid()
                saved = folder / "Film.bae"
                ask(d, f'app.project.save(new File({json.dumps(saved.as_posix())}));1;')
                assert until(saved.exists, 30, "first save")
                assert [p.read_bytes() for p in (folder / "BAE Footage").glob("*.png")] == [grid()]
                app.shot("saved")
                print("PASS first save, one byte-identical copy", language, flush=True)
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
    failed = []
    try:
        for locale in ("en", "zh-CN"):
            scale(100)
            time.sleep(2)
            try:
                exercise(str(Path(sys.argv[1]).resolve()), Path(sys.argv[2]).resolve() / locale, locale)
            except Exception:
                traceback.print_exc()
                failed.append(locale)
    finally:
        scale(original)
    if failed:
        raise SystemExit("Failed footage in " + ", ".join(failed))
