"""Use the published desktop package. Observe the viewer independently of the timeline."""
from scrub_rc import Desktop, MAC, OLD, unpack, mouse, wait, clock
import json
import os
import sys
import time
import threading
import hashlib
import tempfile
from pathlib import Path
import numpy as np
from PIL import Image
import mss

assert os.getenv("GITHUB_ACTIONS")=="true" and sys.platform in ("win32","darwin")
sys.setswitchinterval(.001)
out=Path("results").resolve()
def observe(d,rect):
    l,t,r,b=rect
    y=t+8
    a,z=l+12,r-28
    move=mouse(d)
    move(5,a,y)
    time.sleep(.5)
    times=[]
    moves=[]
    with mss.mss() as screen:
        mon=screen.monitors[1]
        snap=screen.grab(mon)
        before=Image.frombytes("RGB",snap.size,snap.bgra,"raw","BGRX")
        before.save(out/"ruler-before.png")
        p=np.asarray(before)
        scale=p.shape[1]/mon["width"]
        mask=(p[:,:,0]>200)&(p[:,:,1]<65)&(p[:,:,2]<65)
        mask[int((t-60)*scale):]=False
        mask[:int(90*scale)]=False
        mask[:,:int(.15*p.shape[1])]=False
        mask[:,int(.85*p.shape[1]):]=False
        ys=np.where(mask.sum(axis=1)>18)[0]
        assert len(ys)>10, "missing initial block"
        roi=dict(left=int(.14*mon["width"]),top=round(np.median(ys)/scale)-5,
                 width=int(.72*mon["width"]),height=11)
        print("monitor",mon,"crop",roi,"ruler",rect,flush=True)
        def sample():
            im=screen.grab(roi)
            now=clock()-start
            q=np.frombuffer(im.raw,np.uint8).reshape((im.height,im.width,4))
            xs=np.where(((q[:,:,2]>200)&(q[:,:,1]<65)&(q[:,:,0]<65)).sum(axis=0)>=5)[0]
            x=int(np.median(xs)) if len(xs)>10 else None
            return round(now,5),x,Image.frombytes("RGB",im.size,im.bgra,"raw","BGRX")
        def collect(seconds):
            rows=[]
            while clock()-start<seconds:
                ts=clock()
                rows.append(sample())
                wait(ts+.016)
            return rows
        def save(rows,label):
            # One strip per tenth of a second, in time order, without UI overlays.
            chosen=[min(rows,key=lambda pair:abs(pair[0]-n/10)) for n in range(0,int(rows[-1][0]*10)+1)]
            w,h=chosen[0][2].size
            audit=Image.new("RGB",(w,len(chosen)*h))
            for i,(_,_,im) in enumerate(chosen):
                audit.paste(im,(0,i*h))
            audit.save(out/(label+".png"))
            results=[(ts,x) for ts,x,_ in rows]
            (out/(label+".jsonl")).write_text("".join(json.dumps(row)+"\n" for row in results))
            observed=[(ts,x) for ts,x in results if x is not None]
            return [(t,x) for (_,y),(t,x) in zip(observed,observed[1:]) if x!=y and t>0]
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
        start=clock()+.15
        th=threading.Thread(target=drag)
        th.start()
        try:
            rows=collect(6)
        finally:
            th.join()
        assert len(moves)==376
        release=moves[-1]
        (out/"mouse.jsonl").write_text("".join(json.dumps([i,t])+"\n" for i,t in enumerate(moves)))
        changed=save(rows,"drag")
        seen=[(ts,x) for ts,x in changed if ts<release]
        counts=[sum(n<=ts<n+1 for ts,x in seen) for n in range(3)]
        max_gap=max(np.diff([0]+[ts for ts,x in seen]+[release]))
        final=float(d.js("app.project.activeItem.time"))
        d.shot("released")
        print("time",final,"drag changes",seen,"counts",counts,flush=True)
        summary=dict(release=release,samples=len(rows),during=seen,per_second=counts,max_gap=float(max_gap),
                     final_time=final,final_x=rows[-1][1],after_release=[item for item in changed if item[0]>=release])
        (out/"drag.txt").write_text(json.dumps(summary))
        d.js("app.project.activeItem.time=0;1")
        time.sleep(2)
        d.shot("play-before")
        d.key("Space")
        start=clock()
        play=collect(5)
        d.key("Space")
        playing=save(play,"play")
        d.shot("play-after")
        print("play changes",playing)
        (out/"play.txt").write_text(json.dumps(playing))
        assert 2.95<=release<3.3, release
        assert final>8 and rows[-1][1] is not None, summary
        assert all(counts) and max_gap<1, summary
        assert seen[-1][1]>seen[0][1] and [x for t,x in seen]==sorted(x for t,x in seen),summary
        assert len(playing)>1 and playing[-1][1]>playing[0][1],playing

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
