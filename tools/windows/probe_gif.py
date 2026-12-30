"""Check #3328 with the train's Windows zip, following the formats group's film_probe."""
import os
import re
import sys
import time
from pathlib import Path

from bae_window import Bae, CTRL, HOME_NEW_PROJECT, click, press, until
from press_keys import Panels


def check(exe, out):
    os.environ["BAE_LANG"] = "zh"
    bae = Bae(str(Path(exe).resolve()), str(out))
    try:
        assert until(bae.endpoint, 75, "endpoint")
        bae.front()
        panels = Panels(bae.window)

        def find(rx, wait=30):
            def look():
                return next((row for row in panels.read() if row[3] > row[1] and re.search(rx, row[0])), None)
            node = until(look, wait, rx)
            assert node, rx
            return node

        def tap(rx):
            _, left, top, right, bottom = find(rx)
            click(int((left + right) / 2), int((top + bottom) / 2))

        time.sleep(5)
        click(*bae.at_points(HOME_NEW_PROJECT))
        time.sleep(5)
        bae.tool("script_run", source='var c=app.project.items.addComp("Demo",640,360,1,1,60);c.openInViewer();c.name;')
        assert until(bae.comps, 45, "composition")
        bae.prepared(150)
        bae.front()
        press(CTRL, ord("M"))
        tap(r" · (Output Module|输出模块)$")
        tap(r"^(H\.264|PNG Sequence|PNG 序列)$")
        find(r"^(动态 GIF|Animated GIF)$")
        bae.shot("formats")
        tap(r"^(动态 GIF|Animated GIF)$")
        time.sleep(2)
        bae.shot("selected")
        tap(r"^(Format Options|格式选项)")
        find(r"^(Dither|抖动)$")
        find(r"^Plays \(0|^播放次数")
        bae.shot("options")
        print("RESULT ok GIF options for a 60 fps composition", flush=True)
        print("RESULT failed: 0", flush=True)
    except Exception:
        bae.shot("failure")
        if "panels" in locals():
            print("controls", [row[0] for row in panels.read()][-60:], flush=True)
        print("RESULT failed: 1", flush=True)
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)
        bae.log.close()


if __name__ == "__main__":
    folder = Path("out/probe_gif").resolve()
    folder.mkdir(parents=True, exist_ok=True)
    check(sys.argv[1], folder)
