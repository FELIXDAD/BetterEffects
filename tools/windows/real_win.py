"""The real releases page of GitHub, asked by BAE in its real window (Windows).

    python tools/windows/real_win.py newest|update folder out project

newest: the BAE in `folder` is the released one: asked by Help, it says that it is up to date. update: it is the
same with a lower number: the box comes by itself, and it becomes the released one."""
import os
import re
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import update_itself as T  # noqa: E402
from bae_window import Results, open_project, until  # noqa: E402


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    mode, old, out, project = sys.argv[1], *map(os.path.abspath, sys.argv[2:5])
    results = Results()
    folder = os.path.join(out, "BAE")
    shutil.copytree(old, folder)
    exe, home = os.path.join(folder, "bae.exe"), os.path.join(out, "home")
    os.makedirs(os.path.join(home, "config"))
    first = T.version_of(exe)
    print("this is", first, flush=True)
    if len(sys.argv) > 5:  # (a page of our own says what the newest is)
        from releases_page import publish, serve
        serve(); publish(os.path.abspath(sys.argv[5]))
    began = time.time()
    bae = T.start(exe, out, home)
    results.add(open_project(bae, project) is not False, "a project is open")
    box = T.Box(bae)
    if mode == "newest":
        results.add(box.menu("Help", "Check for Updates"), "Help has “Check for Updates…”")
        said = until(lambda: box.has("up to date", "is available", "is ready", "Could not check"), 90, None)
        time.sleep(1)
        bae.shot("asked")
        results.add(said and "up to date" in said[0] and box.has(f"{first} is the newest version"), f"it says: {said and said[0]}")
    else:
        said = until(lambda: box.has("BAE 0.2.7 is ready") and box.has("Restart and Update"), 400, None)
        results.add(bool(said), f"the box says by itself that 0.2.7 is ready, {time.time() - began:.0f} s after the start")
        bae.shot("ready")
        before = bae.process.pid
        box.press("Restart and Update")
        clicked = time.time()
        T.moment(lambda: bae.process.poll() is not None, 60)
        bae.exe = os.path.normcase(exe)
        T.moment(lambda: T.Running.found(bae, before), 240)
        print(f"TIME the new window {time.time() - clicked:.1f} s after the click", flush=True)
        bae = T.Running(exe, bae, before)
        results.add(T.version_of(exe) == "0.2.7", f"it is {T.version_of(exe)}")
        box = T.Box(bae)
        results.add(until(lambda: box.has("updated to 0.2.7"), 120, None), "it says that it was updated")
        results.add(until(lambda: os.path.basename(project) in T.title_of(bae.window), 60, None), "the project is open again")
        bae.shot("updated")
    logs = os.path.join(home, "logs")
    for name in sorted(os.listdir(logs)):
        if name.endswith(".log"):
            for line in open(os.path.join(logs, name), encoding="utf-8", errors="replace"):
                if "update" in line:
                    print(re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())[:240])
    T.subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True)
    print("RESULT failed:", results.failed, flush=True)
    sys.exit(1 if results.failed else 0)


main()
