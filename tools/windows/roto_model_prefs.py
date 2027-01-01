"""Temporary Windows CI check for the Roto buttons. No model or external server."""
from pathlib import Path
import os, sys, time
from bae_window import Bae, until
from change_scale import scale
from press_keys import press
from use_mouse import Mouse

exe = str(Path(sys.argv[1]).resolve())
base = Path(sys.argv[2]).resolve()
original = scale()
try:
    for size in (100, 150):
        scale(size)
        time.sleep(2)
        assert scale() == size
        for lang in ("en", "zh"):
            os.environ["BAE_LANG"] = lang
            out = base / f"{lang}-{size}"
            out.mkdir(parents=True, exist_ok=True)
            bae = Bae(exe, str(out), {"startup_repair.enable_home_screen": False,
                                      "updates.check_automatically": False,
                                      "previews.cache_frames_when_idle": False})
            try:
                until(bae.endpoint, 90, "endpoint")
                bae.prepared()
                bae.front()
                desk = Mouse(bae, "")
                press("Ctrl+Alt+;")
                desk.settle()
                page = until(lambda: desk.rects("^(Updates|更新)$"), 30, "Updates")
                x, y, x1, y1 = page[0]
                desk.hand.click(((x+x1)/2, (y+y1)/2))
                desk.settle()
                get = until(lambda: desk.rects("^(Download|下载)$"), 20, "Download")
                remove = until(lambda: desk.rects("^(Delete|删除)$"), 20, "Delete")
                assert not list(Path(bae.home).rglob("roto/asked")), "preferences consumed first use"
                assert any(abs((a[1]+a[3])-(b[1]+b[3]))<=4 and a[2]<=b[0] for a in get for b in remove)
                print(lang, size, get, remove)
            finally:
                bae.shot("roto-pref")
                bae.process.kill()
                bae.process.wait()
finally:
    scale(original)
