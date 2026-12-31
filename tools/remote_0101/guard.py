"""Private, per-session test utilities. Use only owned subprocess handles."""
from datetime import datetime, timezone
from pathlib import Path
import ctypes
import json
import os
import shutil
import subprocess
import sys
import threading
import time


def stamp():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def log(event, **details):
    print(json.dumps(dict(utc=stamp(), event=event, **details), separators=(",", ":")), flush=True)


def isolated(base):
    base = base.resolve()
    base.mkdir(parents=True, exist_ok=True, mode=0o700)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("BAE_", "ADOBE_", "RUST_"))}
    for key in ("HOME", "BAE_HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "TEMP", "TMP", "TMPDIR"):
        env[key] = str(base)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def only_ours(p):
    if p is not None and p.poll() is None:
        p.terminate()
        try:
            p.wait(8)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait(5)


def process_bytes(pid):
    if os.name == "nt":
        from ctypes import wintypes as w
        class Memory(ctypes.Structure):
            _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [
                (x, ctypes.c_size_t) for x in "peak rss poolmax pool npmax np commit maxcommit private".split()]
        api = ctypes.windll.kernel32
        api.OpenProcess.restype = w.HANDLE
        handle = api.OpenProcess(0x410, False, pid)
        if not handle:
            raise OSError("process unavailable")
        try:
            m = Memory()
            m.size = ctypes.sizeof(m)
            if not ctypes.windll.psapi.GetProcessMemoryInfo(w.HANDLE(handle), ctypes.byref(m), m.size):
                raise OSError("memory query failed")
            return max(m.rss, m.private, m.peak)
        finally:
            api.CloseHandle(w.HANDLE(handle))
    if sys.platform == "linux":
        fields = Path("/proc/%d/status" % pid).read_text().splitlines()
        return int(next(x for x in fields if x.startswith("VmHWM:")).split()[1]) * 1024
    return int(subprocess.check_output(["/bin/ps", "-o", "rss=", "-p", str(pid)],
                                       stderr=subprocess.DEVNULL).strip()) * 1024


def available_commit():
    from ctypes import wintypes as w
    class Perf(ctypes.Structure):
        _fields_ = [("cb", w.DWORD)] + [(n, ctypes.c_size_t) for n in
            "used limit peak physical available cache kernel paged nonpaged page".split()] + [
            ("extra", w.DWORD * 3)]
    p = Perf()
    p.cb = ctypes.sizeof(p)
    if not ctypes.windll.psapi.GetPerformanceInfo(ctypes.byref(p), p.cb):
        raise OSError("commit query failed")
    return (p.limit - p.used) * p.page


def win_input():
    from ctypes import wintypes as w
    info = (w.DWORD * 2)(8, 0)
    if not ctypes.windll.user32.GetLastInputInfo(ctypes.byref(info)):
        raise OSError("input query failed")
    return info[1]


def preferences():
    if os.name != "nt":
        return ()
    paths = [Path(os.environ["APPDATA"]) / "BAE" / "preferences.json",
             Path(os.environ["LOCALAPPDATA"]) / "BAE" / "Auto-Save"]
    return tuple(p.stat().st_mtime_ns if p.exists() else None for p in paths)


def windows_home():
    # The operator changes into the dedicated project directory before launch.
    base = Path.cwd().resolve()
    if (base.name != "remote-0101" or base.parent.parent != Path("E:/05_Orca")
            or not (base / ".remote-test-root").is_file()):
        raise RuntimeError("wrong Windows test root")
    return base


def preflight(role, root):
    root = root.resolve()
    if role == "us":
        if not root.is_relative_to(Path.home() / ".local/share/bae-remote-0101"):
            raise RuntimeError("outside US work area")
    if os.name == "nt":
        if role != "windows" or not root.is_relative_to(windows_home()):
            raise RuntimeError("outside the reserved work area")
        if available_commit() < 24 * 1024**3:
            raise RuntimeError("insufficient commit at start")
    if sys.platform == "darwin" and role != "us":
        if subprocess.run(["pgrep", "-f", "/bae-leader/tools/memguard( |$)"],
                          stdout=subprocess.DEVNULL).returncode or Path("/private/tmp/bae-locks/MEMORY").exists():
            raise RuntimeError("memory guard unavailable or on hold")
    if shutil.disk_usage(root).free < (6.5 if role == "us" else 9) * 1024**3:
        raise RuntimeError("low disk")


class Watch:
    def __init__(self, p, role, root, big=False):
        self.p = p
        self.root = Path(root)
        self.role = role
        self.cap = 500_000_000 if role == "us" else (9 if big and os.name == "nt" else 6) * 1024**3
        self.peak = 0
        self.failed = None
        self.done = threading.Event()
        self.last = win_input() if os.name == "nt" else None
        self.worker = threading.Thread(target=self.monitor, daemon=True)
        self.worker.start()

    def monitor(self):
        try:
            while not self.done.wait(.3) and self.p.poll() is None:
                if (self.root / "STOP").exists():
                    raise RuntimeError("stop requested")
                if os.name == "nt" and (win_input() != self.last or available_commit() < 10 * 1024**3):
                    raise RuntimeError("user input or low commit")
                used = process_bytes(self.p.pid)
                if self.role == "us":
                    used += process_bytes(os.getpid())
                self.peak = max(used, self.peak)
                if used > self.cap:
                    raise RuntimeError("memory limit")
                if shutil.disk_usage(self.root).free < (6.5 if self.role == "us" else 9) * 1024**3:
                    raise RuntimeError("disk limit")
        except Exception as e:
            if self.done.is_set() or self.p.poll() is not None:
                return
            self.failed = str(e) if isinstance(e, RuntimeError) else "monitor failure"
            log("stop", reason=self.failed, peak=self.peak)
            only_ours(self.p)

    def close(self):
        self.done.set()
        self.worker.join(timeout=3)
        log("resources", peak_bytes=self.peak)
        if self.failed:
            raise RuntimeError(self.failed)
