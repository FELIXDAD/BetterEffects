from seal_package import earlier,unpack
from seal_ui import Desktop
import os,json,wave,hashlib,sys,subprocess,re,traceback,tempfile,time,urllib.request
from pathlib import Path
import numpy as np
import mss
from PIL import Image
assert sys.platform=='win32' and os.environ.get('GITHUB_ACTIONS')=='true'
FPS=10
GIB=round(int(os.environ['PHYSICAL'])/(1<<30))
def fetch(root,v):
    name=f'BAE-0.2.{v}-x86_64-windows.zip'
    archive=root/name
    urllib.request.urlretrieve(f'https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.{v}/'+name,archive)
    expected={12:'a20bdff94b4296983a2b973610de5f8692a8acac78e707259b7ae54ca88fda65',13:'5ffec5b74a3bf8bf9bcc2a0880772e097fa608bb33d2434aafdad64da89790d4',14:'0b80e81208970202f1cd7aa45c59801cb8a70368d430f01f0000a903d257f385'}
    assert hashlib.sha256(archive.read_bytes()).hexdigest()==expected[v]
    return unpack(archive,root/f'package-{v}')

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
    settings={'previews.cache_frames_when_idle':False,'memory_cpu.performance_level_asked':True}
    if limit:
        settings.update({'memory_cpu.performance_level':'custom','memory_cpu.preview_cache_mib':limit,'memory_cpu.play_size':'full','memory_cpu.ram_reserved_for_other_apps_gb':GIB-(3 if limit==512 else 5)})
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
        print(d.js(f'var c=app.project.items.addComp("Loop",{w},{h},1,{length},{FPS});var a=c.layers.add(app.project.importFile(new ImportOptions(new File({json.dumps(str(src))}))));var bg=c.layers.addSolid([0.1,0.2,0.3],"Base",{w},{h},1,{length});bg.selected=false;var l=c.layers.addSolid([1,0,0],"Block",150,150,1,{length});l.transform.position.setValueAtTime(0,[100,{h//2}]);l.transform.position.setValueAtTime({length},[{w-100},{h//2}]);a.selected=false;l.selected=false;c.openInViewer();c.numLayers;'))
        time.sleep(2)
        d.key('Ctrl+J')
        time.sleep(2)
        left,top,right,bottom=d.box('^Time Ruler$')
        print('ruler',left,top,right,bottom,flush=True)
        log=out/'bae.txt'
        d.shot('initial')
        offset=log.stat().st_size
        with mss.mss() as grab, (out/'green.csv').open('w') as f, log.open('rb') as txt:
            txt.seek(offset)
            start=time.monotonic()
            d.key('Pad0')
            last=0
            turns=0
            played=[]
            cap={'left':left,'top':top,'width':right-left,'height':bottom+30-top}
            captured=set()
            while time.monotonic()-start<length*5+90:
                lines=txt.read().decode(errors='replace')
                for t in re.findall(r'shows ([0-9.]+) s',lines):
                    i=round(float(t)*FPS)
                    if last-i>n*.65: turns+=1
                    played.append(i)
                    last=i
                if last>0 and turns<2 and turns not in captured:
                    shot=grab.grab(grab.monitors[1])
                    Image.frombytes("RGB",shot.size,shot.bgra,"raw","BGRX").save(out/f'playing-{turns}.png')
                    captured.add(turns)
                if turns==0 and len(played)>1 and played[1]>0 and last<15 and time.monotonic()-start>60:
                    raise RuntimeError("unusable presentation rate")
                if time.monotonic()-start>40 and not played and txt.tell()==offset:
                    raise RuntimeError("no playback activity")
                row=np.asarray(grab.grab(cap))
                b,g,r,_=row.transpose(2,0,1)
                m=(g>125)&(r<100)&(b<108)
                y=np.argmax(m.sum(axis=1))
                bits=m[y].astype('uint8')
                f.write(f'{time.monotonic()-start:.4f},{txt.tell()},{turns},{last},{y},{len(bits)},{int(bits.sum())},{np.packbits(bits).tobytes().hex()}\n')
                if turns>=2: break
                time.sleep(.035)
            d.key('Pad0')
            time.sleep(1)
            d.shot('after')
        tail=log.read_bytes()[offset:].decode(errors='replace')
        cut=[m.start() for m in re.finditer(r'shows 0\.000 s',tail)]
        summary=dict(version=v,size=h,frames=n,limit=limit,installed=GIB,settings=settings,offset=offset,ruler=[left,top,right,bottom],elapsed=time.monotonic()-start,turns=turns,shows=len(played),rendered=tail.count('rendered '),scenes=[x for x in tail.splitlines() if 'new scene' in x],budgets=[x for x in tail.splitlines() if 'preview memory:' in x or 'preview RAM budget' in x],audio_warnings=[x for x in tail.splitlines() if 'WARN' in x and 'audio' in x.lower()])
        print(summary,flush=True)
        (out/'summary.json').write_text(json.dumps(summary,indent=2))
    finally:
        d.stop()
        with (out/'settings.json').open('w') as f: json.dump(settings,f)
        print('case took',time.monotonic()-t0,flush=True)

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    exes={v:fetch(root,v) for v in [13,14,12]}
    failures=0
    for case in sys.argv[1:]:
        h,seconds,limit=map(int,case.split('-'))
        for v,exe in exes.items():
            try: run(root,exe,v,h,seconds,limit)
            except Exception as e:
                if 'unusable presentation' in str(e): raise
                failures+=1
                traceback.print_exc()
        if failures >= 3: break
    assert not failures
