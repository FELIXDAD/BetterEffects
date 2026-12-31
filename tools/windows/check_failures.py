"""Three clean exits and starts in a single test profile. Only interact with BAE's own UI."""
import os, re, sys, threading, time
from pathlib import Path
import psutil
from bae_window import Bae
from use_mouse import Mouse, U, press

root=Path("starts").resolve()
samples=Path("samples").resolve()
os.environ.update(BAE_AEX_PLUGIN_PATH=str(samples), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_LANG="en")
prefs={"startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True, "previews.cache_frames_when_idle":False}
names=["Mint", "Maple", "Mango"]
exe=str(Path(sys.argv[1]).resolve())
old=sys.argv[2]=="old"

def start(number,home):
    out=root/str(number)
    out.mkdir(parents=True)
    start=time.perf_counter()
    events=[]
    def note(*text):
        line=f"{time.perf_counter()-start:.3f} "+" ".join(map(str,text))
        events.append(line)
        print(number,line,flush=True)
    def log():
        f=out/"bae.txt"
        return f.read_text(encoding="utf-8",errors="replace") if f.exists() else ""
    stop=threading.Event()
    scanned=threading.Event()
    children=set()
    def observe():
        known=set(psutil.pids())
        while not stop.wait(.012):
            if not scanned.is_set() and "AE plug-ins:" in log():
                note("scan complete")
                scanned.set()
            current=set(psutil.pids())
            for pid in current-known:
                try:
                    p=psutil.Process(pid)
                    if p.name().lower()=="bae-aex-runner.exe":
                        children.add(pid)
                        note("runner",pid)
                except psutil.Error:
                    pass
            known=current
    watcher=threading.Thread(target=observe,daemon=True)
    watcher.start()
    b=Bae(exe,str(out),None if home else prefs,home=home)
    try:
        note("main window")
        b.front()
        d=Mouse(b,str(out/"unused.png"))
        def visible():
            return [x[0] for x in d.panels.read() if re.search(r"Show Why|plug-ins? could not|Mint|Maple|Mango|Disable All|Enable All|^OK$|^Done$",x[0],re.I)]
        seen=[]
        end=time.perf_counter()+80
        while time.perf_counter()<end:
            now=visible()
            if now!=seen:
                note("visible",now)
                seen=now
            if scanned.is_set():
                if not any("Show Why" in x for x in now):
                    end=min(end,time.perf_counter()+6)
                elif any("3 plug-ins" in x for x in now) or number==3:
                    break
                else:
                    end=min(end,time.perf_counter()+2)
            time.sleep(.10)
        note("sample failures in log",sum(f"{name}.aex" in log() for name in names),"runner count",len(children))
        b.shot("start")
        assert scanned.is_set(),log()[-900:]
        assert not b.dialog(), "unexpected native dialog"
        link=d.rects("^Show Why$")
        if link:
            d.hand.click(d.middle("^Show Why$"))
            time.sleep(1.6)
            note("after click",visible())
            b.shot("why")
            assert U.GetForegroundWindow()==b.window
            if old:
                press("Esc")
            else:
                d.hand.click(d.middle("^Disable All$"))
                time.sleep(.5)
                b.shot("disabled")
                d.hand.click(d.middle("^(OK|Done|Close)$"))
            time.sleep(.8)
            note("after closing",visible())
        if not old:
            assert bool(link)==(number!=2)
            if number==2:
                assert not children
        b.front()
        press("Alt+F4")
        b.process.wait(timeout=45)
        note("closed normally",b.process.returncode)
        return b.home
    except BaseException:
        b.shot("failure")
        raise
    finally:
        if b.process.poll() is None:
            b.process.kill()
            b.process.wait()
        stop.set()
        watcher.join(2)
        b.log.close()
        (out/"summary.txt").write_text("\n".join(events),encoding="utf-8")
home=None
for n in (1,2,3):
    if n==3 and not old:
        (samples/"Mint.aex").touch()
    home=start(n,home)
