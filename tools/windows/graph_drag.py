from seal_package import earlier,unpack
from seal_ui import Desktop
import os,json,wave,hashlib,sys,subprocess,re,traceback,tempfile,time,urllib.request
from pathlib import Path
import numpy as np
import mss
from PIL import Image
assert sys.platform=='win32' and os.environ.get('GITHUB_ACTIONS')=='true'
def fetch(root,v):
    name=f'BAE-0.2.{v}-x86_64-windows.zip'
    archive=root/name
    urllib.request.urlretrieve(f'https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.{v}/'+name,archive)
    expected={12:'a20bdff94b4296983a2b973610de5f8692a8acac78e707259b7ae54ca88fda65',13:'5ffec5b74a3bf8bf9bcc2a0880772e097fa608bb33d2434aafdad64da89790d4',14:'0b80e81208970202f1cd7aa45c59801cb8a70368d430f01f0000a903d257f385'}
    assert hashlib.sha256(archive.read_bytes()).hexdigest()==expected[v]
    return unpack(archive,root/f'package-{v}')

import ctypes
u=ctypes.windll.user32
source='''
var c=app.project.items.addComp("Speed",960,540,1,6,25);
var l=c.layers.addSolid([1,0,0],"Block",120,96,1,6);
l.label=2;
for(var j=0;j<COUNT;j++) l.property("ADBE Effect Parade").addProperty("ADBE Gaussian Blur 2").property("ADBE Gaussian Blur 2-0001").setValue(12);
var p=l.transform.position;
p.setValueAtTime(1,[140,270]);p.setValueAtTime(5,[820,270]);
for(var i=1;i<=2;i++){
p.setInterpolationTypeAtKey(i,KeyframeInterpolationType.BEZIER,KeyframeInterpolationType.BEZIER);
p.setTemporalEaseAtKey(i,[new KeyframeEase(0,33.33)],[new KeyframeEase(0,33.33)]);
}
c.openInViewer();c.time=3;l.selected=true;p.selected=true;p.setSelectedAtKey(1,true);
[p.value,c.time,p.keyOutTemporalEase(1)[0].influence].join();
'''
def snap(g):
    return np.array(g.grab(g.monitors[1]))[:,:,2::-1].copy()
def handle(a,box):
    l,t,r,b=box
    R,G,B=a.transpose(2,0,1)
    y,x=np.where((R>207)&(G>170)&(B<108))
    k=(y>b+30)&(y<1035)&(x>l+.27*(r-l))&(x<l+.48*(r-l))
    x,y=x[k],y[k]
    assert len(x)>5,(len(x),box)
    density=np.bincount(x)
    best=np.where(density>=max(4,density.max()-1))[0]
    print('candidates',best.tolist()[-40:])
    c=round(np.median(best[np.abs(best-best[np.argmin(abs(best-(l+.389*(r-l))))])<5]))
    return c,round(np.median(y[abs(x-c)<=1]))
def test(root,exe,n):
    out=Path('results',str(n)).resolve()
    home=root/str(n)
    os.environ['HOME']=str(home)
    (home/'Documents').mkdir(parents=True)
    d=Desktop(exe,out)
    (d.home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':{'previews.cache_frames_when_idle':False,'memory_cpu.performance_level_asked':True}}))
    try:
        d.open()
        d.key('Esc')
        if d.find('^New project$'):d.tap('^New project$')
        print(d.js(source.replace('COUNT',str(n))))
        time.sleep(1.3)
        d.tap('^Graph Editor$')
        time.sleep(1.2)
        box=d.box('^Time Ruler$')
        print(box)
        with mss.mss() as g:
            for i,chord in enumerate(['Ctrl+J','Ctrl+Shift+J','Ctrl+Shift+Alt+J']+(['Ctrl+Shift+J'] if n==0 else [])):
                if i==3:toggle(d)
                d.key(chord)
                time.sleep(1.4)
                def save(name):
                    a=snap(g)
                    Image.fromarray(a).save(out/f'{i}-{name}.png')
                    return a
                a=save('before')
                x,y=handle(a,box)
                print('handle',x,y,flush=True)
                u.SetCursorPos(x,y)
                time.sleep(.25)
                cfg={'left':530,'top':120,'width':910,'height':370}
                frames=[]
                shots=[]
                u.mouse_event(2,0,0,0,0)
                start=time.perf_counter()
                try:
                    while True:
                        t=time.perf_counter()-start
                        if t>2.25:break
                        q=min(1,t/.7)
                        u.SetCursorPos(x+round(105*q),y-round(124*q))
                        pixels=np.array(g.grab(cfg))[:,:,2::-1].copy()
                        frames.append((time.perf_counter()-start,pixels))
                        if len(shots)<3 and t>=[.4,1,2.18][len(shots)]:shots.append(snap(g))
                        time.sleep(.019)
                finally:
                    u.mouse_event(4,0,0,0,0)
                end=time.perf_counter()-start
                for _ in range(28):
                    frames.append((time.perf_counter()-start,np.array(g.grab(cfg))[:,:,2::-1].copy()))
                    time.sleep(.028)
                for j,a in enumerate(shots):Image.fromarray(a).save(out/f'{i}-hold{j}.png')
                save('released')
                print('released',end,d.js('var c=app.project.activeItem;var p=c.layer(1).transform.position; [c.time,p.value,p.keyOutTemporalEase(1)[0].influence,p.keyOutTemporalEase(1)[0].speed].join();'))
                with (out/f'{i}-strip.csv').open('w') as f:
                    for t,a in frames:
                        R,G,B=a.transpose(2,0,1)
                        data=[]
                        # Exclude the horizontal motion path from the handle reading.
                        y=np.arange(R.shape[0])[:,None]+120
                        for k in [(R>180)&(G<42)&(B<42),(R>190)&(G>170)&(B<160)&(abs(y-426)>20)]:

                            yy,xx=np.where(k)
                            data.extend([round(xx.mean()+530,2),xx.min()+530,xx.max()+530,len(xx)] if len(xx) else [0]*4)
                        print(round(t,4),int(t>end),*data,file=f,sep=',')
                print('hold strip saved',n,i,flush=True)
                d.key('Ctrl+Z')
                time.sleep(1)
    except Exception:
        d.shot('error')
        print([r for r in d.rows() if 'raph' in r[0] or 'osition' in r[0]])
        raise
    finally:
        d.stop()
def toggle(d):
    d.tap('^Timeline .*Panel Menu$')
    d.tap('^Live Update$')
    d.key('Esc')

def bars(root,exe,slip=False):
    name='slip' if slip else 'bars'
    home=root/name
    (home/'Documents').mkdir(parents=True)
    os.environ['HOME']=str(home)
    out=Path('results',name).resolve()
    d=Desktop(exe,out)
    (d.home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':{'previews.cache_frames_when_idle':False,'memory_cpu.performance_level_asked':True}}))
    try:
        d.open()
        d.key('Esc')
        if d.find('^New project$'):d.tap('^New project$')
        if slip:
            print(d.js('var inner=app.project.items.addComp("Sliding",640,360,1,6,25);var r=inner.layers.addSolid([1,0,0],"Source",360,260,1,6);r.outPoint=3.36;var c=app.project.items.addComp("Outside",640,360,1,6,25);var bg=c.layers.addSolid([0,0,0.8],"Sky",640,360,1,6);bg.selected=false;var l=c.layers.add(inner);l.inPoint=2;l.outPoint=4;c.openInViewer();c.time=3;l.selected=true;c.time;'))
        else:
            print(d.js('var c=app.project.items.addComp("Live",640,360,1,6,25);var bg=c.layers.addSolid([0,0,0.8],"Sky",640,360,1,6);bg.selected=false;var l=c.layers.addSolid([1,0,0],"Block",360,260,1,6);l.inPoint=2;l.outPoint=4;c.openInViewer();c.time=3;l.selected=true;c.time;'))
        time.sleep(1)
        d.key('Ctrl+J')
        time.sleep(1)
        print([r for r in d.rows() if 'Duration Bar' in r[0] or 'Panel Menu' in r[0]])
        with mss.mss() as g:
            for on in (True,False):
                if not on:toggle(d)
                for case in (('slip',) if slip else ('move','in','out','key')):
                    if case=='key':
                        print(d.js('var c=app.project.activeItem;var l=c.layer(1);var p=l.transform.opacity;p.setValueAtTime(2.24,10);p.setValueAtTime(3.76,90);l.selected=true;p.value;'))
                        d.key('T')
                        time.sleep(.8)
                    l,t,r,b=d.box('Sliding.*Duration Bar$' if slip else 'Block.*Duration Bar$')
                    x,y=l+(r-l)//4,(t+b)//2
                    dx=round((r-l-6)*.68)
                    if case=='slip':
                        x=r+round((r-l)*.48)
                        dx=-round((r-l)*.38)
                    if case=='in':x=l+4
                    if case=='out':x,dx=r-4,-dx
                    if case=='key':
                        l0,t0,r0,b0=min((r for r in d.find('Opacity.*Keyframe') if r[0]>700),key=lambda r:r[0])
                        x,y=(l0+r0)//2,(t0+b0)//2
                        dx=round((r-l-6)*.26)
                    print(on,case,x,y,dx)
                    name=f'{on}-{case}'
                    def capture(s):
                        a=snap(g)
                        Image.fromarray(a).save(out/f'{name}-{s}.png')
                        print(name,s,a[240:360,835:1050].mean(axis=(0,1)))
                    capture('before')
                    u.SetCursorPos(x,y)
                    time.sleep(.2)
                    u.mouse_event(2,0,0,0,0)
                    try:
                        for i in range(1,21):
                            time.sleep(.025)
                            u.SetCursorPos(x+round(i*dx/20),y)
                        time.sleep(.8)
                        capture('held')
                    finally:
                        u.mouse_event(4,0,0,0,0)
                    time.sleep(1)
                    capture('released')
                    print(d.js('var c=app.project.activeItem;var l=c.layer(1); [c.time,l.inPoint,l.outPoint,l.startTime,l.transform.opacity.value].join();'))
                    d.key('Ctrl+Z')
                    time.sleep(.75)
                    if case=='key':
                        d.key('T')
                        d.js('var p=app.project.activeItem.layer(1).transform.opacity;while(p.numKeys>0)p.removeKey(1);p.setValue(100);p.value;')
                        time.sleep(.6)
    except Exception:
        d.shot('error')
        print([r for r in d.rows() if 'eyframe' in r[0] or 'Live Update' in r[0]])
        raise
    finally:
        d.stop()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    exe=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else fetch(root,14)
    failed=0
    for n in (0,3):
        try:test(root,exe,n)
        except Exception:
            failed+=1
            traceback.print_exc()
    for slip in (False,True):
        try:bars(root,exe,slip)
        except Exception:
            failed+=1
            traceback.print_exc()
    assert not failed
