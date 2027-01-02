"""Probe a packaged Mac effect host on a disposable GitHub runner.

python3 tools/mac/plugin_window.py OLD.app NEW.app report

Both versions load one synthetic plug-in at startup. Read only two newly
created test markers. Leave all system questions unanswered. Drive the
candidate's first real Dialog request while the main window is in front.
"""
import json
import os
from pathlib import Path
import plistlib
import struct
import subprocess
import sys
import tempfile
import time

from docked_panel import EVENTS, osa


def until(ready, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if ready():
            return True
        time.sleep(0.25)
    return False


def front():
    return osa('ObjC.import("AppKit"); $.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier')


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def panel(program, plugin, env, main):
    dialog = dict(
        action="Options", instance=1, owner=0, at=dict(time=0, step=1, scale=24),
        layer=dict(start=0, in_point=0, out_point=1, stretch=1, draft=False, pixel_aspect=1,
                   duration=1, adjustment=False, three_d=False, solid=False, bounds=[0, 0, 32, 24],
                   comp_background=[0, 0, 0], to_world=None, kind="Av", id=1),
        values=[], controls={}, comp=[],
        context=dict(animation=dict(document=0, params=[]), comp=None, masks=[]),
    )
    request = json.dumps(dict(Dialog=dict(plugin=str(plugin), effect=0, dialog=dialog))).encode()
    log = out / "panel.log"
    log.touch()
    env = dict(env, BAE_PROBE_PANEL="1", BAE_PROBE_LOG=str(log))
    assert until(lambda: front() == str(main.pid)), "BAE did not come to the front"
    shot("main")
    child = subprocess.Popen([program], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        child.stdin.write(struct.pack("<I", len(request)) + request)
        child.stdin.flush()
        active = until(lambda: "panel 1 key 1" in log.read_text() or child.poll() is not None, 12)
        shot("first-panel")
        if child.poll() is not None:
            raise RuntimeError(child.stdout.read(1024))
        assert active and "policy 1 " in log.read_text(), log.read_text()
        assert front() == str(child.pid), "the dialog was not in front"
        osa(EVENTS + "key(0,0);")
        assert until(lambda: "text a" in log.read_text(), 5), log.read_text()
        shot("typed")
        assert front() == str(child.pid)
        osa(EVENTS + """
            function command(down) {
                const event = $.CGEventCreateKeyboardEvent(null,55,down);
                $.CGEventSetFlags(event, down ? 0x100000 : 0);
                $.CGEventPost(0, event);
                delay(0.1);
            }
            command(true);
            try { key(48,0x100000); } finally { command(false); }
        """)
        back = until(lambda: front() == str(main.pid) and "panel 0 key 0 text a" in log.read_text(), 6)
        shot("command-tab")
        assert back, log.read_text()
    finally:
        stop(child)
        print(log.read_text())


def shot(name):
    time.sleep(0.6)
    subprocess.run(["screencapture", "-x", out / (name + ".png")], check=True)


def probe(app, folder, version):
    log = out / (version + ".log")
    log.touch()
    env = dict(os.environ, BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(folder),
               BAE_HOME=str(folder.parent / version), BAE_PROBE_LOG=str(log),
               BAE_PROBE_DOCUMENT=doc.name, BAE_PROBE_DOWNLOAD=download.name)
    mac = app / "Contents/MacOS"
    with (out / (version + "-app.log")).open("wb") as stream:
        main = subprocess.Popen([mac / "bae", "--log", "info"], env=env, stdout=stream, stderr=stream)
        try:
            reached = until(lambda: "before BAE_PROBE_" in log.read_text(), 60)
            done = until(lambda: "after BAE_PROBE_DOWNLOAD" in log.read_text(), 10)
            shot(version + "-startup")
            events = log.read_text()
            print(version, main.pid, events, flush=True)
            if version == "candidate" and done:
                runner = mac / "bae-aex-runner.app/Contents/MacOS/bae-aex-runner"
                panel(runner, folder / "Probe.plugin", env, main)
                assert "policy 1 io.github.felixdad.bae.aex-runner" in events
            assert reached and done, "Folder access did not complete. Inspect the startup screenshot."
            assert f" {main.pid} policy " in events, "plug-in was not loaded by BAE's child"
            assert "after BAE_PROBE_DOCUMENT 66" in events and "after BAE_PROBE_DOWNLOAD 66" in events
        finally:
            stop(main)


def make_plugin(root):
    contents = root / "Probe.plugin/Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    with (contents / "Info.plist").open("wb") as info:
        plistlib.dump(dict(CFBundleExecutable="Probe", CFBundlePackageType="BNDL",
                           CFBundleIdentifier="test.bae.probe"), info)
    subprocess.run(["xcrun", "clang", "-fobjc-arc", "-bundle", "-framework", "AppKit",
                    Path(__file__).with_suffix(".m"), "-o", contents / "MacOS/Probe"], check=True)


if __name__ == "__main__":
    if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
        sys.exit("Requires a disposable macOS Actions runner")
    old, new, out = [Path(p).resolve() for p in sys.argv[1:]]
    out.mkdir(parents=True, exist_ok=True)
    for folder in ("Documents", "Downloads"):
        (Path.home() / folder).mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as work, \
            tempfile.NamedTemporaryFile(dir=Path.home() / "Documents") as doc, \
            tempfile.NamedTemporaryFile(dir=Path.home() / "Downloads") as download:
        for marker in (doc, download):
            marker.write(b"BAE")
            marker.flush()
        root = Path(work) / "plugins"
        make_plugin(root)
        failures = []
        for app, version in ((old, "released"), (new, "candidate")):
            try:
                probe(app, root, version)
            except AssertionError as error:
                failures.append((version, str(error)))
        assert not failures, failures
