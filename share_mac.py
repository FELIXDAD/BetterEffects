"""Mac invitation check for the shared GitHub Actions desktop, using its mt tool."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def verify():
    require(sys.platform == "darwin" and os.environ.get("GITHUB_ACTIONS") == "true",
            "Use only on an isolated GitHub macOS runner")
    exe = Path("target/debug/bae").resolve(strict=True)
    mt = Path("mt").resolve(strict=True)
    out = Path("evidence").resolve()
    out.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="team-check-") as folder:
        root = Path(folder)
        home = root / "settings"
        (home / "config").mkdir(parents=True)
        (root / "Documents").mkdir()
        settings = {"kind": "bae-preferences", "version": 1, "data": {
            "appearance.language": "en", "startup_repair.enable_home_screen": False,
            "previews.cache_frames_when_idle": False, "agent.mcp_endpoint": False}}
        (home / "config/preferences.json").write_text(json.dumps(settings))
        env = dict(PATH=os.environ["PATH"], HOME=str(root), BAE_HOME=str(home),
                   BAE_LANG="en", TMPDIR=os.environ["TMPDIR"])
        app = sp.Popen([str(exe), "--log", "off", "--", "bae://join#"], cwd=root,
                       stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL, env=env)
        end = time.monotonic() + 55

        def tool(*args):
            require(app.poll() is None, "isolated BAE exited")
            return sp.check_output([str(mt), *map(str, args)], text=True, timeout=7,
                                   env=dict(os.environ, MT_PID=str(app.pid))).strip()

        def wait(get, stage):
            while time.monotonic() < end:
                found = get()
                if found:
                    return found
                time.sleep(.25)
            raise RuntimeError("Mac check timed out at " + stage)

        def window():
            wins = json.loads(tool("windows", app.pid) or "[]")
            return next((w["id"] for w in wins if w["pid"] == app.pid and
                         w["at"][2] > 500 and w["at"][3] > 350), None)

        def controls():
            items = {}
            for _, title, desc, value, x, y, w, h, _ in json.loads(tool("ax", app.pid) or "[]"):
                if w > 0 and h > 0:
                    for label in (title, desc, value):
                        if label:
                            items[label.strip()] = (x + w / 2, y + h / 2)
            return items

        invalid = "This invitation is invalid. Ask for a new one."

        def prompt():
            rows = controls()
            if all(label in rows for label in (invalid, "Join Project", "Review", "Cancel")):
                return rows["Cancel"]

        def gone():
            rows = controls()
            return len(rows) > 10 and invalid not in rows and "Join Project" not in rows

        try:
            wid = wait(window, "startup")
            tool("front", app.pid)
            wait(prompt, "invalid invitation")
            time.sleep(.5)
            require(window() == wid, "unexpected window")
            shot = out / "team-invalid-mac.png"
            sp.run(["screencapture", "-x", "-o", "-l", str(wid), str(shot)],
                   timeout=6, check=True)
            require(shot.stat().st_size > 1000, "missing window image")
            target = prompt()
            require(target, "prompt changed")
            tool("click", *target)
            wait(gone, "cancel")
            require(not (home / "config/teams.json").exists(), "unexpected team saved")
            (out / "team-invalid-mac.json").write_text(json.dumps(
                {"invalid": True, "cancel": True, "new_team": False}))
            print("PASS invalid invitation, Cancel, no team saved")
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=4)
                except sp.TimeoutExpired:
                    app.kill()
                    app.wait(timeout=3)


if __name__ == "__main__":
    verify()
