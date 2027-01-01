#!/usr/bin/env python3
"""Exercise the actual X11 window via XTest. No synthetic app events."""
from pathlib import Path
import json, os, re, subprocess as sp, sys, time, traceback
from time import sleep, monotonic
out=Path("results").resolve()
out.mkdir(exist_ok=True)
root=Path(os.environ["RUNNER_TEMP"])
labels=root/"painted.json"
exe=Path("target/debug/bae").resolve()
home=Path(os.environ["BAE_HOME"])
samples=root/"examples"
log=out/"checks.txt"
problems=[]
approvals={}
def write(*what):
    text=" ".join(map(str,what))
    print(text,flush=True)
    with log.open("a") as f: print(text,file=f)
def require(cond,msg):
    if not cond: raise AssertionError(msg)

def cli(*args):
    r=sp.run([exe,"plugin",*args,"--json"],capture_output=True,timeout=60,text=True)
    try: resp=json.loads(r.stdout)
    except Exception: raise RuntimeError(f"plugin {args[0]}: {r.returncode} {r.stdout[-350:]} {r.stderr[-350:]}")
    if r.returncode==3 and args[0]=="install" and resp["status"]=="approval_required":
        write("Approval requested:",Path(args[1]).name,[g.get("key","?") if isinstance(g,dict) else str(g) for g in resp["asks"]])
        require(len(args)==2,"repeated approval")
        approvals[Path(args[1]).name]=[g.get("key","?") if isinstance(g,dict) else str(g) for g in resp["asks"]]
        return cli(*args,"--approve",resp["approval"])
    require(r.returncode==0,f"{args[0]}: {r.returncode} {str(resp)[:500]}")
    return resp
def install(p):
    item=cli("install",str(p.resolve()))
    require(item["status"]=="installed",f"install {p}: {item['status']}")
    write("Installed",p.name,item["id"],item["version"])
    return item["id"]

def x(*a):
    return sp.check_output(["xdotool",*map(str,a)],text=True,timeout=10).strip()
def rows():
    return json.loads(labels.read_text()) if labels.exists() else []
def norm(s):return re.sub(r"\s+"," ",s.replace("…","...").strip())
def match(pattern,where=lambda r:True):
    return [r for r in rows() if re.search(pattern,norm(r[-1]),re.I) and where(r)]
def until(func,message,seconds=7):
    end=monotonic()+seconds
    while monotonic()<end:
        found=func()
        if found:return found
        sleep(.2)
    raise RuntimeError("Not found: "+message)
def find(pattern,where=lambda r:True,seconds=7):
    return until(lambda:match(pattern,where),pattern,seconds)[-1]
def centre(r):return round((r[0]+r[2])/2),round((r[1]+r[3])/2)
def mouse(r,action="click",off=0):
    a,b=centre(r)
    x("mousemove",a+off,b)
    sleep(.44)
    if action=="click":
        x("mousedown",1,"sleep",.15,"mouseup",1)
        sleep(.8)
    else:sleep(.7)
def hit(pattern,where=lambda r:True,action="click",off=0,seconds=7):
    r=find(pattern,where,seconds)
    write(action,centre(r),norm(r[-1])[:86])
    mouse(r,action,off)
    return r
def key(combo):
    x("key","--clearmodifiers","--delay",120,combo)
    sleep(.85)
def snap(name):
    sleep(1.05)
    sp.run(["import","-window","root",out/(name+".png")],check=True,timeout=15)
    (out/(name+".json")).write_text(json.dumps(rows(),ensure_ascii=False,indent=1))
def top(name):
    return hit("^"+name+"$",where=lambda r:r[1]<29)
def pref():
    key("ctrl+alt+semicolon")
    until(lambda:match("^Cancel$") and match("^OK$"),"Preferences",9)
def close_menu():
    key("Escape")
    key("Escape")
def open_project(lang="en"):
    labels.unlink(missing_ok=True)
    proc=sp.Popen([exe,project],env={**os.environ,"BAE_OBSERVE_LABELS":str(labels),"BAE_LANG":lang},stdout=(out/("start-"+lang+".log")).open("a"),stderr=sp.STDOUT)
    def get():
        if proc.poll() is not None: raise RuntimeError(f"App stopped ({proc.returncode})")
        try:return x("search","--onlyvisible","--name","BAE|LinuxDemo") or None
        except sp.CalledProcessError:return None
    wid=until(get,"window",55).splitlines()[0]
    x("windowsize",wid,1680,1050,"windowmove",wid,0,0,"windowfocus",wid)
    until(rows,"painted UI",40)
    sleep(6)
    return proc
def finish(proc):
    close_menu()
    key("ctrl+q")
    try:proc.wait(16)
    except sp.TimeoutExpired:
        snap("close-blocked")
        proc.terminate()
        proc.wait(10)
        raise
    require(proc.returncode==0,f"exit {proc.returncode}")
    write("Exit",proc.returncode)
def pen():
    pref()
    snap("02-preferences")
    hit("^Previews$",lambda r:r[0]<850 and r[1]>40)
    snap("03-previews")
    choices=r"^BAE.s Pen$|^B-Spline Pen$"
    if not match(choices):
        x("mousemove",1050,689,"click","--repeat",7,"--delay",120,5)
        sleep(1)
        snap("03a-scrolled")
    hit(choices)
    snap("04-pen-list")
    hit("^B-Spline Pen$")
    find("^B-Spline Pen$")
    hit("^OK$")
    sleep(.7)
    pref()
    if not match("^B-Spline Pen$"):
        hit("^Previews$",lambda r:r[0]<850 and r[1]>40)
    find("^B-Spline Pen$")
    snap("05-pen-selected")
    hit("^Cancel$")
def team():
    top("File")
    snap("06-file")
    hit("^Collaborate",action="hover")
    snap("07-collaborate")
    hit("^Teams")
    snap("08-teams")
    hit("^Paste Invitation")
    find("Link sharing is not available on Linux")
    snap("09-team-prompt")
    key("Escape")
    require(not match("Link sharing is not available on Linux"),"Esc ignored")
def floater(file,pat):
    def lookup():
        path=root/file
        if not path.exists():return None
        return [r for r in json.loads(path.read_text()) if re.search(pat,norm(r[-1]),re.I)]
    choices=until(lookup,file+" "+pat)
    write(file,pat,centre(choices[0]))
    return choices[0]
def market():
    top("Window")
    snap("10-window")
    hit("^Plug.in Market")
    sleep(2)
    snap("11-market")
    mouse(floater("market.json","^Installed$"))
    sleep(2)
    snap("12-installed")
    floater("market.json","^B-Spline Pen$")
    floater("market.json","^Align positions$")
    mouse(floater("market.json",r"^Remove\.\.\.$"))
    snap("12a-confirm")
    floater("market.json","^Remove$")
    mouse(floater("market.json","^Keep$"))
    snap("12b-kept")
    floater("market.json","^Align positions$")
    require(not any(norm(r[-1])=="Keep" for r in json.loads((root/"market.json").read_text())),"not dismissed")
def panel():
    top("Window")
    hit("^Extensions",action="hover")
    snap("13-extensions")
    hit("^Align positions")
    sleep(2)
    snap("14-panel-prompt")
    floater("extension.json","Extension panels are not yet supported on Linux")
def skin():
    pref()
    hit("^Appearance$",lambda r:r[0]<850 and r[1]>40)
    find("^Response Motion$")
    snap("15-skin-motion")
    hit("^Cancel$")
def act(name,f):
    try:
        f()
        write("PASS",name)
    except Exception:
        problems.append(name)
        write("FAIL",name,traceback.format_exc()[-580:])
        snap(name+"-failed")
        try: close_menu()
        except Exception: pass

project=root/"LinuxDemo.bae"
def make_project():
    sys.path.insert(0,str(Path("tools/linux").resolve()))
    from roundtrip import script
    script(str(exe),project,"""
var c = app.project.items.addComp("Linux",640,360,1,3,24);
c.layers.addSolid([0.03,0.13,0.23],"Background",640,360,1);
var l = c.layers.addShape();
var g = l.property("Contents").addProperty("ADBE Vector Group").property("Contents");
g.addProperty("ADBE Vector Shape - Ellipse").property("Size").setValue([162,162]);
g.addProperty("ADBE Vector Graphic - Fill").property("Color").setValue([0.1,0.8,0.6]);
var pos=l.property("Transform").property("Position");
pos.setValueAtTime(0,[180,180]);pos.setValueAtTime(1,[460,180]);
c.openInViewer();app.project.save(new File(%s));"saved project";
"""%json.dumps(str(project)))
    write("Created",project.name,project.stat().st_size)
def main():
    make_project()
    folders=[Path("plugins/examples/bspline"),Path("plugins/examples/panel-align")]+sorted(p.parent for p in samples.glob("*/bae-plugin.toml"))
    ids={}
    for folder in folders:
        try:ids[folder.name]=install(folder)
        except Exception:
            problems.append("install "+folder.name)
            write("FAIL",folder.name,traceback.format_exc()[-550:])
    require(len(ids)==len(folders) and len(ids)>=23, 'missing samples')
    (out/"installed.json").write_text(json.dumps(ids,indent=2))
    (out/"approvals.json").write_text(json.dumps(approvals,indent=2))
    if "project:write" not in approvals.get("bspline",[]):problems.append("no Pen approval")
    proc=open_project()
    snap("01-project")
    act("pen",pen)
    act("exit",lambda:finish(proc))
    if proc.poll() is None:proc.kill();proc.wait()
    for p in home.rglob("*"):
        if p.is_file() and p.stat().st_size<4_000_000 and "plugins" not in p.parts:
            if b"org.bae.bspline" in p.read_bytes():
                write("B-Spline id recorded",p.name)
    # Verify a restarted instance, then clean only these sample installations.
    proc=open_project()
    snap("16-reopened")
    def persisted():
        pref()
        snap("16a-reopened-prefs")
        for _ in range(2):
            if match("^Pen Tool:$"):break
            hit("^Previews$",lambda r:r[0]<850 and r[1]>40)
            sleep(1)
        find("^Pen Tool:$")
        snap("16b-reopened-previews")
        find("^B-Spline Pen$")
        snap("17-reopened-pen")
        hit("^Cancel$")
    act("persisted",persisted)
    act("team",team)
    act("skin",skin)
    act("market",market)
    act("panel",panel)
    act("second-exit",lambda:finish(proc))
    if proc.poll() is None:proc.kill();proc.wait()
    for name,ident in ids.items():
        try:
            r=cli("remove",ident)
            write("Removed",name,r.get("status"))
        except Exception:
            problems.append("remove "+name)
            write("FAIL",name,traceback.format_exc()[-550:])
    write("Installed",len(ids),"sample packages. Issues:",problems)
    if problems:sys.exit(1)
main()
