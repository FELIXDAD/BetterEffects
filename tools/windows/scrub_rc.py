import os,sys,time,json,threading,hashlib,tempfile,traceback
from pathlib import Path
from seal_package import earlier,unpack,MAC,OLD
from seal_ui import Desktop
import numpy as np
from PIL import Image
import mss
from scrub_inputs import scene,make,plugin

sys.setswitchinterval(.001)
assert os.environ.get("GITHUB_ACTIONS")=="true"
clock=time.perf_counter
def wait(t):
    time.sleep(max(0,t-clock()))

def mouse(d):
    if not MAC:
        hand=d.d.hand
        return lambda k,x,y: hand.put(x,y) if k in (5,6) else hand.event(2 if k==1 else 4)
    import ctypes as c
    g=c.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
    class P(c.Structure): _fields_=[("x",c.c_double),("y",c.c_double)]
    g.CGEventCreateMouseEvent.argtypes=[c.c_void_p,c.c_uint32,P,c.c_uint32]
    g.CGEventCreateMouseEvent.restype=c.c_void_p
    g.CGEventPost.argtypes=[c.c_uint32,c.c_void_p]
    cf=c.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
    cf.CFRelease.argtypes=[c.c_void_p]
    def event(k,x,y):
        e=g.CGEventCreateMouseEvent(None,k,P(x,y),0)
        g.CGEventPost(0,e)
        cf.CFRelease(e)
    return event

def drag(d,out,rect):
    l,t,r,b=rect
    y=t+8
    a=l+12
    z=r-28
    move=mouse(d)
    move(5,a,y)
    time.sleep(.2)
    release=[]
    with mss.mss() as screen:
        mon=screen.monitors[1]
        print('monitor',mon,'ruler',rect)
        def grab():
            return Image.frombytes('RGB', (im:=screen.grab(mon)).size, im.bgra, 'raw', 'BGRX')
        before=grab()
        before.save(out/'before.png')
        frames=[]
        def run():
            wait(start)
            move(1,a,y)
            for i in range(1,376):
                wait(start+i*.008)
                move(6,round(a+(z-a)*i/375),y)
            move(2,z,y)
            release.append(clock()-start)
        start=clock()+.15
        th=threading.Thread(target=run)
        th.start()
        for i in range(48):
            wait(start+i*.1)
            im=screen.grab(mon)
            frames.append((clock()-start,im))
        th.join()
    print("release",release)
    scale=before.width/mon['width']
    for i,(stamp,im) in enumerate(frames):
        im=Image.frombytes('RGB', im.size, im.bgra, 'raw', 'BGRX')
        im.save(out/f'{i:02}.png',compress_level=2)
        p=np.asarray(im)
        c=p[int(85*scale):int((t-85)*scale),int(.15*im.width):int(.84*im.width)]
        mask=(c[:,:,0]>200)&(c[:,:,1]<65)&(c[:,:,2]<65)
        xs=np.where(mask.sum(axis=0)>15)[0]
        v=p[int(t*scale):int((t+60)*scale),int(l*scale):int(r*scale)].astype(int)
        h=(np.abs(v-[64,150,244]).max(axis=2)<19).sum(axis=0)
        data=dict(i=i,t=round(stamp,4),red=int(np.median(xs)) if len(xs) else None,cti=int(h.argmax()),maxblue=int(h.max()),release=release[0])
        with (out/"scan.jsonl").open('a') as f: print(json.dumps(data),file=f)
        print(data)

def trial(exe,out,kind,clip):
    d=Desktop(exe,out)
    try:
        d.open()
        d.key("Esc")
        if d.find("^New project$"): d.tap("^New project$")
        print(kind,d.js(scene(kind,clip)))
        time.sleep(4)
        d.shot('initial')
        print([row for row in d.rows() if 'Ruler' in row[0] or 'Bar' in row[0] or 'Composition' in row[0]][:20])
        rect=d.box('^Time Ruler$')
        drag(d,out,rect)
        assert float(d.js("app.project.activeItem.time"))>8
    finally:
        d.stop()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    cand,=Path('package').rglob("BAE-0.2.14-"+OLD[0])
    sha=hashlib.sha256(cand.read_bytes()).hexdigest()
    assert sha==("903452d3f80fce93ff177efda17d147eac4c62bc1c0361baea6eb3daf54bd474" if MAC else "e49ea06c916163748007ca3770ce0e61cf6cd33abe9e18cc3349aef0183d8bcc"),sha
    failed=False
    clip=make(root)
    exes={'14':unpack(cand.resolve(),root/'now'),'13':earlier(root)}
    for kind in ['plugin','video','fx']:
        if kind=='plugin':
            plugin(root)
        else:
            os.environ.pop('BAE_AEX_PLUGIN_PATH',None)
        for v,exe in exes.items():
            out=Path('results',v+kind).resolve()
            os.environ['HOME']=str(root/(v+kind))
            (root/(v+kind)/'Documents').mkdir(parents=True)
            count=lambda:(root/'count').stat().st_size if (root/'count').exists() else 0
            before=count()
            try:
                trial(exe,out,kind,clip)
                if kind=='plugin':
                    (out/'summary.txt').write_text('plugin calls '+str(count()-before))
                    assert count()>before
            except Exception:
                failed=True
                traceback.print_exc()
    sys.exit(failed)
