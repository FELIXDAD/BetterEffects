"""Native face-by-face restoration and clip navigation with the preview-tour build.

Run on a disposable desktop with python suite_active.py path/to/better output.
Only a temporary copy of the demo project is opened and saved.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from suite_preview import Window


def record(w, out, name):
    state = w.inspect()
    keys = ["workspace", "open", "time", "parts", "width", "height"]
    row = {k: state[k] for k in keys}
    row["name"] = name
    print(row, flush=True)
    (out / (name + ".json")).write_text(json.dumps({**row, "labels": state["labels"]},
                                                   ensure_ascii=False), encoding="utf-8")
    shot = w.path.with_suffix(".capture.png")
    w.send("capture", 0.1)
    for _ in range(150):
        if shot.exists():
            shutil.move(shot, out / (name + ".png"))
            return state
        time.sleep(.08)
    raise TimeoutError(name)


def exercise(binary, out, temp):
    source = Path(__file__).resolve().parents[4] / "docs/trial/demo"
    demo = Path(shutil.copy(next(source.glob("5 *.bpr")), temp))
    tour = temp / "input.txt"
    tour.touch()
    home = temp / "home"
    home.mkdir()
    failures = []
    env = dict(os.environ, HOME=str(home), BAE_HOME=str(home / "prefs"), BETTER_TOUR=str(tour))
    faces = ["motion", "draw", "edit", "photo", "leonardo", "blend"]

    def visit(i, phase):
        w.send(str(i + 1), .95)
        state = record(w, out, phase + "-" + faces[i])
        if not state["workspace"].startswith(faces[i]) or not state["open"]:
            failures.append(phase + "-" + faces[i])
        return state["open"], state["time"]

    with subprocess.Popen([binary, demo], env=env) as process:
        try:
            w = Window(tour, process)
            w.opened(demo, True)
            saved = [visit(i, "visit") for i in range(6)]
            for i in [0, 2, 1, 3, 5, 4]:
                actual = visit(i, "return")
                if actual != saved[i]:
                    failures.append((faces[i], saved[i], actual))
            w.send("3", .9)
            prior = record(w, out, "before-clip")
            clips = [(x, y) for name, x, y in prior["labels"] if "三维" in name and y > prior["height"] * .45]
            if not clips:
                failures.append("No 3D clip in the timeline")
            else:
                x, y = max(clips, key=lambda p: p[1])
                w.send(f"move {x} {y}")
                w.send(f"click {x} {y}", .12)
                w.send(f"click {x} {y}", 1.1)
                inside = record(w, out, "inside-clip")
                if not inside["workspace"].startswith("blend"):
                    failures.append("Double-click missed the clip")
                w.send("Escape", .95)
                back = record(w, out, "back")
                if not back["workspace"].startswith("edit") or back["open"] != prior["open"]:
                    failures.append("Lost parent sequence")
                if visit(0, "after-clip") != saved[0]:
                    failures.append("Clip entry overwrote the motion composition")
        finally:
            process.terminate()
            process.wait(25)
    assert not failures, failures


if __name__ == "__main__":
    result = Path(sys.argv[2]).resolve()
    result.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="suite-active-") as work:
        exercise(Path(sys.argv[1]).resolve(), result, Path(work))
