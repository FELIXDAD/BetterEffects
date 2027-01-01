"""Real Mercury Transmit windows on an otherwise unused Windows or macOS runner.

    python tools/perf/transmit.py EXE NEW_OUTPUT_DIRECTORY --window
    python tools/perf/transmit.py EXE NEW_OUTPUT_DIRECTORY --bench --profile PREFERENCES_JSON [--baseline OLD_EXE]

Window mode controls the pointer and keyboard and takes screenshots (Pillow).
Only the new output directory is written. Bench mode uses no input. A profile
supplies only the selected real monitor IDs. Without one it measures the test
window, never a dual-display result.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

MAC = sys.platform == "darwin"
SENT = "video output first picture"
ENDED = "video output thread exited"
MASTER = "video.enable_mercury_transmit"
DEVICES = "video.devices"
BACKGROUND = "video.disable_video_output_when_in_background"


def profile(folder, enabled, devices, *, background=False):
    config = folder / "config"
    config.mkdir(parents=True)
    (folder / "user" / "Documents").mkdir(parents=True)
    settings = {"startup_repair.enable_home_screen": False, "video.enable_hdr_previews": True,
                MASTER: enabled, DEVICES: devices, BACKGROUND: background}
    (config / "preferences.json").write_text(json.dumps({
        "kind": "bae-preferences", "version": 1, "data": settings
    }), encoding="utf-8")
    env = dict(os.environ, HOME=str(folder / "user"), BAE_HOME=str(folder))
    for key in ["BAE_DEBUG_LOSE_CARD", "BAE_PLAY_FOOTAGE", "BAE_TEST_TRANSMIT_HALF"]:
        env.pop(key, None)
    return env


def make(exe, folder, width, height, fps, *, white=False, run=subprocess.run):
    """The same animated comp for both measurements. Blue field and a moving red bar."""
    project = folder / "preview.bae"
    patch = ""
    if white:
        patch = f"""
        var white = c.layers.addSolid([1, 1, 1], "white", {width}, {height // 8}, 1);
        white.position.setValue([{width // 2}, {height // 4}]);
        """
    script = f"""
    app.newProject();
    var c = app.project.items.addComp("Transmit", {width}, {height}, 1, 30, {fps});
    c.layers.addSolid([0, 0, 1], "blue", {width}, {height}, 1);
    var bar = c.layers.addSolid([1, 0, 0], "red", {width // 8}, {height}, 1);
    for (var i = 0; i <= 30; i++) {{
        bar.position.setValueAtTime(i, [{width} * (i % 2 ? 0.85 : 0.15), {height // 2}]);
    }}
    {patch}
    c.openInViewer();
    app.project.save(new File({json.dumps(project.as_posix())}));
    "saved";
    """
    calls = [
        ("initialize", {"protocolVersion": "2025-03-26", "capabilities": {},
                        "clientInfo": {"name": "video-preview", "version": "1"}}),
        ("tools/call", {"name": "script_run", "arguments": {"source": script}}),
    ]
    messages = "".join(json.dumps(dict(jsonrpc="2.0", id=i, method=method, params=params)) + "\n"
                       for i, (method, params) in enumerate(calls))
    proc = run([exe, "mcp"], env=profile(folder / "maker", False, []), input=messages,
               text=True, capture_output=True, timeout=120, check=True)
    assert project.is_file(), (proc.stdout[-1000:], proc.stderr[-1000:])
    return project


def run_window(exe, folder, project, enabled=False, devices=None, visual_test=False):
    env = profile(folder, enabled, devices or (["test-half"] if enabled else []))
    env.update(BAE_PLAY_REPORT="120" if visual_test else "20", BAE_PLAY_COMP="Transmit", BAE_PLAY_FULL="1")
    if not devices:
        env["BAE_TEST_TRANSMIT_HALF"] = "1"
    else:
        env.pop("BAE_TEST_TRANSMIT_HALF", None)
    if visual_test:
        # A recoverable loss, never ID3D12Device5::RemoveDevice.
        env["BAE_DEBUG_LOSE_CARD"] = str(folder / "reset.simulate")
    level = "info,bae_frame=debug" if visual_test else "info"
    with (folder / "run.log").open("wb") as log:
        return subprocess.Popen([exe, "--log", level, project], env=env, stdout=log,
                                stderr=subprocess.STDOUT)


def log(folder):
    return (folder / "run.log").read_text(encoding="utf-8", errors="replace")


def wait(proc, test, what, timeout=45):
    until = time.monotonic() + timeout
    while time.monotonic() < until and proc.poll() is None:
        value = test()
        if value:
            return value
        time.sleep(0.25)
    raise AssertionError(f"{what}, exit={proc.poll()}")


def mac(source, language="JavaScript"):
    return subprocess.check_output(["osascript", "-l", language, "-e", source], text=True).strip()


class Desktop:
    def __init__(self, proc, folder):
        self.proc, self.pid, self.folder = proc, proc.pid, folder
        if MAC:
            self.app = f'$.NSRunningApplication.runningApplicationWithProcessIdentifier({self.pid})'
            mac(f'ObjC.import("AppKit"); {self.app}.activateWithOptions(2)')
            self.width, self.height = map(int, mac('ObjC.import("AppKit"); const s = $.NSScreen.mainScreen.frame.size; s.width + " " + s.height').split())
        else:
            sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "windows"))
            import bae_window as win
            self.win = win
            bae = win.Bae.__new__(win.Bae)
            bae.process = proc
            self.hwnd = wait(proc, bae.find, "editor")
            win.U.SetForegroundWindow(self.hwnd)
            self.width, self.height = win.U.GetSystemMetrics(0), win.U.GetSystemMetrics(1)
        wait(proc, self.focus, "editor focus")

    def focus(self):
        if MAC:
            active = mac('ObjC.import("AppKit"); $.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier')
            if active != str(self.pid):
                return False
            # The editor and the output belong to the same application.
            title = mac(f'''tell application "System Events" to tell (first process whose unix id is {self.pid})
                                try
                                    return name of (value of attribute "AXFocusedWindow")
                                on error
                                    return ""
                                end try
                            end tell''', "AppleScript")
            return "preview.bae" in title
        return self.win.U.GetForegroundWindow() == self.hwnd

    def send(self, toggle):
        assert self.focus(), "editor lost the keyboard"
        if MAC:
            flags, key = (0x60000, 44) if toggle else (0, 53)
            mac(f'''ObjC.import("CoreGraphics");
                 for (const down of [true, false]) {{
                     const e = $.CGEventCreateKeyboardEvent(null, {key}, down);
                     $.CGEventSetFlags(e, {flags}); $.CGEventPost(0, e); delay(0.07);
                 }}''')
        elif toggle:
            w = self.win
            for flags in [1, 3]:  # Extended slash on the numeric keypad.
                key = w.Input(1, w.Key(0x6F, 0x35, flags, 0, 0))
                assert w.U.SendInput(1, w.C.byref(key), w.C.sizeof(key)) == 1
                time.sleep(0.08)
        else:
            self.win.press(self.win.ESC)

    def point(self):
        x, y = 3 * self.width // 4, self.height // 2
        if MAC:
            mac(f'ObjC.import("CoreGraphics"); $.CGEventPost(0, $.CGEventCreateMouseEvent(null,5,{{x:{x}, y:{y}}},0))')
        else:
            self.win.U.SetCursorPos(x, y)
        time.sleep(0.4)
        assert self.focus(), "moving onto the video window took focus"

    def minimize(self, state):
        if MAC:
            value = "true" if state else "false"
            result = mac(f'''tell application "System Events" to tell (first process whose unix id is {self.pid})
                                 set editorWindow to first window whose name contains "preview.bae"
                                 set value of attribute "AXMinimized" of editorWindow to {value}
                                 delay 0.6
                                 return value of attribute "AXMinimized" of editorWindow
                             end tell''', "AppleScript")
            assert result == value, f"editor minimized={result}, expected {value}"
            if not state:
                mac(f'ObjC.import("AppKit"); {self.app}.activateWithOptions(2)')
        else:
            self.win.U.ShowWindow(self.hwnd, 6 if state else 9)
            assert bool(self.win.U.IsIconic(self.hwnd)) == state
            if not state:
                self.win.U.SetForegroundWindow(self.hwnd)
        time.sleep(1)

    def picture(self, name, *, opening=False, previous=None):
        from PIL import Image, ImageGrab
        path = self.folder / (name + ".png")
        # A present has been submitted, but the desktop compositor can still be
        # showing the editor. WARP may also take over a second per new frame.
        started = time.monotonic()
        while True:
            if MAC:
                subprocess.run(["screencapture", "-x", "-m", str(path)], check=True)
                image = Image.open(path).convert("RGB")
            else:
                image = ImageGrab.grab(include_layered_windows=True)
            elapsed = time.monotonic() - started
            try:
                center = self.bar_center(image, path)
            except AssertionError:
                if not opening or elapsed >= 15 or self.proc.poll() is not None:
                    image.save(path)
                    raise
            else:
                if previous is None or abs(center - previous) > 10:
                    image.save(path)
                    print(f"{name}: red center {center:.1f} after {elapsed:.2f}s", flush=True)
                    return center
                if elapsed >= 15 or self.proc.poll() is not None:
                    image.save(path)
                    raise AssertionError(f"frozen video during minimize at {center} in {path}")
            time.sleep(0.20)

    @staticmethod
    def bar_center(image, path):
        # Compare screen pixels, not the editor's frame counters. Ignore the cursor.
        w, h = image.size
        left = w // 2
        for y in [h // 12, 11 * h // 12]:
            assert max(image.getpixel((x, y))[c] for x in range(left + 8, w - 8, 8)
                       for c in range(3)) <= 10, f"non-black bar in {path}"
        y = h // 2
        row = [image.getpixel((x, y))[:3] for x in range(left + 4, w - 4)]
        red = [x for x, (r, g, b) in enumerate(row) if r > 165 and g < 95 and b < 95]
        blue = [b for r, g, b in row if b > 165 and g < 95 and r < 95]
        assert len(blue) > 0.7 * len(row) and len(red) > 0.08 * len(row), f"missing picture in {path}"
        return sum(red) / len(red)


def recover(proc, desk, home):
    before = log(home)
    (home / "reset.simulate").touch()
    wait(proc, lambda: "simulated device loss" in log(home), "loss marker")
    wait(proc, lambda: log(home).count(ENDED) > before.count(ENDED), "old presenter did not exit")
    wait(proc, lambda: log(home).count(SENT) > before.count(SENT), "new device did not present", 90)
    desk.picture("03_recovered", opening=True)
    # A new video HWND can already be visible while DXGI still refuses the
    # editor's original HWND. Only successful editor presents emit bae_frame.
    wait(proc, lambda: " bae_frame: " in log(home).partition("GPU device lost (")[2],
         "the editor did not present on its replacement device", 30)


def visual(exe, folder):
    project = make(exe, folder, 640, 360, 30)
    home = folder / "window"
    proc = run_window(exe, home, project, visual_test=True)
    try:
        wait(proc, lambda: "window surface:" in log(home), "main surface", 120)
        time.sleep(8)
        desk = Desktop(proc, folder)
        assert "video output opened" not in log(home)
        desk.send(True)
        wait(proc, lambda: SENT in log(home), "first shortcut did not select the test half")
        desk.point()
        desk.picture("01_on", opening=True)
        assert desk.focus(), "video window stole focus when it became visible"
        desk.minimize(True)
        positions = []
        for i in range(4):
            positions.append(desk.picture(f"02_minimized_{i}", previous=positions[-1] if i else None))
            time.sleep(0.23)
        assert max(positions) - min(positions) > 10, f"frozen video during minimize {positions}"
        desk.minimize(False)
        wait(proc, desk.focus, "focus after restore")
        desk.point()
        desk.send(False)
        wait(proc, lambda: ENDED in log(home), "Esc did not stop output")
        desk.send(True)
        wait(proc, lambda: log(home).count(SENT) == 2, "restart")
        desk.send(True)
        wait(proc, lambda: log(home).count(ENDED) == 2, "shortcut did not stop output")
        desk.send(True)
        wait(proc, lambda: log(home).count(SENT) == 3, "second restart")
        recover(proc, desk, home)
        print("PASS real half-screen window, focus, Esc, minimized playback and recoverable loss", positions)
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=30)


def read_rate(output, on, w, h, mixed):
    output = re.sub(r"\x1b\[[\d;]*m", "", output)
    assert (SENT in output) == on, "output did not match requested state"
    spaces = None
    if on:
        assert f"[{w}, {h}]" in output.split(SENT, 1)[1][:240], "not a full resolution picture"
        assert "video output closed" not in output.split(SENT, 1)[1].split("play report:", 1)[0]
        spaces = next(line.split("video display spaces", 1)[1].strip()
                      for line in output.splitlines() if "video display spaces" in line)
        if mixed:
            assert "main=Auto" in spaces and "video=Extended" in spaces, spaces
    match = re.search(r"pictures in each second: ([0-9 ]+)", output)
    assert match, output[-1000:]
    counts = list(map(int, match[1].split()))
    assert len(counts) >= 20, "incomplete playback"
    return sum(counts[2:20]) / 18, spaces


def bench(exe, folder, settings, mixed):
    devices = json.loads(settings.read_text(encoding="utf-8"))["data"][DEVICES] if settings else []
    if settings:
        assert len(devices) == 1 and "test-half" not in devices, "select exactly one real video monitor"
    results = []
    for w, h, fps in [(3840, 2160, 60), (1920, 1080, 120)]:
        here = folder / f"{w}x{h}-{fps}"
        project = make(exe, here, w, h, fps)
        rates = []
        for on in (False, True):
            home = here / ("on" if on else "off")
            proc = run_window(exe, home, project, enabled=on, devices=devices)
            try:
                assert proc.wait(timeout=240) == 0
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()
            rate, spaces = read_rate(log(home), on, w, h, mixed)
            rates.append(rate)
        off, on = rates
        assert off > 0
        result = dict(width=w, height=h, fps=fps, off=off, on=on, change_percent=100 * (on / off - 1),
                      spaces=spaces, real_monitor=bool(devices), reached_target=min(rates) >= fps * 0.99)
        results.append(result)
        print(result, flush=True)
    (folder / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    if devices:
        assert all(r["reached_target"] and abs(r["change_percent"]) <= 1 for r in results), results
    else:
        print("Single-screen diagnostics only. Dual-monitor speed remains unverified.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--window", action="store_true")
    mode.add_argument("--bench", action="store_true")
    parser.add_argument("--profile", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--mixed-hdr", action="store_true", help="Require SDR editor and extended video")
    args = parser.parse_args()
    if args.mixed_hdr and not (args.bench and args.profile):
        parser.error("--mixed-hdr needs --bench and --profile")
    exe = args.exe.resolve()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    if args.baseline:
        delta = exe.stat().st_size - args.baseline.stat().st_size
        print(f"Release size change {delta:+d} bytes", flush=True)
    if args.window:
        visual(exe, out)
    else:
        bench(exe, out, args.profile, args.mixed_hdr)
    if args.baseline:
        assert delta <= 40 * 1024, delta


if __name__ == "__main__":
    main()
