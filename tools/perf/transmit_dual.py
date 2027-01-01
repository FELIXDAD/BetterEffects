"""One unattended Windows Mercury Transmit check. See docs/test-reports/transmit.md.

    python -B tools/perf/transmit_dual.py EXE --dry-run --out evidence
    python -B tools/perf/transmit_dual.py EXE --start YYYY-MM-DDTHH:MMZ --ops-clear --out NEW_ZIP

No simulated input, elevation, settings changes, display changes or network transfer.
"""

import argparse
from contextlib import contextmanager
import csv
import ctypes as C
from ctypes import wintypes as W
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import time
import zipfile

from PIL import ImageGrab

from transmit import ENDED, SENT, log, make, profile
from transmit_dxgi import U, count_updates, displays, hdr_sample

U.GetForegroundWindow.restype = U.CreateWindowExW.restype = U.OpenInputDesktop.restype = W.HANDLE
U.WindowFromPoint.restype = W.HWND
U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
K = C.windll.kernel32
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def desktop():
    session = W.DWORD()
    require(K.ProcessIdToSessionId(os.getpid(), C.byref(session))
            and session.value == K.WTSGetActiveConsoleSessionId()
            and not U.GetSystemMetrics(0x1000), "need the active physical console")
    handle = U.OpenInputDesktop(0, 0, 1)  # DESKTOP_READOBJECTS
    require(handle, "input desktop not available")
    try:
        name, size = C.create_unicode_buffer(128), W.DWORD()
        require(U.GetUserObjectInformationW(W.HANDLE(handle), 2, name, C.sizeof(name), C.byref(size))
                and name.value.lower() == "default", "desktop locked or secure")
    finally:
        U.CloseDesktop(W.HANDLE(handle))
    last = (W.DWORD * 2)(8, 0)
    require(U.GetLastInputInfo(last), "cannot determine idle time")
    return last[1]


def idle(exe):
    blocked = {"bae", "bettereffects", "afterfx", "aerender", "adobe premiere pro", "premiere",
               "adobe media encoder", "blender", "ffmpeg", "cinema 4d", "redshiftcmdline",
               "unrealeditor", "davinci resolve", "resolve", "nuke", "houdini", "render",
               exe.stem.lower()}
    listing = subprocess.check_output([Path(os.environ["SystemRoot"]) / "System32/tasklist.exe", "/fo", "csv", "/nh"],
                                      creationflags=subprocess.CREATE_NO_WINDOW, timeout=8)
    running = {Path(row[0]).stem.lower() for row in csv.reader(listing.decode("mbcs", "replace").splitlines()) if row}
    require("explorer" in running and not (running & blocked), "desktop not available or another app is busy")


@contextmanager
def job():
    """Unshared job, so an interrupted run cannot leave BAE or its helpers on the desktop."""
    K.CreateJobObjectW.restype = W.HANDLE
    handle = W.HANDLE(K.CreateJobObjectW(None, None))
    require(handle and C.sizeof(W.HANDLE) == 8, "need a private 64-bit Windows job")
    try:
        # JOBOBJECT_EXTENDED_LIMIT_INFORMATION, BasicLimitInformation.LimitFlags
        limits = (W.DWORD * 36)()
        limits[4] = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        require(K.SetInformationJobObject(handle, 9, limits, C.sizeof(limits)), "job limit failed")
        yield handle
    finally:
        K.CloseHandle(handle)


class Guard:
    """Stop only our own subprocess on any input, desktop switch or time limit."""

    def __init__(self, args):
        self.live = not args.dry_run
        self.end = time.monotonic() + 1000
        self.proc = self.error = None
        self.stop = threading.Event()
        if self.live:
            start = datetime.strptime(args.start, "%Y-%m-%dT%H:%MZ").replace(tzinfo=timezone.utc)
            remaining = start.timestamp() + 20 * 60 - time.time()
            require(args.ops_clear and 180 < remaining <= 1200, "outside cleared twenty-minute slot")
            self.end = time.monotonic() + remaining - 90
            self.last = desktop()
            require(600000 <= ((K.GetTickCount() - self.last) & 0xffffffff) < 0x80000000,
                    "need ten uninterrupted idle minutes")
            idle(args.exe)
        self.thread = threading.Thread(target=self.monitor, daemon=True)
        self.thread.start()

    def check(self):
        require(not self.error, self.error)
        require(time.monotonic() < self.end, "time limit reached")
        if self.live:
            require(desktop() == self.last, "keyboard or pointer activity")

    def monitor(self):
        try:
            while not self.stop.wait(0.04):
                self.check()
        except Exception as exc:
            self.error = str(exc)
            if self.proc and self.proc.poll() is None:
                self.proc.kill()

    @contextmanager
    def child(self, cmd, env, **kwargs):
        if self.live:
            idle(cmd[0])
        self.check()
        for key in list(env):
            if key.startswith("BAE_") and key not in {"BAE_HOME", "BAE_PLAY_REPORT", "BAE_PLAY_FULL",
                                                   "BAE_PLAY_COMP", "BAE_TEST_TRANSMIT_HALF",
                                                   "BAE_GPU_VALIDATION"}:
                del env[key]
        home = Path(env["BAE_HOME"])
        for name in ("APPDATA", "LOCALAPPDATA", "TEMP", "TMP"):
            env[name] = str(home / name)
            Path(env[name]).mkdir()
        env["USERPROFILE"] = env["HOME"]
        with job() as handle, subprocess.Popen(cmd, cwd=home, env=env, **kwargs) as proc:
            self.proc = proc
            try:
                require(K.AssignProcessToJobObject(handle, W.HANDLE(int(proc._handle))), "job assignment failed")
                self.check()
                yield proc
            finally:
                if proc.poll() is None:
                    proc.kill()
                proc.wait(timeout=10)
                self.proc = None
                self.check()

    def maker(self, cmd, *, env, input, timeout, **_):
        with self.child(cmd, env, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE) as proc:
            out, err = proc.communicate(input, timeout=timeout)
            require(proc.returncode == 0, "synthetic project creation failed")
            return subprocess.CompletedProcess(cmd, proc.returncode, out, err)

    def close(self):
        self.stop.set()
        self.thread.join()


def rectangle(window):
    r = W.RECT()
    if U.GetWindowRect(window, C.byref(r)):
        return r.left, r.top, r.right, r.bottom


def windows(pid, target):
    editor, video = None, None

    @ENUM
    def visit(hwnd, _):
        nonlocal editor, video
        owner = W.DWORD()
        U.GetWindowThreadProcessId(hwnd, C.byref(owner))
        if owner.value == pid and U.IsWindowVisible(hwnd):
            title = C.create_unicode_buffer(256)
            U.GetWindowTextW(hwnd, title, len(title))
            if "preview.bae" in title.value:
                editor = hwnd
            elif not title.value and rectangle(hwnd) == target:
                video = hwnd
        return True

    require(U.EnumWindows(visit, 0), "cannot inspect test windows")
    return editor, video


def on_top(hwnd, rect):
    x, y, right, bottom = rect
    return hwnd and U.WindowFromPoint(W.POINT((x + right) // 2, (y + bottom) // 2)) == hwnd


def unobscured(video, rect):
    """Reject screenshots if any visible window overlaps the real output."""
    clear = False

    @ENUM
    def visit(hwnd, _):
        nonlocal clear
        if hwnd == video:
            clear = True
            return False
        if U.IsWindowVisible(hwnd) and (box := rectangle(hwnd)):
            if box[0] < rect[2] and box[1] < rect[3] and box[2] > rect[0] and box[3] > rect[1]:
                cloaked = W.DWORD()
                C.windll.dwmapi.DwmGetWindowAttribute(hwnd, 14, C.byref(cloaked), 4)
                return bool(cloaked.value)
        return True

    U.EnumWindows(visit, 0)
    return clear


def wait(guard, test, what, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        guard.check()
        require(guard.proc.poll() is None, f"test process exited waiting for {what}")
        if (result := test()):
            return result
        time.sleep(0.12)
    raise RuntimeError(f"timeout waiting for {what}")


def owned_window(guard, window):
    guard.check()
    owner = W.DWORD()
    U.GetWindowThreadProcessId(window, C.byref(owner))
    require(owner.value in (os.getpid(), guard.proc.pid), "lost ownership of test window")


def focus(guard, window):
    owned_window(guard, window)
    if U.GetForegroundWindow() != window:
        U.SetForegroundWindow(window)
    wait(guard, lambda: U.GetForegroundWindow() == window, "test window focus", 5)


@contextmanager
def cover(guard, rect, activate):
    """Opaque black static control, either a non-activating cover or a separate foreground app."""
    guard.check()
    x, y, right, bottom = rect
    style = 0x88 | (0 if activate else 0x08000000)  # TOOLWINDOW | TOPMOST | NOACTIVATE
    hwnd = U.CreateWindowExW(style, "STATIC", "", 0x80000004, x, y, right - x, bottom - y,
                             None, None, None, None)  # WS_POPUP | SS_BLACKRECT
    require(hwnd, "cannot create cover")
    try:
        U.ShowWindow(hwnd, 5 if activate else 4)
        U.UpdateWindow(hwnd)
        if activate:
            focus(guard, hwnd)
        require(on_top(hwnd, rect), "test cover not in front")
        yield hwnd
    finally:
        U.DestroyWindow(hwnd)


def layout(dry):
    w, h = U.GetSystemMetrics(0), U.GetSystemMetrics(1)
    if dry:
        require(U.GetSystemMetrics(80) == 1, "CI needs one display")
        try:
            source = displays()[0]
        except (RuntimeError, IndexError):
            # A software-only remote desktop may have no DisplayConfig target.
            source = dict(rect=(0, 0, w, h))
        return [source, dict(key="test-half", rect=(w // 2, 0, w // 2 * 2, h), name=source.get("name"))]
    screens = displays()
    require(len(screens) == 2 and (w, h) == (3840, 2160), "unexpected display count or primary")
    for d, (rect, hz, bits, hdr) in zip(screens, [
        ((0, 0, 3840, 2160), 144, 10, True), ((3840, 0, 6000, 3840), 60, 8, False)
    ]):
        require(d["rect"] == rect and d["hz"] and abs(d["hz"] - hz) < 0.6
                and d["bits"] == bits and d["hdr"] == hdr, "display mode differs from the reserved setup")
    require(screens[0]["sdr_white_nits"], "missing HDR desktop white reference")
    return screens


@contextmanager
def editor(test, project, name, on, seconds, background=False):
    args, guard, screens, root, evidence = test
    folder = root / name
    env = profile(folder, on, [screens[1]["key"]], background=background)
    env.update(BAE_PLAY_REPORT=str(seconds), BAE_PLAY_COMP="Transmit", BAE_PLAY_FULL="1")
    if args.dry_run:
        env["BAE_TEST_TRANSMIT_HALF"] = "1"
    rect = screens[1]["rect"]
    with (folder / "run.log").open("wb") as stream:
        try:
            with guard.child([args.exe, "--log", "info", project], env, stdout=stream,
                             stderr=subprocess.STDOUT) as proc:
                def pair():
                    return windows(proc.pid, rect)

                main = wait(guard, lambda: pair()[0], "editor")
                focus(guard, main)
                wait(guard, lambda: "window surface:" in log(folder), "first surface")
                if on:
                    wait(guard, lambda: pair()[1] and SENT in log(folder), "test output")
                require(bool(pair()[1]) == on and U.GetForegroundWindow() == main, "window or focus mismatch")
                yield main, pair, folder
        finally:
            # Keep just the measurement lines. No desktop paths, device IDs or unrelated logs.
            lines = [line for line in log(folder).splitlines() if any(
                text in line for text in ("play report:", "pictures in each second:", "video output ",
                                          "video display spaces", "window surface:"))]
            (evidence / f"{name}.log").write_text("\n".join(lines), encoding="utf-8")


class Counter:
    def __init__(self, name):
        self.events = []
        self.ready, self.stop = threading.Event(), threading.Event()
        self.error = None

        def collect():
            try:
                count_updates(name, self.stop, self.events, self.ready)
            except Exception as exc:
                self.error = str(exc)
                self.ready.set()

        self.worker = threading.Thread(target=collect, daemon=True)

    def __enter__(self):
        self.worker.start()
        self.ready.wait(6)
        return self

    def __exit__(self, *_):
        self.stop.set()
        self.worker.join(5)
        require(not self.worker.is_alive(), "DXGI probe stalled")


def counts(text, seconds, on, w, h):
    text = re.sub(r"\x1b\[[\d;]*m", "", text)
    require((SENT in text) == on, "unexpected transmit state")
    if on:
        require(f"source=[{w}, {h}]" in text, "unexpected preview resolution")
        require("video output closed" not in text.split("play report:", 1)[0], "video stopped early")
    match = re.search(r"pictures in each second: ([0-9 ]+)", text)
    require(match, "missing editor report")
    series = list(map(int, match[1].split()))[:seconds]
    require(len(series) == seconds and sum(series[2:]) > 0, "incomplete playback")
    end = re.search(r"(?m)^(\d{4}-\S+Z) .*play report:", text)
    require(end, "missing report timestamp")
    return series[2:], datetime.fromisoformat(end[1].replace("Z", "+00:00")).timestamp()


def benchmark(test, project, w, h, fps, on):
    args, guard, screens, root, _ = test
    duration = 7 if args.dry_run else 20
    name = f"{w}x{h}-{fps}-{'on' if on else 'off'}"
    print("Playing", name, flush=True)
    with editor(test, project, name, on, duration) as (main, pair, folder):
        # Both real arms use the same observer. A half-screen shares the editor's desktop,
        # so those updates cannot be attributed to the video alone.
        with Counter(screens[1].get("name") or r"\\.\DISPLAY1") as counter:
            start = time.time()
            while guard.proc.poll() is None and "play report:" not in log(folder):
                guard.check()
                require(time.time() - start < 90, "playback timeout")
                require((U.GetForegroundWindow() == main and bool(on_top(pair()[1], screens[1]["rect"])) == on)
                        or "play report:" in log(folder), "editor focus or screen changed")
                time.sleep(0.25)
            require(guard.proc.wait(timeout=25) == 0, "playback process failed")
    text = log(root / name)
    series, end = counts(text, duration, on, w, h)
    seconds = len(series)
    row = dict(main_per_second=series, main_frames=sum(series), main_fps=sum(series) / seconds,
               seconds=seconds, video_frames=None if on else 0)
    if not args.dry_run:
        updates = [(stamp - end + seconds, n) for stamp, n in counter.events if end - seconds <= stamp < end]
        row.update(observed_updates=sum(n for _, n in updates), batches=sum(n > 1 for _, n in updates),
                   observer_error=counter.error, observed_from_start=start <= end - seconds)
        if on and not counter.error and row["observed_from_start"]:
            row.update(video_frames=row["observed_updates"], video_fps=row["observed_updates"] / seconds)
            row["video_per_second"] = [sum(n for at, n in updates if i <= at < i + 1) for i in range(seconds)]
            row["mixed"] = "main=ExtendedSrgbLinear video=Auto" in text
    else:
        row["ci_observer"] = counter.error or f"{len(counter.events)} shared desktop updates"
    return row


def frame_sample(guard, pair, rect, dest, previous=None):
    """Only save the synthetic video window, never the desktop behind a closed output."""
    x0, y0, x1, y1 = rect
    width, height = x1 - x0, y1 - y0
    video_y = round(height / 2 - width * 9 / 64)

    def sample():
        win = pair()[1]
        require(on_top(win, rect) and (not guard.live or unobscured(win, rect)), "video obscured")
        image = ImageGrab.grab(bbox=rect, include_layered_windows=True, all_screens=True).convert("RGB")
        guard.check()
        require(pair()[1] == win and image.size == (width, height)
                and (not guard.live or unobscured(win, rect)), "video window changed")
        row = [image.getpixel((x, height // 2)) for x in range(width)]
        red = [x for x, (r, g, b) in enumerate(row) if r > 165 and g < 95 and b < 95]
        blue = sum(b > 165 and g < 95 and r < 95 for r, g, b in row)
        if not (0.10 * width < len(red) < 0.15 * width and blue > 0.8 * width):
            return
        position = round(sum(red) / len(red), 2)
        if previous is not None and abs(previous - position) < 8:
            return
        white = image.getpixel((width // 2, video_y))
        if min(white) < 210:
            return
        for y in (height // 12, 11 * height // 12):
            require(all(max(image.getpixel((x, y))) <= 10 for x in range(8, width - 8, 8)),
                    "non-black padding")
        image.save(dest)
        return position, white

    return wait(guard, sample, f"moving bar and white stripe in {dest.name}", 14)


def viewer_patch(guard, main, screen, evidence):
    """Find a long white stripe between two saturated rows. Keep only a small test patch."""
    x0, y0, x1, y1 = rectangle(main)
    bounds = max(x0, 0), max(y0, 0), min(x1, screen["rect"][2]), min(y1, screen["rect"][3])

    def find():
        require(U.GetForegroundWindow() == main, "editor no longer in front")
        image = ImageGrab.grab(bbox=bounds, include_layered_windows=True, all_screens=True).convert("RGB")
        scale = max(1, image.width // 600)
        small = image.resize((image.width // scale, image.height // scale))
        pixels = small.load()
        for x in range(12, small.width - 12, 8):
            colored = None
            for y in range(1, small.height - 1):
                r, g, b = pixels[x, y]
                if max(r, b) > 160 and min(r, b) < 110 and g < 100:
                    if colored is not None and y - colored >= 5:
                        mid = (y + colored) // 2
                        if all(min(pixels[i, mid]) > 200 for i in range(x - 9, x + 10)):
                            px, py = x * scale + scale // 2, mid * scale + scale // 2
                            sx, sy = bounds[0] + px, bounds[1] + py
                            if U.WindowFromPoint(W.POINT(sx, sy)) == main:
                                image.crop((px - 8, (colored - 1) * scale, px + 8, (y + 1) * scale)).save(
                                    evidence / "viewer-white.png")
                                return sx, sy, image.getpixel((px, py))
                    colored = y
        return None

    x, y, rgb = wait(guard, find, "editor white patch", 10)
    result = dict(rgb=rgb)
    if guard.live:
        sample = hdr_sample(screen["name"], x, y)
        nits = 80 * sum(a * b for a, b in zip(sample, (0.2126, 0.7152, 0.0722)))
        result.update(scRGB=sample, signal_nits=nits, reference_nits=screen["sdr_white_nits"],
                      reference_error_percent=100 * (nits / screen["sdr_white_nits"] - 1))
    return result


def behavior(test, project, report):
    args, guard, screens, _, evidence = test
    rect = screens[1]["rect"]
    with editor(test, project, "visible", True, 120) as (main, pair, _):
        def motion(state):
            print("Checking", state, flush=True)
            a, white = frame_sample(guard, pair, rect, evidence / f"{state}-a.png")
            time.sleep(0.23)
            b, _ = frame_sample(guard, pair, rect, evidence / f"{state}-b.png", a)
            report[state] = [a, b]
            return white

        report["sdr_rgb"] = motion("front")
        report["sdr_relative_white"] = sum(
            weight * ((value / 255 + 0.055) / 1.055) ** 2.4
            for weight, value in zip((0.2126, 0.7152, 0.0722), report["sdr_rgb"]))
        if guard.live:
            try:
                report["hdr_white"] = viewer_patch(guard, main, screens[0], evidence)
            except (OSError, RuntimeError) as exc:
                guard.check()
                require(U.GetForegroundWindow() == main, "lost focus while sampling white")
                report["white_error"] = str(exc)
        # Cover the full editor on hardware. In the half-window rehearsal cover its visible half.
        clip = min(rect[0], screens[0]["rect"][2])
        with cover(guard, (0, 0, clip, screens[0]["rect"][3]), False):
            time.sleep(1)
            motion("covered")
            require(U.GetForegroundWindow() == main, "non-activating cover stole focus")
        owned_window(guard, main)
        U.ShowWindow(main, 6)
        wait(guard, lambda: U.IsIconic(main), "minimize")
        time.sleep(1)
        motion("minimized")
        require(U.IsIconic(main), "editor unexpectedly restored")
        owned_window(guard, main)
        U.ShowWindow(main, 9)
        focus(guard, main)
        with cover(guard, (12, 12, 132, 108), True) as other:
            time.sleep(1)
            motion("background")
            require(U.GetForegroundWindow() == other, "background app lost focus")

    with editor(test, project, "disable-in-background", True, 120, True) as (main, pair, folder):
        before = log(folder)
        with cover(guard, (12, 12, 132, 108), True) as other:
            wait(guard, lambda: pair()[1] is None and log(folder).count(ENDED) > before.count(ENDED),
                 "background output shutdown")
            require(U.GetForegroundWindow() == other, "unexpected foreground app")
            focus(guard, main)
            wait(guard, lambda: pair()[1] and log(folder).count(SENT) > before.count(SENT),
                 "output resume")
        frame_sample(guard, pair, rect, evidence / "resumed.png")
        report["stopped_and_resumed"] = True


def run(args, guard, root, evidence, report):
    screens = layout(args.dry_run)
    test = args, guard, screens, root, evidence
    report["screens"] = [{k: v for k, v in d.items() if k not in ("name", "key")} for d in screens]
    report["rates"] = []
    sizes = [(320, 180, 120), (640, 360, 60)] if args.dry_run else [(1920, 1080, 120), (3840, 2160, 60)]
    for w, h, fps in sizes:
        project = make(args.exe, root / str(w), w, h, fps, run=guard.maker)
        row = dict(size=[w, h], fps=fps)
        report["rates"].append(row)
        row["off"] = off = benchmark(test, project, w, h, fps, False)
        row["on"] = on = benchmark(test, project, w, h, fps, True)
        row["change_percent"] = 100 * (on["main_fps"] / off["main_fps"] - 1)
        if guard.live:
            row["passes"] = (min(off["main_fps"], on["main_fps"]) >= fps * 0.99
                             and abs(row["change_percent"]) <= 1 and on.get("mixed", False)
                             and not off["observer_error"] and off["observed_from_start"]
                             and 0 < (on["video_frames"] or 0) <= on["seconds"] * 61)
        print(row, flush=True)
    pattern = make(args.exe, root / "pattern", 640, 360, 30, white=True, run=guard.maker)
    if args.dry_run:
        # The half-window can cover the entire viewer at a small desktop resolution.
        with editor(test, pattern, "editor-patch", False, 120) as (main, _, _):
            report["ci_white"] = viewer_patch(guard, main, screens[0], evidence)
    behavior(test, pattern, report)
    guard.check()
    require(layout(args.dry_run) == screens, "display configuration changed")
    report["displays_unchanged"] = True
    if guard.live:
        idle(args.exe)
        require(all(r["passes"] for r in report["rates"]), "review frame rates or DXGI data")
        require("hdr_white" in report and min(report["sdr_rgb"]) >= 250, "review white measurements")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--dry-run", action="store_true")
    mode.add_argument("--start", help="authorized start in UTC, YYYY-MM-DDTHH:MMZ")
    parser.add_argument("--ops-clear", action="store_true", help="operator has confirmed the desktop is free")
    args = parser.parse_args()
    args.exe, args.out = args.exe.resolve(strict=True), args.out.resolve()
    require(not args.out.exists(), "choose a new destination")
    if args.dry_run:
        require(os.getenv("GITHUB_ACTIONS") == "true" and os.getenv("RUNNER_OS") == "Windows"
                and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted", "hosted Windows rehearsal only")
        args.out.mkdir()
    else:
        area = Path(r"D:\AITEMP").resolve(strict=True)
        require(args.out.parent.is_dir() and args.out.parent.parent == area and args.out.suffix == ".zip"
                and args.exe.is_relative_to(args.out.parent), "use a dedicated temporary test directory")
    guard = Guard(args)
    report = dict(dry_run=args.dry_run, status="incomplete")
    try:
        with tempfile.TemporaryDirectory(prefix="tx-", dir=args.out.parent) as temp:
            root = Path(temp)
            evidence = args.out if args.dry_run else root / "evidence"
            evidence.mkdir(exist_ok=True)
            try:
                run(args, guard, root, evidence, report)
                report["status"] = "rehearsed" if args.dry_run else "measured"
            except Exception as exc:
                report["error"] = guard.error or str(exc)
                raise
            finally:
                report["no_child"] = guard.proc is None
                (evidence / "results.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
                if not args.dry_run:
                    with zipfile.ZipFile(args.out, "x", zipfile.ZIP_DEFLATED) as archive:
                        for path in evidence.iterdir():
                            archive.write(path, path.name)
    finally:
        guard.close()
        print(report, flush=True)


if __name__ == "__main__":
    main()
