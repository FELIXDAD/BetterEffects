"""Test full and delta updates of two private Linux builds on a loopback release server.

Pass the old and new dist directories, each with a tarball and AppImage. Both
builds must use the same test key and BAE_UPDATE_RELEASES, never a public build.
The new directory must include both signatures and the two signed deltas.
With a Shapes.bae fixture and screenshot directory, also test the background
download and restart in an isolated 1600x1000 Xvfb desktop.
"""
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "windows"))
import releases_page as page  # noqa: E402


def one(folder, suffix):
    [file] = folder.glob(f"BAE-*-x86_64-linux.{suffix}")
    return file


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def restart(program, env, state, project, version, out):
    def x(*args):
        return subprocess.run(["xdotool", *args], env=env, capture_output=True, text=True, timeout=5)

    def window():
        ids = x("search", "--onlyvisible", "--name", project.name).stdout.splitlines()
        if ids:
            title = x("getwindowname", ids[0]).stdout
            return ids[0], title
        return None, ""

    def shot(name):
        subprocess.run(["import", "-window", "root", out / f"{name}.png"], check=True, env=env)

    out.mkdir(parents=True, exist_ok=True)
    with (out / "start.txt").open("w") as log:
        old = subprocess.Popen([program, project], env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        deadline = time.monotonic() + 180
        while time.monotonic() < deadline and old.poll() is None:
            first, title = window()
            if first:
                x("windowsize", first, "1600", "1000", "windowmove", first, "0", "0",
                  "windowfocus", first).check_returncode()
                assert version not in title
                break
            time.sleep(0.5)
        else:
            raise RuntimeError("The original project window did not appear")
        while time.monotonic() < deadline and old.poll() is None:
            if state.exists() and json.loads(state.read_text())["phase"] == "ready":
                break
            time.sleep(0.5)
        else:
            raise RuntimeError(f"No background update, requests: {page.downloaded()}")
        time.sleep(3)
        shot("ready")
        # The download links below the primary button can wrap with a different
        # desktop font. Locate the solid blue rows before clicking anything.
        data = subprocess.check_output([
            "convert", out / "ready.png", "-crop", "120x120+1250+844",
            "-depth", "8", "rgb:-",
        ], env=env)
        assert len(data) == 120 * 120 * 3
        rows = []
        for y in range(120):
            line = data[y * 360:(y + 1) * 360]
            pixels = zip(line[0::3], line[1::3], line[2::3])
            if sum(r < 75 and g < 166 and b > 175 for r, g, b in pixels) >= 80:
                rows.append(y)
        assert len(rows) >= 8 and rows[-1] - rows[0] < 30, rows
        y = 844 + (rows[0] + rows[-1]) // 2
        x("mousemove", "1295", str(y), "sleep", "0.5", "click", "1").check_returncode()
        assert old.wait(45) == 0
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            second, title = window()
            if second and version in title and project.name in title:
                time.sleep(4)
                shot("updated")
                # This is the updater's child. Wait for it to flush settings
                # before the temporary home is checked and removed.
                pid = int(x("getwindowpid", second).stdout)
                fd = os.pidfd_open(pid)
                try:
                    poll = select.poll()
                    poll.register(fd, select.POLLIN)
                    x("windowfocus", second, "sleep", "0.5", "key", "ctrl+q").check_returncode()
                    if not poll.poll(45_000):
                        raise RuntimeError("The updated window did not close")
                finally:
                    os.close(fd)
                return
            time.sleep(0.5)
        raise RuntimeError(f"The new version did not reopen {project.name}")
    except Exception:
        shot("failed")
        raise
    finally:
        if old.poll() is None:
            old.terminate()
        log = Path(env["BAE_HOME"]) / "logs/update.log"
        if log.exists():
            shutil.copyfile(log, out / "update.log")


def check(before, after, suffix, delta, desktop=None):
    old, new = one(before, suffix), one(after, suffix)
    image = suffix == "AppImage"
    page.Page.asked.clear()
    page.Page.packages.clear()
    version = page.publish(str(new))
    if not delta:
        page.Page.packages = {k: v for k, v in page.Page.packages.items() if "-from-" not in k}
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = dict(os.environ, HOME=work, PREFIX=str(root / "install"), BAE_HOME=str(root / "data"),
                   APPIMAGE_EXTRACT_AND_RUN="1", BAE_LANG="en")
        if image:
            program = root / "My editor.AppImage"
            shutil.copyfile(old, program)
            program.chmod(0o755)
            expected = digest(new)
        else:
            for package, where in ((old, root / "before"), (new, root / "after")):
                where.mkdir()
                subprocess.run(["tar", "-xzf", package, "-C", where, "--strip-components=1"], check=True)
            subprocess.run([root / "before/install.sh"], check=True, env=env)
            program = root / "install/bin/bae"
            expected = digest(root / "after/bae")
        mine = (program.parent if image else program.resolve().parent / "Plug-ins") / "mine.bae"
        mine.write_bytes(b"untouched")
        assert digest(program) != expected
        state = (root / f".{program.name}.update" if image else program.resolve().parent / ".update") / "state.json"
        # The updating program ends before the new one can take its place.
        if desktop:
            fixture, out = desktop
            project = root / fixture.name
            shutil.copyfile(fixture, project)
            restart(program, env, state, project, version, out / suffix)
        else:
            subprocess.run([program, "update"], check=True, timeout=240, env=env)
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            if state.exists() and json.loads(state.read_text())["phase"] == "good":
                break
            time.sleep(0.25)
        else:
            raise RuntimeError(state.read_text() if state.exists() else f"No update in {state}")
        assert digest(program) == expected
        assert mine.read_bytes() == b"untouched"
        say = subprocess.check_output([program, "--version"], env=env, text=True, timeout=90)
        assert version in say, say
        downloads = page.downloaded()
        assert downloads and ("-from-" in downloads[-1]) == delta, downloads
        print(f"PASS {old.name} -> {new.name} via {downloads[-1]}", flush=True)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 5):
        sys.exit("update_itself.py old new [Shapes.bae screenshots]")
    page.serve()
    before, after = (Path(arg).resolve() for arg in sys.argv[1:3])
    for kind in ("tar.gz", "AppImage"):
        for small in (False, True):
            check(before, after, kind, small)
    if len(sys.argv) == 5:
        desktop = tuple(Path(arg).resolve() for arg in sys.argv[3:])
        for kind in ("tar.gz", "AppImage"):
            check(before, after, kind, True, desktop)
