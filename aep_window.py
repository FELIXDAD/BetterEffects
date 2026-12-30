"""Open and import an unreadable AE file in an isolated Windows desktop."""
from pathlib import Path
import os
import sys
import time

sys.path.insert(0, "tools/windows")
from bae_window import start, until, write
from press_keys import Panels, press

root = Path("shots").resolve()
root.mkdir(exist_ok=True)
project = root / "broken.aep"
project.write_bytes(b"RIFX\0\0\0\x04Egg!")
bae = start(sys.argv[1], str(root))
try:
    bae.prepared()
    bae.front()
    panels = Panels(bae.window)
    def alert():
        text = " ".join(n for n, *_ in panels.read())
        return text if "broken.aep" in text else None

    for key, name in (("Ctrl+O", "open"), ("Ctrl+I", "import")):
        press(key)
        assert until(bae.dialog, 30, "File picker"), key
        time.sleep(1)
        write(str(project))
        time.sleep(1)
        press("Enter")
        assert until(lambda: not bae.dialog(), 25, "Picker closed")
        text = until(alert, 35, None)
        time.sleep(1)
        bae.shot(name)
        log = (root / "bae.txt").read_text(encoding="utf-8", errors="replace")
        print(name, "found the alert", bool(text), "diagnostics", [s for s in log.splitlines() if "Fold)" in s][-3:])
        assert text and "Fold" in text and ".log" in text and "BAE 0." in text, name
        assert "Fold)" in log
        press("Enter")
        assert until(lambda: not alert(), 25, "Alert closed")
        assert not bae.comps()
finally:
    bae.shot("last")
    bae.process.kill()
    bae.process.wait()
    bae.log.close()
