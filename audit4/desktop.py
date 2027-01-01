"""Verify the publicly signed catalog in a disposable, guarded desktop on GitHub runners."""
import json, os, re, subprocess as sp, sys, tempfile, time
from pathlib import Path
from check_catalog import WIN, PACK, FP, MOTION, check, installed, release, root_env

OUT = Path("proof/current").resolve()
assert os.getenv("RUNNER_ENVIRONMENT") == "github-hosted" and os.getenv("GITHUB_ACTIONS")=="true"
assert sys.platform in ("win32","darwin") and __debug__
if WIN:
    import ctypes as C
    from ctypes import wintypes as W
    from PIL import ImageGrab
    sys.path.insert(0,str(Path("tools/windows").resolve()))
    from bae_window import Bae, U
    from plugin_market import Market
else:
    import mac_guard
    assert os.environ.get("PL_OWNER")

def wait(get,what,seconds=25):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        assert proc.poll() is None, ("BAE exited",proc.returncode)
        value=get()
        if value:
            return value
        time.sleep(.45)
    raise RuntimeError("Not observed: "+what)

def mt(*args):
    return sp.check_output(["./mt",*map(str,args)],env=dict(PATH=os.environ["PATH"],MT_PID=str(proc.pid)),
                           text=True,timeout=18).strip()

def nodes():
    if WIN:
        return [(s.strip(),(l+r)//2,(t+b)//2) for s,l,t,r,b in panel.panels.read()
                if s and l<r and t<b and 0<(l+r)//2<U.GetSystemMetrics(0) and 0<(t+b)//2<U.GetSystemMetrics(1)]
    return [(s.strip(),x+w/2,y+h/2) for role,t,d,v,x,y,w,h,enabled in json.loads(mt("ax",proc.pid))
            if w>0 and h>0 and enabled!="0" for s in (t,d,v) if s]

def see(pattern, timeout=25):
    return wait(lambda:next(((x,y) for s,x,y in nodes() if re.fullmatch(pattern,s,re.I)),None),pattern,timeout)

def click(pattern):
    x,y=see(pattern)
    if WIN:
        pid=W.DWORD()
        U.GetWindowThreadProcessId(U.WindowFromPoint(W.POINT(x,y)),C.byref(pid))
        assert pid.value==proc.pid,("covered",x,y)
        panel.hand.click((x,y))
    else:
        mt("click",x,y)
    print("Clicked",pattern,x,y,flush=True)
    time.sleep(.9)

def shot(name):
    time.sleep(.5)
    file=OUT/(name+".png")
    if WIN:
        ImageGrab.grab().save(file)
    else:
        sp.run(["screencapture","-x",file],check=True)
    (OUT/(name+".json")).write_text(json.dumps(nodes(),ensure_ascii=False),encoding="utf-8")

def walk(exe, home):
    global proc, panel
    assert "0.2.18 " in check(exe,home,OUT)["host"]
    config=home/"config/preferences.json"
    config.parent.mkdir(parents=True,exist_ok=True)
    data={"startup_repair.enable_home_screen":False,"appearance.language":"en","updates.check_automatically":False,
          "appearance.skin":"adobe","appearance.motion_skin":"follow","appearance.show_tool_tips":False}
    config.write_text(json.dumps(dict(kind="bae-preferences",version=1,data=data)),encoding="utf-8")
    def prefs():
        return json.loads(config.read_bytes())["data"]
    if WIN:
        os.environ["BAE_LANG"]="en"
        app=Bae(str(exe),str(OUT),home=str(home))
        proc=app.process
    else:
        proc=sp.Popen([exe,"--log","info"],env=root_env(home),stdout=open(OUT/"bae.txt","wb"),stderr=sp.STDOUT)
    try:
        if WIN:
            app.prepared(10)
            app.front()
            panel=Market(app,str(OUT/"notes.png"))
            panel.open_market()
        else:
            wait(lambda:any(a["at"][2]>500 for a in json.loads(mt("windows",proc.pid))),"main window",60)
            mt("front",proc.pid)
            time.sleep(3)
            got=sp.check_output(["./mbar",str(proc.pid),"Window","Plug-in Market"],
                                env=dict(PATH=os.environ["PATH"],BAE_WALK_EXE=str(exe)),text=True,timeout=20)
            assert got.startswith("ok 0"),got
        see("All Plug-ins")
        click("For After Effects")
        see("Visit Website XFXConsole")
        see("Visit Website YZ Depth pro2")
        assert not any(re.match("Install (XFXConsole|YZ Depth pro2)",r[0]) for r in nodes())
        shot("01-websites")
        click("Interface")
        see("Install Agent Companions")
        shot("02-companions")
        click("Agent Companions")
        see("Back")
        click("Install Agent Companions")
        see("Wear It Agent Companions",50)
        actors=installed(home)
        record=home/"plugins"/PACK/"installed.json"
        assert json.loads(record.read_bytes())["fingerprint"]==FP
        shot("03-installed")
        assert prefs().get("appearance.motion_skin","follow")=="follow"
        click("Wear It Agent Companions")
        wait(lambda:prefs().get("appearance.motion_skin")==MOTION,"response motion selected")
        assert prefs().get("appearance.skin","adobe")=="adobe"
        shot("04-wearing")
        if not any(s=="Back" for s,_,_ in nodes()):
            if WIN: panel.open_market()
            else:
                sp.run(["./mbar",str(proc.pid),"Window","Plug-in Market"],check=True,
                       env=dict(PATH=os.environ["PATH"],BAE_WALK_EXE=str(exe)),timeout=20)
            if not any(s=="Back" for s,_,_ in nodes()):
                click("Interface")
                click("Agent Companions")
        click(r"Remove(?:\.\.\.|…) Agent Companions")
        click(r"Remove Agent Companions\?")
        see("Install Agent Companions")
        wait(lambda:not record.exists() and not (record.parent/"1.0.0/bae-plugin.toml").exists(),"pack removed")
        shot("05-removed")
        result=dict(actors=actors,selected=MOTION,theme="adobe",removed=True,websites=2)
        (OUT/"result.json").write_text(json.dumps(result,indent=2))
        print(result)
    except Exception:
        try: shot("failure")
        except Exception: pass
        raise
    finally:
        if proc.poll() is None:
            if WIN:
                for window in panel.floating() if "panel" in globals() else []:
                    U.PostMessageW(window,0x10,0,0)
                time.sleep(.5)
                U.PostMessageW(app.window,0x10,0,0)
            else:
                mt("terminate",proc.pid)
            assert proc.wait(35)==0

with tempfile.TemporaryDirectory() as work, release(18,work) as exe:
    home=Path(work)/"home"
    home.mkdir()
    if WIN:
        walk(exe,home)
    else:
        with mac_guard.ours():
            walk(exe,home)
