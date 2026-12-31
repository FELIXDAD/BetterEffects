"""One physical pointer drag on a disposable Mac desktop, using the original signed image."""
import os
import sys
import time
import json
import hashlib
import threading
import tempfile
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="darwin"
def offline(event,args):
    if event in ("socket.connect","socket.getaddrinfo","socket.gethostbyname"):
        raise RuntimeError("Python does not use a network connection during the desktop check")
sys.addaudithook(offline)

from scrub_rc import Desktop, OLD, unpack, mouse, wait, clock
from seal_ui import apple
from PIL import Image
import numpy as np
import mss

out=Path("results").resolve()
def observe(d,rect):
    l,t,r,b=rect
    y=t+8
    a,z=l+12,r-28
    move=mouse(d)
    move(5,a,y)
    time.sleep(.5)
    moves=[]
    with mss.mss() as screen:
        mon=screen.monitors[1]
        snap=screen.grab(mon)
        before=Image.frombytes("RGB",snap.size,snap.bgra,"raw","BGRX")
        before.save(out/"ruler-before.png")
        p=np.asarray(before)
        scale=p.shape[1]/mon["width"]
        def red(rgb):
            return (rgb[:,:,0]>200)&(rgb[:,:,1]<65)&(rgb[:,:,2]<65)
        mask=red(p)
        mask[int((t-60)*scale):]=False
        mask[:int(90*scale)]=False
        mask[:,:int(.15*p.shape[1])]=False
        mask[:,int(.85*p.shape[1]):]=False
        ys=np.where(mask.sum(axis=1)>18)[0]
        assert len(ys)>20, "missing initial block"
        xs=np.where(mask[ys].sum(axis=0)>15)[0]
        x0=int(xs[0]); width=int(xs[-1])-x0+1
        # The rightmost edge is 540 composition pixels past the initial edge.
        # Check that the entire scan path to time 10.4 is black apart from the block.
        x1=min(before.width,x0+round(width*(1+505/58)))
        assert x1-x0>width*8
        top=int(ys[-1])-14
        assert np.all(p[top:top+11,x0+width+3:x1]<48), "foreground obstruction in scan path"
        apple.ours()
        print("monitor",mon,"ruler",rect,"scan",x0,x1,top,"width",width,flush=True)
        def drag():
            wait(start)
            move(1,a,y)
            try:
                for i in range(1,376):
                    wait(start+i*.008)
                    move(6,round(a+(z-a)*i/375),y)
                    moves.append(clock()-start)
            finally:
                move(2,z,y)
                moves.append(clock()-start)
        frames=[]
        start=clock()+.15
        th=threading.Thread(target=drag)
        th.start()
        try:
            while clock()-start<5:
                tick=clock()
                snap=screen.grab(mon)
                frames.append((clock()-start,snap))
                wait(tick+.05)
        finally:
            th.join()
    release=moves[-1]
    (out/"mouse.jsonl").write_text("".join(json.dumps([i,t])+"\n" for i,t in enumerate(moves)))
    rows=[]
    for i,(ts,snap) in enumerate(frames):
        im=Image.frombytes("RGB",snap.size,snap.bgra,"raw","BGRX")
        im.save(out/f"frame-{i:03}.png",compress_level=2)
        scan=np.asarray(im)[top:top+11,int(.14*before.width):int(.86*before.width)]
        cols=np.where(red(scan).sum(axis=0)>=5)[0]
        x=int(np.median(cols))+int(.14*before.width) if len(cols)>10 else None
        rows.append((round(ts,5),x))
    (out/"drag.jsonl").write_text("".join(json.dumps(row)+"\n" for row in rows))
    seen=[(ts,x) for (_,prev),(ts,x) in zip(rows,rows[1:]) if x!=prev and 0<ts<release and x is not None]
    counts=[sum(n<=ts<n+1 for ts,x in seen) for n in range(3)]
    gap=max(np.diff([0]+[ts for ts,x in seen]+[release]))
    final=float(d.js("app.project.activeItem.time"))
    d.shot("released")
    summary=dict(release=release,samples=len(rows),during=seen,per_second=counts,max_gap=float(gap),
                 final_time=final,final_x=rows[-1][1],scan=[top,top+11],initial_width=width,
                 missing=sum(x is None for ts,x in rows))
    (out/"drag.txt").write_text(json.dumps(summary))
    print(summary,flush=True)
    assert len(moves)==376 and 2.95<=release<3.3
    assert summary["missing"]==0 and final>8 and all(counts) and gap<1
    assert seen[-1][1]>seen[0][1] and [x for t,x in seen]==sorted(x for t,x in seen)
    assert abs(rows[-1][1]-rows[0][1]-width*45*final/58)<width*.5

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    cand,=Path("package").rglob("BAE-0.2.14-"+OLD[0])
    sha=hashlib.sha256(cand.read_bytes()).hexdigest()
    exe=unpack(cand.resolve(),root/"now")
    assert os.environ["BAE_BUILD_SHA"].encode() in exe.read_bytes()
    os.environ["HOME"]=str(root/"user")
    (root/"user"/"Documents").mkdir(parents=True)
    d=Desktop(exe,out)
    (out/"commit.txt").write_text(os.environ["BAE_BUILD_SHA"]+" "+sha)
    try:
        d.open()
        d.key("Esc")
        if d.find("^New project$"):
            d.tap("^New project$")
        print(d.js('var c=app.project.items.addComp("Scrub",640,360,1,12,30);var l=c.layers.addSolid([1,0,0],"Block",58,115,1,12);l.transform.position.setValueAtTime(0,[50,180]);l.transform.position.setValueAtTime(12,[590,180]);l.selected=false;c.openInViewer();"ok"'))
        time.sleep(4)
        d.shot("initial")
        observe(d,d.box("^Time Ruler$"))
    finally:
        d.stop()
