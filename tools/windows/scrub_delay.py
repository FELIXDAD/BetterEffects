from scrub_rc import *
import statistics,subprocess

def observe(d,out,rect,ms):
    l,t,r,b=rect
    y=t+8
    a=l+8
    z=r-28
    move=mouse(d)
    move(5,a,y)
    time.sleep(.5)
    times=[]
    moves=[]
    with mss.mss() as screen:
        mon=screen.monitors[1]
        snap=screen.grab(mon)
        before=Image.frombytes("RGB",snap.size,snap.bgra,"raw","BGRX")
        before.save(out/'before.png')
        p=np.asarray(before)
        scale=p.shape[1]/mon['width']
        mask=(p[:,:,0]>200)&(p[:,:,1]<65)&(p[:,:,2]<65)
        mask[int((t-60)*scale):]=False
        mask[:int(90*scale)]=False
        ys=np.where(mask.sum(axis=1)>18)[0]
        assert len(ys)>10, "missing initial block"
        roi=dict(left=int(.15*mon['width']),top=round(np.median(ys)/scale)-3,width=int(.65*mon['width']),height=7)
        print('crop',roi,'ruler',rect)
        proc=subprocess.Popen([sys.executable,Path(__file__).with_name('send_mouse.py'),str(a),str(z),str(y)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
        assert proc.stdout.readline().strip()=="ready"
        for _ in range(5): screen.grab(roi)
        start=clock()+.35
        print(start,file=proc.stdin,flush=True)
        while clock()-start < (4 if MAC else 9):
            ts=clock()
            im=screen.grab(roi)
            now=clock()-start
            q=np.frombuffer(im.raw,np.uint8).reshape((im.height,im.width,4))
            xs=np.where(((q[:,:,2]>200)&(q[:,:,1]<65)&(q[:,:,0]<65)).sum(axis=0)>=3)[0]
            x=int(np.median(xs)) if len(xs)>10 else None
            times.append((round(now,5),x))
            wait(ts+.016)
        moves=json.loads(proc.stdout.readline())
        assert proc.wait()==0
    release=moves[-1]
    samples=[(t,x) for t,x in times if x is not None]
    changed=[(t,x) for (_,y),(t,x) in zip(samples,samples[1:]) if x!=y and t>0]
    seen=[x for t,x in changed if t<release]
    end=float(d.js("app.project.activeItem.time"))
    print('final time',end,'changes',seen)
    stats=dict(ms=ms,release=release,n=len(seen),monotone=seen==sorted(seen),final_time=end,changes=changed,spacing=statistics.median(np.diff(moves)),captured=len(times))
    (out/'summary.txt').write_text(json.dumps(stats))
    (out/'samples.jsonl').write_text(json.dumps([moves,times]))
    print(stats)
    return end>8 and stats['monotone'] and len(seen)>={60:20,150:10,300:5,0:1}[ms]

def main():
    result=[]
    exe=Path(sys.argv[1]).resolve()
    for ms in ([60,150,300] if MAC else [0,60,150,300]):
        out=Path('results',sys.argv[2]+str(ms)).resolve()
        os.environ['BAE_DELAY']=str(ms)
        os.environ['HOME']=str(out/'user')
        (out/'user'/'Documents').mkdir(parents=True)
        d=Desktop(exe,out)
        try:
            d.open()
            d.key("Esc")
            if d.find("^New project$"): d.tap("^New project$")
            print(d.js('var c=app.project.items.addComp("Scrub",640,360,1,12,30);var l=c.layers.addSolid([1,0,0],"Block",58,115,1,12);l.transform.position.setValueAtTime(0,[50,180]);l.transform.position.setValueAtTime(12,[590,180]);l.selected=false;c.openInViewer();"ok"'))
            time.sleep(3)
            result.append(observe(d,out,d.box('^Time Ruler$'),ms))
        except Exception:
            traceback.print_exc()
            result.append(False)
        finally:
            d.stop()
    print('pass',result)
    if MAC:
        assert all(result) if sys.argv[2]=='after' else not any(result)

main()
