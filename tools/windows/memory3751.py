"""Exercise the real GUI with a fresh profile and no installed effects."""
import os
import pathlib
import subprocess
import sys
import time

from bae_window import Bae, U, until, open_project, press

exe, project, dest = map(os.path.abspath, sys.argv[1:4])
root = pathlib.Path(dest)
root.mkdir(parents=True, exist_ok=True)
home = None

def launch(name, stall=False):
    global home
    folder = root / name
    folder.mkdir(exist_ok=True)
    if stall:
        os.environ["BAE_DEBUG_STAND_STILL"] = "workspace and preview workers"
    else:
        os.environ.pop("BAE_DEBUG_STAND_STILL", None)
    bae = Bae(exe, str(folder), home=home)
    home = bae.home
    assert until(bae.endpoint, 90, "agent")
    bae.front()
    return bae

def quit_window(bae, stalled):
    start = time.perf_counter()
    assert U.PostMessageW(bae.window, 0x10, 0, 0)
    try:
        code = bae.process.wait(timeout=28)
    except subprocess.TimeoutExpired:
        bae.shot("blocked")
        bae.process.kill()
        raise
    seconds = time.perf_counter() - start
    bae.log.close()
    print("quit", bae.process.pid, "stalled", stalled, "seconds", round(seconds, 3), "exit", code, flush=True)
    if stalled:
        log = pathlib.Path(bae.log.name).read_text(encoding="utf-8", errors="replace")
        assert "quitting stands still at workspace and preview workers" in log
    else:
        assert code == 0
    return seconds

bae = launch("stalled", True)
bae.prepared()
assert open_project(bae, project)
bae.shot("opened")
# A second launch while this instance is live must be forwarded.
env = {**os.environ, "BAE_HOME": home}
forward = subprocess.run([exe, "--log", "info"], env=env, capture_output=True, timeout=30)
print("forwarded", forward.returncode, flush=True)
assert forward.returncode == 0
bae.front()
press(0x20)
time.sleep(1)
first = quit_window(bae, True)
# No cleanup of the profile, instance file or plug-in database between runs.
again = launch("reopened")
again.shot("reopened")
second = quit_window(again, False)
assert first < 3 and second < 3, (first, second)
