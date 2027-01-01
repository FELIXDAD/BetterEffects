"""Windows-only, disposable GitHub runner. Input goes through the actual BAE desktop."""
from datetime import datetime, timezone
from pathlib import Path
import json
import os
import re
import sys
import time
import traceback

from PIL import ImageGrab

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "tools/windows"))
from bae_window import Bae, U
from plugin_market import Market
from press_keys import press

OUT = ROOT / "walk-out"
PANEL = "com.example.panel-align"
PEN = "org.bae.bspline"
ALL = r"^All Plug-ins$"
S = {
    "startup_repair.enable_home_screen": False,
    "appearance.language": "en",
    "appearance.color_theme": "light",
    "appearance.show_tool_tips": False,
    "previews.cache_frames_when_idle": False,
}


def note(kind, **fields):
    now = datetime.now(timezone.utc).isoformat(timespec="milliseconds")
    row = json.dumps(dict(at=now, kind=kind, **fields), ensure_ascii=False)
    with (OUT / "actions.jsonl").open("a", encoding="utf-8") as f:
        print(row, file=f)
    print(row[:430], flush=True)


def until(test, seconds=15, message=None):
    end = time.monotonic() + seconds
    while True:
        result = test()
        if result:
            return result
        if time.monotonic() >= end:
            if message:
                raise AssertionError(message)
            return None
        time.sleep(.28)


def center(rect):
    x, y, r, b = rect
    return ((x + r) // 2, (y + b) // 2)


class Desktop:
    def __init__(self, exe, home):
        self.home = Path(home).resolve()
        self.exe = Path(exe).resolve()
        self.seq = self.sessions = 0
        self.failures = []
        self.app = self.d = None
        self.state = {}
        OUT.mkdir(exist_ok=True)
        assert os.name == "nt" and os.environ.get("GITHUB_ACTIONS") == "true"
        assert self.home.is_relative_to(ROOT) and self.home != ROOT
        assert self.exe.is_relative_to(ROOT) and self.exe.is_file()

    def start(self):
        self.sessions += 1
        self.home.joinpath("config").mkdir(parents=True, exist_ok=True)
        run = OUT / f"launch-{self.sessions}"
        run.mkdir(exist_ok=True)
        settings = None
        if self.sessions == 1:
            config = self.home / "config" / "preferences.json"
            existing = json.loads(config.read_text(encoding="utf-8-sig"))["data"] if config.exists() else {}
            settings = {**existing, **S}
        self.app = Bae(str(self.exe), str(run), settings=settings, home=str(self.home))
        note("start", launch=self.sessions, pid=self.app.process.pid,
             screen=[U.GetSystemMetrics(0), U.GetSystemMetrics(1)], scale=self.app.scale())
        until(self.app.endpoint, 80, "BAE endpoint")
        self.app.prepared(8)
        self.app.front()
        self.d = Market(self.app, str(ROOT / "out" / "notes.png"))
        from market_reader import scoped_reader
        scoped_reader(self)
        press("Esc")
        self.script('app.project.items.addComp("Market", 960, 540, 1, 4, 25).openInViewer(); 1')
        self.d.settle(2)
        self.shot("start")

    def record(self, item):
        data = next((base / "plugins" / item / "installed.json"
                     for base in (self.home, self.home / "data")
                     if (base / "plugins" / item / "installed.json").is_file()), None)
        if not data:
            data = next(self.home.glob(f"**/{item}/installed.json"), None)
        if data:
            try:
                raw = json.loads(data.read_text(encoding="utf-8-sig"))
            except (OSError, ValueError):
                return {}
            version = str(raw.get("version", ""))
            manifest = data.parent / version / "bae-plugin.toml"
            return {"version": version, "approved": bool(raw.get("approval")),
                    "manifest": manifest.is_file(), "folder": str(data.parent.relative_to(self.home))}
        return {}

    def nodes(self):
        assert self.app.process.poll() is None, "BAE quit"
        return self.d.panels.read()

    def boxes(self, pattern):
        w, h = U.GetSystemMetrics(0), U.GetSystemMetrics(1)
        result = []
        for label, x, y, r, b in self.nodes():
            if not (x < r and y < b and re.search(pattern, label, re.I)):
                continue
            cx, cy = center((x, y, r, b))
            if 0 < cx < w and 0 < cy < h:
                result.append((label, x, y, r, b))
        return sorted(result, key=lambda row: (row[2], row[1]))

    def find(self, pattern, seconds=10, *, required=True):
        hits = until(lambda: self.boxes(pattern), seconds,
                     f"no visible control matching {pattern}" if required else None)
        return hits[0] if hits else None

    def click_at(self, at, label, button="left", settle=.48):
        x, y = map(round, at)
        assert 0 < x < U.GetSystemMetrics(0) and 0 < y < U.GetSystemMetrics(1)
        assert self.app.process.poll() is None
        note("click", target=label, xy=[x, y], button=button)
        self.last = None
        self.d.hand.click((x, y), button=button)
        time.sleep(settle)

    def click(self, pattern, seconds=10, **kw):
        name, *rect = self.find(pattern, seconds)
        self.click_at(center(rect), name, **kw)

    def shot(self, stage, details=None):
        self.seq += 1
        slug = f"{self.seq:02}-{stage}"
        time.sleep(.38)
        im = ImageGrab.grab().convert("RGB")
        im.save(OUT / (slug + ".png"))
        try:
            nodes = [] if stage in ("cep-open", "cep-counter", "cep-reopened") else self.nodes()
        except Exception as exc:
            nodes = []
            note("uia-error", error=str(exc)[:160])
        (OUT / (slug + ".json")).write_text(json.dumps(nodes, ensure_ascii=False), encoding="utf-8")
        note("screen", file=slug + ".png", pid=self.app.process.pid if self.app else None,
             controls=len(nodes), panel=self.record(PANEL), pen=self.record(PEN), details=details)
        return nodes

    def run(self, name, action):
        note("begin", step=name)
        try:
            action()
            note("pass", step=name)
            self.state[name] = "pass"
            return True
        except Exception as exc:
            self.failures.append(name)
            self.state[name] = "failed"
            note("fail", step=name, reason=str(exc)[:250])
            traceback.print_exc()
            if self.app:
                try:
                    self.shot("failed-" + name)
                except Exception:
                    traceback.print_exc()
            return False
        finally:
            self.report()

    def report(self):
        (OUT / "summary.json").write_text(json.dumps(self.state, indent=2), encoding="utf-8")

    def open(self):
        if not self.find(ALL, 1, required=False):
            self.app.front()
            self.d.open_market()
        self.find(ALL)

    def close(self):
        if self.find(ALL, .5, required=False):
            from market_tabs import close_market
            close_market(self)

    def script(self, source):
        self.last = None
        data = self.d.script(source)
        try:
            result = json.loads(data)
            data = result.get("result", data) if isinstance(result, dict) else result
        except (ValueError, TypeError):
            pass
        note("project", value=str(data)[:320])
        return str(data)

    def stop(self, clean=True):
        app = self.app
        if not app:
            return
        try:
            if app.process.poll() is None and clean:
                self.close()
                app.front()
                self.script("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES); app.quit(); 1")
                until(lambda: app.process.poll() is not None, 40, "shutdown timed out")
                assert app.process.returncode == 0, f"BAE exit {app.process.returncode}"
        finally:
            forced = app.process.poll() is None
            if forced:
                if clean:
                    ImageGrab.grab().save(OUT / f"shutdown-wait-{self.sessions}.png")
                app.process.kill()
                app.process.wait(10)
            app.log.close()
            note("exit", code=app.process.returncode, pid=app.process.pid, forced=forced)
            self.app = self.d = None
