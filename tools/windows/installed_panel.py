"""Open and reopen a CEP panel from a read-only installation (#3499).

    python tools/windows/installed_panel.py path/to/bae.exe output_dir

Use the same output directory after upgrading to test the next version. Only
on an idle Windows test desktop. Does not change the install permissions.
"""

import os
from pathlib import Path
import sys
import uuid

from bae_window import Bae, Results, until
from close_one_panel import COLORS, Case, WM_CLOSE, cover, post
from extension_pages import make
from panel_checks import unsigned

PAGE = """<!doctype html><meta charset="utf-8">
<style>body {{background:rgb{color};font:24px sans-serif}}</style>
<body onclick="__adobe_cep__.closeExtension()">Click to close
<script>
const opens = Number(localStorage.getItem('opens') || '0') + 1;
localStorage.setItem('opens', String(opens));
document.body.prepend('Opened ' + opens + ' times. ');
cep.fs.writeFile({file}, String(opens));
</script></body>"""


def run(exe, out):
    probe = exe.parent / str(uuid.uuid4())
    try:
        probe.mkdir()
    except PermissionError:
        print("Read-only installation:", exe)
    else:
        probe.rmdir()
        raise AssertionError("this installation permits creating a WebView profile")
    assert not os.getenv("WEBVIEW2_USER_DATA_FOLDER"), "unexpected WebView2 override"
    home = out / "home"
    folder = home / "data/CEP/extensions/org.bae.cover"
    if not folder.exists():
        make(str(home), COLORS, PAGE, cover.SIDE)
    opened = folder / "green.txt"
    before = int(opened.read_text()) if opened.exists() else 0
    shots = out / f"after-{before}"
    shots.mkdir(parents=True, exist_ok=True)
    (home / "config").mkdir(exist_ok=True)
    prefs = {"appearance.language": "en", "startup_repair.enable_home_screen": False}
    cover.COLORS = COLORS
    bae = Bae(str(exe), str(shots), prefs, home=str(home))
    try:
        assert until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        case = Case(bae, Results())
        for n in (before + 1, before + 2):
            box = case.float()
            bae.shot(f"open-{n}")
            assert opened.read_text() == str(n), "extension storage did not persist"
            x, y, right, bottom = box
            case.mouse.hand.click(((x + right) / 2, (y + bottom) / 2))
            assert until(lambda: not case.page(), 15, "closed page")
            assert bae.process.poll() is None
            bae.shot(f"closed-{n}")
            print(f"Opened, read and closed panel {n} at {box}")
        assert not exe.with_name(exe.name + ".WebView2").exists()
        post(bae, WM_CLOSE)
        assert bae.process.wait(timeout=45) == 0
    finally:
        if bae.process.poll() is None:
            bae.shot("failure")
            bae.process.kill()
            bae.process.wait(timeout=15)


if __name__ == "__main__":
    previous = unsigned("1")
    try:
        run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
    finally:
        unsigned(previous)
