"""Exercise file identity, all six workspaces, playback and native Save.

Run with a better binary built with bae-shell/preview-tour. Additional native
projects are opened read-only by the test. Only disposable examples are saved.
"""
from itertools import count
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile


class Window:
    def __init__(self, path, process):
        self.path = path
        self.process = process
        self.counter = count(1)

    def send(self, command, delay=0.25):
        if self.process.poll() is not None:
            raise RuntimeError(f"window exited with {self.process.returncode}")
        text = f"{next(self.counter)} {command}"
        partial = self.path.with_suffix(".next")
        partial.write_text(text, encoding="utf-8")
        partial.replace(self.path)
        time.sleep(delay)
        return text

    def inspect(self):
        key = self.send("inspect", 0.05)
        for _ in range(220):
            try:
                state = json.loads(self.path.with_suffix(".status.json").read_text(encoding="utf-8"))
                if state["request"].strip() == key:
                    return state
            except (FileNotFoundError, json.JSONDecodeError):
                pass
            time.sleep(0.04)
        raise TimeoutError(key)

    def opened(self, path, first=False):
        if not first:
            self.send(f"open {path}", 0.65)
        for _ in range(50):
            s = self.inspect()
            if s.get("file") and path.samefile(s["file"]) and s["items"]:
                time.sleep(0.55)
                return self.inspect()
            time.sleep(0.12)
        raise AssertionError((path.name, s.get("file"), s.get("notice"), s.get("workspace")))


def run(binary, temp, additional):
    base = Path(__file__).resolve().parents[4] / "docs/trial/demo"
    names = {".bae": "motion", ".bai": "draw", ".bpr": "edit", ".bps": "photo",
             ".brp": "leonardo", ".bblend": "blend"}
    paths = [Path(shutil.copy(p, temp)) for p in sorted(base.glob("[1-6] *")) if p.suffix in names]
    assert len(paths) == len(names)
    tour = temp / "input.txt"
    tour.touch()
    home = temp / "home"
    home.mkdir()
    env = dict(os.environ, HOME=str(home), BAE_HOME=str(home / "prefs"), BETTER_TOUR=str(tour))
    with subprocess.Popen([binary, paths[0]], env=env) as process:
        try:
            w = Window(tour, process)
            previous = w.opened(paths[0], True)
            reminders = {"Preview build. Keep a backup of important projects.", "预览版，重要工程先留一份"}
            limit = time.monotonic() + 8
            while previous["notice"] not in reminders and time.monotonic() < limit:
                time.sleep(0.1)
                previous = w.inspect()
            print("native initial notice", previous["notice"], flush=True)
            for i, face in enumerate(names.values(), 1):
                w.send(str(i), 0.8)
                s = w.inspect()
                print("switch", i, s["workspace"], Path(s["file"]).name, flush=True)
                assert s["workspace"].startswith(face) and s["file"] == previous["file"]
            for p in paths:
                s = w.opened(p)
                assert s["workspace"].startswith(names[p.suffix]), (p.name, s["workspace"])
                before = p.stat().st_mtime_ns
                w.send("Cmd+S", 0.8)
                for _ in range(20):
                    saved = w.inspect()
                    if not saved["saving"] and p.stat().st_mtime_ns != before:
                        break
                    time.sleep(0.1)
                print("save", p.name, saved["workspace"], p.stat().st_mtime_ns != before,
                      saved["dirty"], saved["notice"], flush=True)
                assert p.stat().st_mtime_ns != before and not saved["dirty"]
                assert p.samefile(saved["file"]) and zipfile.is_zipfile(p)
            for p in paths:
                assert w.opened(p)["items"], p.name
            markers = list(home.rglob("preview-format-notice"))
            print("native round trips, reminder count", len(markers), flush=True)
            stalled = []
            for p in additional:
                first = w.opened(p)
                # A cold project can still be building its first preview. Sample
                # the running clock, since Stop can restore the original time.
                w.send("keydown Space", 0.16)
                w.send("keyup Space", 0.24)
                deadline = time.monotonic() + 40
                frames = set()
                during = w.inspect()
                while time.monotonic() < deadline:
                    if during["playing"] and during["time"] is not None:
                        frames.add(during["time"])
                    if len(frames) >= 3:
                        break
                    time.sleep(0.2)
                    during = w.inspect()
                if during["playing"]:
                    w.send("Space", 0.3)
                end = w.inspect()
                print("play", p.name, first["workspace"], first["open"], len(first["items"]),
                      sorted(frames), during["playing"], end["time"], end["notice"], flush=True)
                if len(frames) < 3 or not p.samefile(end["file"]):
                    stalled.append(p.name)
            assert not stalled, stalled
            assert len(markers) == 1, markers
            assert previous["notice"] in reminders, previous["notice"]
        finally:
            process.terminate()
            try:
                process.wait(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="suite-window-") as directory:
        run(Path(sys.argv[1]).resolve(), Path(directory).resolve(),
            [Path(arg).resolve() for arg in sys.argv[2:]])
