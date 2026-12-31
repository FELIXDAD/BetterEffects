"""Three clean exits and starts in a single test profile. Only interact with BAE's own UI."""
import json, os, re, sys, threading, time
from pathlib import Path
import psutil
from change_scale import scale
from bae_window import until
from bae_window import Bae
from use_mouse import Mouse, U, press

mode=sys.argv[2]
zh=mode=="zh"
ignore=mode=="ignore"
root=Path("starts").resolve()
why="查看原因" if zh else "Show Why"
disable="全部禁用" if zh else "Disable All"
enable="全部启用" if zh else "Enable All"
ok="确定" if zh else "OK"
samples=Path("samples").resolve()
os.environ.update(BAE_AEX_PLUGIN_PATH=str(samples), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_LANG="zh" if zh else "en")
prefs={"startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True, "previews.cache_frames_when_idle":False}
names=["Mint", "Maple", "Mango"]
exe=str(Path(sys.argv[1]).resolve())
old=sys.argv[2]=="old"

def start(number,home):
    out=root/(mode+str(number))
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
        note("main window",b.scale())
        if not ignore: assert abs(b.scale()-1.25)<.01
        b.front()
        d=Mouse(b,str(out/"unused.png"))
        def visible():
            return [x[0] for x in d.panels.read() if re.search(r"查看原因|启动不了|全部禁用|全部启用|Show Why|plug-ins? could not|Mint|Maple|Mango|Disable All|Enable All|^OK$|^Done$",x[0],re.I)]
        seen=[]
        end=time.perf_counter()+80
        while time.perf_counter()<end:
            now=visible()
            if now!=seen:
                note("visible",now)
                seen=now
            if scanned.is_set():
                if not any(why in x for x in now):
                    end=min(end,time.perf_counter()+6)
                elif any("3" in x for x in now) or number==3:
                    break
                else:
                    end=min(end,time.perf_counter()+2)
            time.sleep(.10)
        note("sample failures in log",sum(f"{name}.aex" in log() for name in names),"runner count",len(children))
        b.shot("start")
        assert scanned.is_set(),log()[-900:]
        assert not b.dialog(), "unexpected native dialog"
        link=d.rects("^"+why+"$")
        store=Path(b.home)/"config/plug-in-startup.json"
        def saved():
            return json.loads(store.read_text(encoding="utf-8"))["data"]
        def click(text):
            d.hand.click(d.middle("^"+text+"$"))
            time.sleep(.45)
        def search_count():
            return log().count("searched the folders again")
        def open_from_prefs():
            press("Ctrl+Alt+;")
            click("Plug-in & Script Folders")
            time.sleep(1)
            b.shot("folders")
            assert d.rects("You disabled it")
            click("Plug-in Startup.*")
            time.sleep(.7)
        assert bool(link)==(number==1 if ignore else number!=2),(mode,number,visible())
        assert len(saved())==3
        if not ignore:
            attempted=[name for name in names if name in log() and any(name in ln and "AE plug-in not loaded:" in ln for ln in log().splitlines())]
            note("attempted",attempted)
            assert attempted == {1:names,2:[],3:["Mint"]}[number],attempted
            if number==2:
                assert not children
            if link:
                click(why)
                assert until(lambda:d.rects("^"+disable+"$"),12,"choices")
                b.shot("why")
                note("list",visible())
                assert all(any(name in label for label in visible()) for name in names)
                assert U.GetForegroundWindow()==b.window
                if number == 1:
                    click(disable)
                    click(enable)
                click(disable)
                b.shot("disabled")
                click(ok)
                assert until(search_count,45,"changed choices rescan")
                assert not any(row["enabled"] for row in saved())
                if number==3:
                    open_from_prefs()
                    click("Mint\.aex")
                    b.shot("one-enabled")
                    press("Enter")
                    assert until(lambda:search_count()==2,45,"immediate retry")
                    assert sum(row["enabled"] for row in saved())==1
                    time.sleep(.8)
                    b.shot("retried")
                    press("Esc")
                    time.sleep(.7)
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
original=scale()
try:
    if not ignore:
        scale(125)
        time.sleep(3)
    print("scale",scale(),flush=True)
    for n in ((1,) if zh else (1,2,3)):
        if n==3 and not ignore:
            (samples/"Mint.aex").touch()
        home=start(n,home)
finally:
    if not ignore:
        scale(original)
        time.sleep(2)
