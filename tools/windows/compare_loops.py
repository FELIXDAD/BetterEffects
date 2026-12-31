from seal_package import earlier,unpack
from seal_ui import Desktop
import os,json,wave,hashlib,sys,subprocess,re,traceback,tempfile,time,urllib.request
from pathlib import Path
import numpy as np
import mss
from PIL import Image
assert sys.platform=='darwin' and os.environ.get('GITHUB_ACTIONS')=='true'
FPS=10
GIB=int(subprocess.check_output(['sysctl','-n','hw.memsize']))>>30
def fetch(root):
    name='BAE-0.2.14-aarch64-macos.dmg'
    dmg=root/name
    urllib.request.urlretrieve('https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.14/'+name,dmg)
    assert hashlib.sha256(dmg.read_bytes()).hexdigest()=='a22954d0f892adfcdf6d86b908e1af202a49d5778fb93c2ba7e310a58b6a5fd0'
    return unpack(dmg,root/'new')

def run(root,exe,v,h,length,limit):
    w=h*16//9
    n=FPS*length
    name=f'v{v}-{h}-{length}s-{limit}'
    print(name,'installed',GIB,flush=True)
    out=Path('results',name).resolve()
    home=root/name
    os.environ['HOME']=str(home)
    (home/'Documents').mkdir(parents=True)
    d=Desktop(exe,out)
    settings={'previews.cache_frames_when_idle':False}
    if limit:
        settings.update({'memory_cpu.performance_level':'custom','memory_cpu.preview_cache_mib':limit})
    (d.home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':settings}))
    src=root/f'{length}.wav'
    if not src.exists():
        with wave.open(str(src),'wb') as a:
            a.setparams((1,2,48000,0,'NONE','NONE'))
            tone=(1500*np.sin(np.arange(48000)*2*np.pi*440/48000)).astype('<i2').tobytes()
            a.writeframes(tone*length)
    t0=time.monotonic()
    try:
        d.open()
        d.key('Esc')
        if d.find('^New project$'): d.tap('^New project$')
        print(d.js(f'var c=app.project.items.addComp("Loop",{w},{h},1,{length},{FPS});var a=c.layers.add(app.project.importFile(new ImportOptions(new File({json.dumps(str(src))}))));var l=c.layers.addSolid([1,0,0],"Block",150,150,1,{length});l.transform.position.setValueAtTime(0,[100,{h//2}]);l.transform.position.setValueAtTime({length},[{w-100},{h//2}]);a.selected=false;l.selected=false;c.openInViewer();c.numLayers;'))
        time.sleep(2)
        d.key('Ctrl+J')
        time.sleep(2)
        left,top,right,bottom=d.box('^Time Ruler$')
        print('ruler',left,top,right,bottom,flush=True)
        log=out/'bae.txt'
        ImageGrab=None
        d.shot('initial')
        offset=log.stat().st_size
        with mss.mss() as grab, (out/'green.csv').open('w') as f, log.open('rb') as txt:
            txt.seek(offset)
            start=time.monotonic()
            d.key('Space')
            last=0
            turns=0
            played=[]
            cap={'left':left,'top':top,'width':right-left,'height':bottom+30-top}
            while time.monotonic()-start<length*3+15:
                lines=txt.read().decode(errors='replace')
                for t in re.findall(r'shows ([0-9.]+) s',lines):
                    i=round(float(t)*FPS)
                    if last-i>n*.65: turns+=1
                    played.append(i)
                    last=i
                row=np.asarray(grab.grab(cap))
                b,g,r,_=row.transpose(2,0,1)
                m=(g>125)&(r<100)&(b<108)
                y=np.argmax(m.sum(axis=1))
                bits=m[y].astype('uint8')
                f.write(f'{time.monotonic()-start:.4f},{txt.tell()},{turns},{last},{y},{len(bits)},{int(bits.sum())},{np.packbits(bits).tobytes().hex()}\n')
                if turns>=2: break
                time.sleep(.045)
            d.key('Space')
            time.sleep(1)
            d.shot('after')
        tail=log.read_bytes()[offset:].decode(errors='replace')
        cut=[m.start() for m in re.finditer(r'shows 0\.000 s',tail)]
        summary=dict(version=v,size=h,frames=n,limit=limit,offset=offset,ruler=[left,top,right,bottom],elapsed=time.monotonic()-start,turns=turns,shows=len(played),rendered=tail.count('rendered '),scenes=[x for x in tail.splitlines() if 'new scene' in x],budgets=[x for x in tail.splitlines() if 'preview memory:' in x or 'preview RAM budget' in x],audio_warnings=[x for x in tail.splitlines() if 'WARN' in x and 'audio' in x.lower()])
        print(summary,flush=True)
        (out/'summary.json').write_text(json.dumps(summary,indent=2))
    finally:
        d.stop()
        print('case took',time.monotonic()-t0,flush=True)

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    bins={13:earlier(root),14:fetch(root)}
    failures=0
    for h,seconds,limit in [(1080,10,0),(2160,10,0)]:
        for v in [13,14]:
            try: run(root,bins[v],v,h,seconds,limit)
            except Exception:
                failures+=1
                traceback.print_exc()
    assert not failures
