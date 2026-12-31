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
            for i,chord in enumerate(['Ctrl+J','Ctrl+Shift+J','Ctrl+Shift+Alt+J']):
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
                        frames.append((t,np.array(g.grab(cfg))[:,:,2::-1].copy()))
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
                        for k in [(R>180)&(G<42)&(B<42),(R>190)&(G>170)&(B<160)]:
                            yy,xx=np.where(k)
                            data.extend([round(xx.mean()+530,2),xx.min()+530,xx.max()+530,len(xx)] if len(xx) else [0]*4)
                        print(round(t,4),int(t>end),*data,file=f,sep=',')
                d.key('Ctrl+Z')
                time.sleep(1)
    except Exception:
        d.shot('error')
        print([r for r in d.rows() if 'raph' in r[0] or 'osition' in r[0]])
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
    assert not failed
