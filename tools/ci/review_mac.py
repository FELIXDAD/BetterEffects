"""Native input, recording and readback on an isolated macOS Actions desktop only."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time
import traceback

assert sys.platform=="darwin" and os.getenv("GITHUB_ACTIONS")=="true"
sys.path.insert(0,str(Path("tools/windows").resolve()))
from seal_ui import Desktop, apple, mid, wait, check
from PIL import Image

ax=os.environ["SEAL_AX"]
binary=Path(sys.argv[1]).resolve()
out=Path(sys.argv[2]).resolve()
out.mkdir(exist_ok=True,parents=True)

def read(d):
    return json.loads(sp.check_output([ax,"accessory",str(d.app.process.pid)],timeout=14))

def controls(d,name):
    objects=read(d)
    toggles=[r for r in objects if r["role"]=="AXCheckBox" and "Save in subfolder" in r["names"]]
    edits=[r for r in objects if r["role"]=="AXTextField" and (name in r["names"] or "Save in subfolder" in r["names"])]
    if not toggles or not edits:
        return None
    box=toggles[0]
    field=min(edits,key=lambda r:abs(r["bounds"][1]-box["bounds"][3]))
    print("Accessory",box,field,flush=True)
    return box,field

def get_controls(d,name):
    try:
        return wait(lambda:controls(d,name),"subfolder controls",12)
    except TimeoutError:
        print("Visible accessory candidates",str(read(d))[:1900],flush=True)
        raise

def output(d):
    d.open()
    d.js('var c=app.project.items.addComp("Motion",160,96,1,0.1,10);'
         'c.layers.addSolid([1,0,0],"Red",160,96,1);c.openInViewer();1;')
    time.sleep(2)
    d.menu("Composition","Add to Render Queue")
    d.tap(" · Output Module$")
    d.tap(r"^(H\.264|PNG Sequence)$")
    d.tap("^Animated GIF$")
    d.key("Enter")
    wait(lambda:not d.find("^OK$"),"format committed")
    d.shot("queue")
    d.tap(" · Output To$")
    time.sleep(2)
    d.shot("opened")
    box,edit=get_controls(d,"Motion")
    check("Motion" in edit["names"],"default folder "+str(edit))
    if box["value"]==0:
        d.click(mid(box["bounds"]))
        box,edit=get_controls(d,"Motion")
    check(box["value"]==1 and edit["enabled"],"name can be edited")
    d.click(mid(edit["bounds"]))
    # The application menu consumes Command+A in an AppKit accessory.
    apple.ours()
    apple.osa(apple.EVENTS+"for(let i=0;i<6;i++)key(51,0);")
    time.sleep(.5)
    d.app.type_path("Delivery")
    d.shot("on")
    box,edit=get_controls(d,"Delivery")
    check("Delivery" in edit["names"],"new name "+str(edit))
    base=d.out/"OutputParent"
    base.mkdir(exist_ok=True)
    name=[r for r in read(d) if r["role"]=="AXTextField" and "Motion" in r["names"]]
    if name:
        d.click(mid(name[0]["bounds"]))
    d.key("Ctrl+Shift+G")
    time.sleep(2)
    d.app.type_path(str(base))
    d.key("Enter")
    time.sleep(2)
    d.shot("confirm")
    d.key("Enter")
    time.sleep(1.5)
    d.shot("queued")
    buttons=wait(lambda:d.find("^Render$"),"Render command")
    button=max(buttons,key=lambda r:r[0])
    check(button[0]>520,button)
    d.click(mid(button))
    def rendered():
        for f in (base/"Delivery").glob("*.gif"):
            try:
                if not f.read_bytes().endswith(b";"):
                    continue
                with Image.open(f) as im:
                    return f,im.format,im.size,im.n_frames,im.convert("RGB").getpixel((80,48))
            except (OSError,ValueError,EOFError):
                pass
    data=wait(rendered,"new named folder with one GIF",50)
    print("DECODED",data[0].relative_to(base),data[1:],flush=True)
    check(data[1:4]==("GIF",(160,96),1) and data[-1][0]>210 and data[-1][2]<30 and not list(base.glob("*.gif")),data)
    time.sleep(2)
    d.shot("rendered")
    d.click(mid(d.box(r"^Done( \(with Warnings\))?$",-1)),right=True)
    d.shot("context")
    if d.find("^Render Again$"):
        d.tap("^Render Again$")
    else:
        apple.ours()
        # A native contextual menu belongs to the front process, outside its windows.
        result=apple.osa('''tell application "System Events" to tell (first process whose unix id is '''+str(d.app.process.pid)+''')
repeat with m in (every menu)
if exists menu item "Render Again" of m then
click menu item "Render Again" of m
return "chosen"
end if
end repeat
end tell''',"AppleScript")
        if result!="chosen":
            # "Render Again" is the second action from the bottom in NSMenu.
            apple.ours()
            apple.osa(apple.EVENTS+"key(126,0);key(126,0);key(36,0);")
        time.sleep(1)
    # On a 1024x768 desktop the export notice covers the output link.
    d.tap("^Queued$")
    d.key("Backtick")
    time.sleep(1)
    d.shot("queue-after-render")
    link=d.box(" · Output To$")
    print("Link",link,flush=True)
    if mid(link)[1]>630:
        apple.ours()
        apple.osa(apple.EVENTS+"mouse(5,350,525);")
        wait(lambda:not d.find("^Show in Finder$"),"export notice has left the output row",23)
    d.tap(" · Output To$")
    time.sleep(2)
    d.shot("reopened")
    box,edit=get_controls(d,"Delivery")
    check(box["value"]==1 and edit["enabled"] and "Delivery" in edit["names"],(box,edit))
    d.key("Esc")
    time.sleep(.8)
    lines=[line for line in (d.out/"bae.txt").read_text(errors="replace").splitlines() if line.startswith("LOCATION ")]
    print(lines,flush=True)
    check(len(lines)>=2 and "LOCATION OutputParent checked=1 enabled=1 name=Delivery" in lines[-1],lines)
    print("RESULT ok AppKit folder", flush=True)

def zoom(d):
    d.scene('l.selected=true;l.rotation.setValueAtTime(0,0);l.rotation.setValueAtTime(1,90);','Zoom')
    d.tap("“Red” · Duration Bar$")
    apple.ours()
    apple.osa(apple.EVENTS+"key(15,0);")
    time.sleep(1)
    if d.find("“Red” · Rotation$"):
        d.tap("“Red” · Rotation$")
    d.shot("start")
    viewer=max(d.find("^Composition$"),key=lambda r:(r[2]-r[0])*(r[3]-r[1]))
    x,y=mid(viewer)
    ruler=max(d.find("^Time Ruler$"),key=lambda r:r[2]-r[0])
    tx,ty=mid(ruler)
    print("Targets",viewer,ruler,flush=True)
    for mode in ["wheel","trackpad"]:
        apple.ours()
        capture=sp.Popen(["screencapture","-x","-v","-V","20",str(d.out/(mode+".mov"))])
        try:
            time.sleep(.8)
            for place,point in [("viewer",(x,y)),("timeline",(tx,ty+64)),("graph",(tx,ty+64))]:
                if place=="graph":
                    d.click(mid(min(d.find("^Graph Editor$"),key=lambda r:r[2]-r[0])))
                d.shot(mode+"-"+place+"-before")
                start=(d.out/"bae.txt").stat().st_size
                sp.run([ax,"zoom",str(d.app.process.pid),*map(str,point),mode,"viewer" if place=="viewer" else "time"],check=True,timeout=10)
                d.shot(mode+"-"+place+"-after")
                with (d.out/"bae.txt").open("rb") as f:
                    f.seek(start)
                    lines=[l for l in f.read().decode(errors="replace").splitlines() if l.startswith("EVENT ")]
                print(mode,place,lines,flush=True)
                (d.out/(mode+"-"+place+".txt")).write_text("\n".join(lines))
                if place=="graph":
                    d.click(mid(min(d.find("^Graph Editor$"),key=lambda r:r[2]-r[0])))
        finally:
            capture.wait(timeout=26)
    bad=[]
    for mode in ["wheel","trackpad"]:
        movie=d.out/(mode+".mov")
        if not movie.is_file() or movie.stat().st_size<10000:
            bad.append(str(movie.name))
        for place in ["viewer","timeline","graph"]:
            lines=(d.out/(mode+"-"+place+".txt")).read_text().splitlines()
            events=[l for l in lines if l.startswith("EVENT "+("viewer" if place=="viewer" else "time"))]
            steps=[float(re.search(r"steps=([^ ]+)",l)[1]) for l in events]
            if mode=="wheel":
                ok=len(steps)==4 and all(" Line " in l for l in events) and all(abs(v)==1 for v in steps) and min(steps)<0<max(steps)
            else:
                ok=any(0<abs(v)<1 for v in steps) and any(" Point Start " in l for l in events) and any(
                    " Point Move " in l and "dy=0 " not in l and "steps=0 " in l for l in events)
            if not ok:
                bad.append((mode,place))
    check(not bad,bad)
    print("RESULT ok Mac zoom event streams", flush=True)

bad=[]
for case in [output,zoom]:
    if len(sys.argv)>3 and case.__name__ not in sys.argv[3:]:
        continue
    d=Desktop(binary,out/case.__name__)
    try:
        case(d)
    except Exception:
        traceback.print_exc()
        bad.append(case.__name__)
        try: d.shot("failure")
        except Exception: traceback.print_exc()
    finally:
        d.stop()
        log=d.out/"bae.txt"
        if log.exists():
            lines=log.read_text(errors="replace").splitlines()
            print("Panel", [l for l in lines if l.startswith(("LOCATION ","SAVED ","BOUNDS "))],flush=True)
            print("Diagnostics", [l[:320] for l in lines if "panicked" in l or "ERROR" in l][-6:],flush=True)
print("Failed",bad,flush=True)
sys.exit(int(bool(bad)))
