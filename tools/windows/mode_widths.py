"""Inspect common Mode and Track Matte choices at 96 and 144 DPI in both languages."""
import os
import sys
import time
import traceback
from ctypes import wintypes as W
from PIL import Image
from bae_window import Bae, U, press, until
from change_scale import scale
from use_mouse import Mouse


def inspect(exe, out, lang):
    os.environ["BAE_LANG"] = lang
    os.makedirs(out, exist_ok=True)
    zh = lang == "zh"
    image = os.path.join(out, "sample.png")
    Image.new("RGB", (32, 32), (140, 50, 0)).save(image)
    app = Bae(exe, out, {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False})
    try:
        until(app.endpoint, 90, "endpoint")
        app.prepared()
        app.front()
        d = Mouse(app, image)
        d.scene()
        d.ready('c.layer("Blue").selected = true; c.layer("Blue").blendingMode = BlendingMode.MULTIPLY')
        bar = "“Blue” · (Duration Bar|持续时间条)$"
        mode = "“Blue” · (Mode|模式)$"
        matte = "“Blue” · (Track Matte|轨道遮罩|跟踪遮罩)$"
        d.hand.click(d.middle(bar))
        d.settle()
        if not d.rects(mode):
            press(0x73)
        d.settle()
        samples = []
        for percent in (100, 150):
            if scale() != percent:
                scale(percent)
            until(lambda: U.GetDpiForWindow(W.HWND(app.window)) == percent * 96 // 100, 40, "new DPI")
            time.sleep(4)
            app.front()
            d.settle()
            app.shot(f"{lang}-{percent}")
            print(lang, percent, "DPI", app.scale(), [n for n in d.panels.once() if "Blue" in n[0]][:30], flush=True)
            sizes = []
            for pattern in (mode, matte):
                l, _, r, _ = d.rect(pattern)
                sizes.append(round((r-l) / app.scale(), 2))
            print("widths", lang, percent, sizes, flush=True)
            assert min(sizes) >= 63 and abs(sizes[0]-sizes[1]) <= 2, sizes
            assert bool(d.rects("“Blue” · 模式$")) == zh
            samples.append(sizes)
        assert all(abs(a-b) < 3 for a,b in zip(*samples)), samples
    except Exception:
        app.shot("failed")
        raise
    finally:
        app.process.kill()
        app.process.wait()


if __name__ == "__main__":
    exe, out = map(os.path.abspath, sys.argv[1:3])
    previous = scale()
    failed = False
    try:
        for lang in ["en", "zh"]:
            try:
                scale(100)
                time.sleep(3)
                inspect(exe, os.path.join(out, lang), lang)
            except Exception:
                traceback.print_exc()
                failed = True
    finally:
        scale(previous)
    sys.exit(int(failed))
