"""Only on the disposable Windows runner. Exercise the live controls at 150%."""
import os
import sys
import time
from pathlib import Path
from PIL import Image, ImageChops
from bae_window import Bae, until
from change_scale import scale
from use_mouse import Mouse, press


def run(exe, lang):
    os.environ["BAE_LANG"] = lang
    out = Path("out", lang).resolve()
    out.mkdir(parents=True, exist_ok=True)
    picture = out / "fixture.png"
    Image.new("RGB", (120, 90), (200, 145, 0)).save(picture)
    bae = Bae(str(exe), str(out), {"previews.cache_frames_when_idle": False,
                                   "startup_repair.enable_home_screen": False})
    try:
        until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        assert abs(bae.scale() - 1.5) < 0.01
        d = Mouse(bae, str(picture))
        d.scene()
        d.ready('c.layer("Red").selected = true')
        press("F3")
        d.settle()
        bae.shot("effects")
        margin = d.rects("^(Effect Controls|效果控件)$")
        hits = [r for r in margin if r[2]-r[0] <= 36 and r[3]-r[1] > 45]
        if hits:
            x, y, right, bottom = hits[0]
            where = ((x + right)/2, (y + bottom)/2)
        else:
            where = bae.at_points((11, 138))
        d.hand.click(where, button="right")
        d.settle()
        bae.shot("categories")
        d.hand.wheel((where[0] + 36, where[1] + 15), -18)
        d.settle()
        bae.shot("scrolled")
        press("Esc")
        time.sleep(0.3)
        press("Esc")
        time.sleep(0.3)
        d.ready('c.layer("Words").selected = true')
        styles = d.rects("^(Set the font style|设置字体样式|设置字体样式名称)$")
        if not styles:
            family = d.rects("^(Set the font family|设置字体系列)$")
            if family:
                x,y,right,bottom = family[0]
                styles=[(x,bottom+4,right,2*bottom-y+4)]
        if styles:
            x, y, right, bottom = styles[0]
            d.hand.click((right-8, (y+bottom)/2))
            d.settle()
            bae.shot("font-styles")
        else:
            bae.shot("no-style-control")
        a, b = [Image.open(next(out.glob("*_"+s+".png"))).convert("RGB")
                for s in ("categories", "scrolled")]
        assert styles, "no style selector"
        print("Wheel change bounds", lang, ImageChops.difference(a,b).getbbox())
    finally:
        bae.process.kill()
        bae.process.wait(timeout=15)


if __name__ == "__main__":
    original = scale()
    failed = []
    try:
        scale(150)
        time.sleep(2)
        for language in ("en", "zh"):
            try:
                run(Path(sys.argv[1]).resolve(), language)
            except Exception:
                import traceback
                traceback.print_exc()
                failed.append(language)
    finally:
        scale(original)
    assert not failed, failed
