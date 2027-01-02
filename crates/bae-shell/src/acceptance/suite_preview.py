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

    def resource_warnings(self, path, state):
        # A project without its footage or fonts can still test transport.
        # Report missing resources and leave every other modal visible.
        for _ in range(2):
            messages = [text for text, _, _ in state["labels"] if
                        "file(s) missing since" in text or "个文件丢失。" in text or
                        text.startswith(("These fonts are missing", "此电脑上缺少以下字体"))]
            if not messages:
                break
            print("missing resources", path.name, messages, flush=True)
            self.send("Escape", 0.4)
            state = self.inspect()
        return state

    def check_preview(self, path, state):
        self.send("Space")
        # A fully covered Metal window may have no drawable. Consume the actual
        # rendered pictures via the tour instead of measuring wall-clock speed.
        deadline = time.monotonic() + 40
        frames = set()
        image = self.path.with_suffix(".capture.png")
        while time.monotonic() < deadline:
            image.unlink(missing_ok=True)
            self.send("capture", 0.1)
            while not image.exists() and time.monotonic() < deadline:
                time.sleep(0.05)
            if not image.exists():
                break
            with image.open("rb") as png:
                assert png.read(8) == b"\x89PNG\r\n\x1a\n"
            during = self.inspect()
            if during["playing"] and during["time"] is not None:
                frames.add(during["time"])
            if len(frames) >= 3 or not during["playing"]:
                break
        end = self.inspect()
        if end["playing"]:
            self.send("Space", 0.3)
            end = self.inspect()
        print("play", path.name, state["workspace"], state["open"], len(state["items"]),
              sorted(frames), end["time"], end["notice"], flush=True)
        return len(frames) >= 3 and not end["playing"] and path.samefile(end["file"])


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
            # An actionable startup warning, e.g. a missing optional plug-in
            # runner in an unpackaged build, occupies the status bar for 12 s.
            limit = time.monotonic() + 18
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
                if not w.check_preview(p, w.resource_warnings(p, w.opened(p))):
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
