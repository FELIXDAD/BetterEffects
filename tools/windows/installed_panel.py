"""Open and reopen a CEP panel from a read-only installation (#3499).

    python tools/windows/installed_panel.py path/to/bae.exe output_dir [--portable | --blocked]

Use the same output directory after upgrading to test the next version. Only
on an idle Windows test desktop. Does not change the install permissions.
"""

import argparse
import os
from pathlib import Path
import uuid

from bae_window import Bae, Results, until
from close_one_panel import COLORS, Case, WM_CLOSE, cover, post
from extension_pages import make
from panel_checks import unsigned

PAGE = """<!doctype html><meta charset="utf-8">
<style>body {{background:rgb{color};font:24px sans-serif}}</style>
<body>
<script>
const opens = Number(localStorage.getItem('opens') || '0') + 1;
localStorage.setItem('opens', String(opens));
document.body.prepend('Opened ' + opens + ' times. ');
cep.fs.writeFile({file}, String(opens));
</script></body>"""


def read_only(folder):
    probe = folder / str(uuid.uuid4())
    try:
        probe.mkdir()
    except PermissionError:
        print("Read-only folder:", folder)
    else:
        probe.rmdir()
        raise AssertionError(f"{folder} was writable")


def run(exe, out, portable, blocked):
    old = exe.with_name(exe.name + ".WebView2")
    if not portable:
        read_only(exe.parent)
    if blocked:
        assert old.is_dir()
        read_only(old)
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
            actual = opened.read_text()
            assert actual == str(n), f"expected opening {n}, got {actual}"
            # Use the floating frame's own close button. The 0.2.14 main
            # window interprets WM_CLOSE as quitting the whole application.
            _, top, right, _ = box
            case.mouse.hand.click((right - 10 * bae.scale(), top - 42 * bae.scale()))
            assert until(lambda: not case.page(), 15, "closed page")
            assert bae.process.poll() is None
            bae.shot(f"closed-{n}")
            print(f"Opened, read and closed panel {n} at {box}")
        assert old.is_dir() == (portable or blocked)
        assert (home / "cache/cep").is_dir() != portable
        case.mouse.hand.go(bae.at((0.45, 0.35)))
        post(bae, WM_CLOSE)
        assert bae.process.wait(timeout=45) == 0
    finally:
        if bae.process.poll() is None:
            bae.shot("failure")
            bae.process.kill()
            bae.process.wait(timeout=15)


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("exe", type=Path)
    args.add_argument("out", type=Path)
    mode = args.add_mutually_exclusive_group()
    mode.add_argument("--portable", action="store_true", help="upgrade a writable installation")
    mode.add_argument("--blocked", action="store_true", help="legacy profile is read-only")
    options = args.parse_args()
    previous = unsigned("1")
    try:
        run(options.exe.resolve(), options.out.resolve(), options.portable, options.blocked)
    finally:
        unsigned(previous)
