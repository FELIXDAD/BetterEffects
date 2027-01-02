"""Click the real Windows menu from launch through a five-minute idle hook.

Run on an isolated Windows desktop with the stays example and its matching host.
    python tools/windows/resident_wait.py path/to/bae.exe path/to/stays.dll new_output_dir
"""

import ctypes as C
import math
import os
from pathlib import Path
import shutil
import sys
import time

from bae_window import Bae, U, W, press
from plugin_menus import SETTINGS, says_what_it_is
from use_mouse import Hand

U.GetMenuItemRect.argtypes = [W.HWND, W.HMENU, W.UINT, C.POINTER(W.RECT)]
U.IsHungAppWindow.argtypes = [W.HWND]


def popup(bae):
    window = None
    while window := U.FindWindowExW(None, window, "#32768", None):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(window, C.byref(pid))
        if pid.value == bae.process.pid and U.IsWindowVisible(window):
            return True
    return False


def expect(what, check):
    start = time.monotonic()
    while not check():
        assert time.monotonic() - start < 3, f"no {what} in three seconds"
        time.sleep(0.01)


def exercise(bae, log):
    bae.front()
    hand = Hand()
    start = time.monotonic()
    latency, observed = [], {}
    clicks = 0
    while time.monotonic() - start < 390:
        cycle = time.monotonic()
        text = log.read_text(encoding="utf-8") if log.exists() else ""
        for marker in ["stall begin", "stall end", "stall resumed"]:
            if marker in text and marker not in observed:
                observed[marker] = cycle - start
                print(marker, observed[marker], flush=True)
                bae.shot(marker)
        assert bae.process.poll() is None and not U.IsHungAppWindow(bae.window)
        rect = W.RECT()
        expect("menu bar", lambda: U.GetMenuItemRect(bae.window, U.GetMenu(bae.window), 0, C.byref(rect)))
        hand.put((rect.left + rect.right) // 2, (rect.top + rect.bottom) // 2)
        time.sleep(0.05)
        before = time.monotonic()
        hand.press()
        hand.release()
        expect("File menu", lambda: popup(bae))
        latency.append(round((time.monotonic() - before) * 1000))
        if "stall begin" in observed and "stall end" not in observed:
            clicks += 1
            if clicks == 2:
                bae.shot("menu during idle")
        press(0x1B)
        expect("menu dismissal", lambda: not popup(bae))
        if len(latency) % 30 == 1:
            print("clicks", len(latency), "last ms", latency[-1], flush=True)
        if "stall resumed" in observed:
            break
        time.sleep(max(0, cycle + 1 - time.monotonic()))
    print("clicks during stall", clicks, "p95 ms", sorted(latency)[math.ceil(len(latency) * 0.95) - 1],
          "max ms", max(latency), flush=True)
    assert clicks >= 240 and observed["stall end"] - observed["stall begin"] >= 298
    assert 1.8 <= observed["stall resumed"] - observed["stall end"] < 15
    output = Path(bae.log.name).read_text(encoding="utf-8", errors="replace")
    assert output.count("stalled for 3s in idle") == 1
    assert "main thread stalled" not in output


def main(exe, plugin, directory):
    out = Path(directory).resolve()
    out.mkdir(parents=True, exist_ok=False)
    plugins = out / "Plug-ins"
    plugins.mkdir()
    target, log = plugins / "stays.aex", out / "plugin.txt"
    shutil.copy(plugin, target)
    says_what_it_is(str(target))
    os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins), BAE_AEX_ONLY_PLUGIN_PATH="1",
                      BAE_TEST_STAYS=str(log), BAE_TEST_STAYS_ASKS="stall")
    bae = Bae(os.path.abspath(exe), str(out), SETTINGS, "info")
    try:
        exercise(bae, log)
    except BaseException:
        bae.shot("failure")
        raise
    finally:
        bae.process.kill()
        bae.process.wait()
        bae.log.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
