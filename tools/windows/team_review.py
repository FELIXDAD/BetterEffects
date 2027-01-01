"""Native Windows invitation review and two isolated application profiles."""
import os
import secrets
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

from bae_window import Bae, press, until
from use_mouse import Mouse


def review(exe, out):
    bae = Bae(str(exe), str(out), {"previews.cache_frames_when_idle": False})
    second = None
    address = "studio.invalid:7443"
    ticket = secrets.token_hex(32)
    pin = secrets.token_hex(32)
    try:
        assert until(bae.endpoint, 45, "endpoint")
        bae.prepared(35)
        bae.front()
        window = Mouse(bae, str(out / "ui.png"))

        def bounds(name):
            return next((row[1:] for row in window.panels.once() if row[0] == name), None)

        def click(name):
            left, top, right, bottom = until(lambda: bounds(name), 20, name)
            window.hand.click(((left + right) / 2, (top + bottom) / 2))
            window.settle()

        # Verify the exposed menu without connecting or displaying credentials.
        window.menu("File", "Collaborate", "Teams")
        click("Connect Manually...")
        assert until(lambda: bounds("Shared Folder..."), 15, "manual connection")
        press(0x1B)
        window.settle()
        assert not bounds("Shared Folder...")

        link = "bae://join#v=1&project=TeamCheck&fp=" + pin + "&ticket=" + ticket + "&via=" + address
        second = subprocess.Popen(
            [str(exe), "--", link],
            env={**os.environ, "BAE_HOME": bae.home},
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        assert second.wait(timeout=45) == 0
        assert until(lambda: bounds("Join"), 30, "review")
        assert bounds("TeamCheck") and bounds(address)
        bae.front()
        press(0x0D)
        window.settle()
        assert bounds("Join") and not bounds("Connecting…")
        click("Cancel")
        assert not bounds("Join")
        assert not bae.comps()
        assert not (Path(bae.home) / "config" / "teams.json").exists()
        print("PASS menu, single-instance link handoff and explicit consent", flush=True)
    finally:
        if second is not None and second.poll() is None:
            second.kill()
        bae.process.kill()
        bae.process.wait(timeout=15)
        bae.log.close()
    # Report only a fixed error if a check fails. No screenshot of an invite.
    for path in out.rglob("*"):
        if path.is_file() and path.suffix in {".log", ".txt", ".json", ".crash", ".bae"}:
            payload = path.read_bytes()
            for item in (ticket, pin, address):
                assert item.encode() not in payload and item.encode("utf-16le") not in payload
    print("PASS no test connection details in logs, settings or recent items", flush=True)


def pair(exe, out):
    """Two independent profiles and native windows on the same runner."""
    running = []
    link = None

    def open_window(tag):
        folder = out / tag
        folder.mkdir()
        b = Bae(str(exe), str(folder), {"previews.cache_frames_when_idle": False})
        running.append(b)
        assert until(b.endpoint, 45, "ready")
        b.front()
        return Mouse(b, str(folder / "ui.png"))

    def launch(b, invitation):
        result = subprocess.run(
            [str(exe), "--", invitation], env={**os.environ, "BAE_HOME": b.home},
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30
        )
        assert result.returncode == 0

    def locate(w, names):
        for row in w.panels.once():
            if row[0] in names and row[3] > row[1] and row[4] > row[2]:
                return row[1:]
        return None

    def click(w, *names):
        bounds = until(lambda: locate(w, names), 22, names[0])
        assert bounds
        left, top, right, bottom = bounds
        w.hand.click(((left + right) / 2, (top + bottom) / 2))
        w.settle(2)

    def add(w, name):
        w.script('app.project.items.addComp("' + name + '", 320, 180, 1, 2, 25).openInViewer(); "ok"')

    try:
        # Keep the second window alive in the background. Credential targets
        # are scoped per team and project, even in a shared Windows account.
        b = open_window("guest")
        a = open_window("owner")
        add(a, "Initial")
        assert until(lambda: len(a.bae.comps()) == 1, 12, "first comp")
        a.menu("File", "Collaborate", "Teams")
        click(a, "Share This Project")
        click(a, "Create Invitation")
        click(a, "Copy Link")
        link = subprocess.check_output(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"],
            stderr=subprocess.DEVNULL, timeout=10).decode("ascii").strip()
        assert link.startswith("https://rimlight.studio/join#")
        print("PASS owner shared and created an invitation", flush=True)
        b.bae.front()
        launch(b.bae, "bae://join#" + link.split("#", 1)[1])
        click(b, "Join")
        assert until(lambda: locate(b, ["Check Again"]), 40, "setup dialog")
        click(b, "Open Project", "Skip and Open")
        assert until(lambda: len(b.bae.comps()) == 1, 25, "first sync")
        add(b, "AddedByGuest")
        assert until(lambda: len(a.bae.comps()) == 2, 25, "guest edit")
        print("PASS guest opened a link, reviewed setup and edited the project", flush=True)
        a.bae.front()
        click(a, "Manage Members")
        click(a, "Remove...")
        click(a, "Remove")
        assert until(lambda: locate(a, ["No invited members yet."]), 15, "empty list")
        print("PASS owner removed this member", flush=True)
    finally:
        for b in running:
            b.process.kill()
            b.process.wait(timeout=15)
            b.log.close()
    fragment = link.split("#", 1)[1]
    sensitive = [v for k, v in (s.split("=", 1) for s in fragment.split("&")) if k in {"ticket", "fp", "via"}]
    for path in out.rglob("*"):
        if path.is_file() and path.suffix in {".log", ".txt", ".crash", ".bae"}:
            data = path.read_bytes()
            for item in sensitive:
                assert item.encode() not in data and item.encode("utf-16le") not in data
    print("PASS no invitation fields in logs, crash files or projects", flush=True)


if __name__ == "__main__":
    try:
        with tempfile.TemporaryDirectory() as out:
            os.environ["BAE_LANG"] = "en"
            review(Path(sys.argv[1]).resolve(), Path(out))
            pair(Path(sys.argv[1]).resolve(), Path(out))
    except Exception as error:
        frames = [(f.name, f.lineno) for f in traceback.extract_tb(error.__traceback__)]
        print("FAIL team review", type(error).__name__, frames[-5:], flush=True)
        raise SystemExit(1) from None
