"""Time the first presented main frame in two verified release packages on one CI desktop."""
from datetime import datetime
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess as sp
import sys
import tempfile
import time
from seal_package import earlier, unpack, OLD, MAC

ANSI = re.compile(r"\x1b\[[\d;]*m")
EVENT = re.compile(r"^(\S+?Z)\s+(DEBUG|INFO|WARN)\s+(.+)$", re.M)
LIMIT_NS = 3_000_000


def event_times(content, start, version):
    """Use the embedded time, independent of how often the log is flushed or read."""
    values = {}
    for stamp, level, msg in EVENT.findall(ANSI.sub("", content)):
        if msg.startswith("bae_shell::startup: BAE "):
            if not msg.startswith("bae_shell::startup: BAE " + version + " "):
                raise ValueError(f"Unexpected version {msg}")
            key = "log"
        elif msg.startswith("bae_plugin::module: plugins loaded"):
            key = "plugins"
        elif "UI fonts:" in msg:
            key = "fonts"
        elif "GPU device created" in msg:
            key = "gpu"
        elif level == "DEBUG" and msg.startswith("bae_frame: ms="):
            key = "first"
        else:
            continue
        wall = int(round(datetime.fromisoformat(stamp).timestamp() * 1_000_000_000))
        if wall < start:
            continue
        values.setdefault(key, wall - start)
        if key == "first" and "log" in values:
            stats = {k:float(v) for k,v in re.findall(r"\b(ms|waited|ui|draw|age)=([\d.]+)",msg)}
            return {"ns":values, "frame_ms":stats, "first_utc":stamp}
    return None


def close(process):
    if process.poll() is not None:
        raise RuntimeError(f"Program exited early ({process.returncode})")
    if MAC:
        sp.run(["osascript", "-l", "JavaScript", "-e",
                "ObjC.import('AppKit'); $.NSRunningApplication.runningApplicationWithProcessIdentifier("
                + str(process.pid)+").terminate"],check=True,timeout=10)
    else:
        from ctypes import wintypes as W
        user = ctypes.windll.user32
        user.PostMessageW.argtypes = [W.HWND,W.UINT,W.WPARAM,W.LPARAM]
        user.GetWindowThreadProcessId.argtypes = [W.HWND,ctypes.POINTER(W.DWORD)]
        user.IsWindowVisible.argtypes = [W.HWND]
        user.GetWindowRect.argtypes = [W.HWND,ctypes.POINTER(W.RECT)]
        handles = []
        @ctypes.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
        def each(hwnd, _):
            pid = W.DWORD()
            user.GetWindowThreadProcessId(hwnd,ctypes.byref(pid))
            if pid.value == process.pid and user.IsWindowVisible(hwnd):
                rect = W.RECT()
                if user.GetWindowRect(hwnd,ctypes.byref(rect)) and rect.right-rect.left > 500:
                    handles.append(hwnd)
            return True
        user.EnumWindows(each,0)
        if not handles or not user.PostMessageW(handles[0],0x0010,0,0):
            raise RuntimeError("Unable to close the measured main window")
    if process.wait(timeout=30):
        raise RuntimeError("Unclean exit")


def launch(program, version, home, report):
    (home / "user/Documents").mkdir(parents=True,exist_ok=True)
    env = dict(os.environ, HOME=str(home/"user"), BAE_HOME=str(home), NO_COLOR="1")
    path=home/"console.txt"
    with path.open("wb") as stream:
        cmd=[str(program),"--log","info,bae_frame=debug"]
        contents=""
        started=time.time_ns()
        process=sp.Popen(cmd, stdout=stream, stderr=sp.STDOUT, env=env)
        try:
            end=time.monotonic()+90
            while time.monotonic()<end:
                logs=[path,*(home/"logs").glob(f"*-{process.pid}.log")]
                contents="\n".join(f.read_text(encoding="utf-8",errors="replace") for f in logs)
                sample=event_times(contents, started, version)
                if sample is not None:
                    # Quit after presentation. No new process starts until this one fully exits.
                    time.sleep(.8)
                    close(process)
                    sample.update(start_ns=started, pid=process.pid, version=version)
                    return sample
                if process.poll() is not None:
                    break
                time.sleep(.10)
            raise RuntimeError(f"Missing first frame for {version} ({process.poll()})")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=15)
            report.write_text(ANSI.sub("",contents),encoding="utf-8")


def summary(rows):
    assert [r["version"] for r in rows]==["0.2.14","0.2.13"]*10
    medians={}
    for v in ("0.2.13","0.2.14"):
        group=[r["ns"] for r in rows if r["version"]==v]
        medians[v]={stage:median(r[stage] for r in group) for stage in set.intersection(*(set(r) for r in group))}
    delta=medians["0.2.14"]["first"]-medians["0.2.13"]["first"]
    return dict(median_ns=medians,delta_ns=delta,within_3ms=delta<=LIMIT_NS)


def main():
    if os.getenv("GITHUB_ACTIONS")!="true" or sys.platform not in ("darwin","win32"):
        raise SystemExit("Use only the disposable package-check desktop")
    package, out=[Path(p).resolve() for p in sys.argv[1:]]
    out.mkdir(parents=True,exist_ok=False)
    archive,=package.rglob("BAE-0.2.14-"+OLD[0])
    rows=[]
    info=dict(system=platform.platform(),cpu=platform.machine(),commit=os.environ["BAE_BUILD_SHA"],
              archive_sha256=hashlib.sha256(archive.read_bytes()).hexdigest(),prior_sha256=OLD[1],samples=rows)
    with tempfile.TemporaryDirectory(prefix="bae-first-frame-") as tmp:
        root=Path(tmp)
        programs={"0.2.13":earlier(root),"0.2.14":unpack(archive,root/"current")}
        for turn in range(1,11):
            for version,exe in reversed(programs.items()):
                sample=launch(exe,version,root/("home-"+version),out/f"{version}-{turn:02d}.log")
                rows.append(sample)
                print(version,turn,"first frame %.3f ms" % (sample["ns"]["first"]/1e6),flush=True)
                (out/"times.json").write_text(json.dumps(info,indent=2)+"\n")
    info.update(summary(rows))
    (out/"times.json").write_text(json.dumps(info,indent=2)+"\n")
    for v,stages in info["median_ns"].items():
        print(f"{v} median {stages['first']/1e6:.3f} ms")
    print("RESULT", "ok" if info["within_3ms"] else "NEEDS REVIEW",
          "change %+.3f ms, allowance +3.000 ms" % (info["delta_ns"]/1e6),flush=True)


if __name__=="__main__":
    main()
