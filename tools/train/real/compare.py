"""Measure shipped executables in private work directories. Never change the caller's installation."""
from pathlib import Path
import os,json,sys,subprocess as sp,statistics,time,hashlib,zipfile,shutil,re,tempfile
import shipped_shaders as ss
from PIL import Image,ImageChops
root=Path.cwd()
assert root==root.resolve() and (root/'trial-016.marker').is_file()
lab=os.environ.get('GITHUB_ACTIONS')=='true'
assert lab or root.name=='cand-0216'
assert Path(os.environ['BAE_HOME']).resolve().is_relative_to(root)
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def exe(i):
    f=root/('app-'+str(i))/'bae.exe'
    assert f.is_file() and f==f.resolve()
    return f
def newdir(key):
    d=root/key
    d.mkdir()
    assert d==d.resolve() and d.parent==root
    return d
def install(i,sha,h):
    archive=root/f'BAE-0.2.{i}-x86_64-windows.zip'
    assert digest(archive)==h
    d=newdir('app-'+str(i))
    with zipfile.ZipFile(archive) as z:
        assert all((d/p).resolve().is_relative_to(d) and ':' not in p for p in z.namelist())
        z.extractall(d)
    f=exe(i)
    assert sha.encode() in f.read_bytes() and f.stat().st_size<=52*1048576
    print(i,sha,h,digest(f),flush=True)
def record(d,data):
    p=d/'evidence.json'
    p.write_text(json.dumps(data,indent=2))
    print(d.name,json.dumps(data,ensure_ascii=True)[:360],flush=True)
def run_script(b,code):
    value=b.script(code)
    if value is None or 'error:' in str(value)[:6]:raise RuntimeError(str(value)[:260])
    return value
def measure(i,trial,kind):
    d=newdir(f'{kind}-{trial}-{i}')
    home=d/'home';home.mkdir()
    ss.MORE[:]=['--safe-mode']
    b=ss.Bae(str(exe(i)),str(d/'bae.log'),'0',str(home))
    try:
        if kind=='scenes':
            src=Path(ss.__file__).with_name('shipped_scenes.jsx').read_text('utf8')
            names=sorted(run_script(b,src+ss.SCENES).splitlines())
            assert len(names)==len(set(names))==197,len(names)
            code='var nn='+json.dumps(names)+',cc=[],d='+json.dumps(d.as_posix())+''';
for(var j=1;j<=app.project.numItems;j++){var c=app.project.item(j);if(c instanceof CompItem){for(var k=0;k<nn.length;k++){if(c.name==nn[k]){cc[k]=c;break;}}}}
for(var k=0;k<nn.length;k++){cc[k].saveFrameToPng(0.5,new File(d+"/"+k+".png"));}nn.length;'''
            t=time.perf_counter()
            count=run_script(b,code)
            elapsed=time.perf_counter()-t
            assert str(count)=='197' and len(list(d.glob('*.png')))==197
            record(d,{'draw_s':elapsed,'scenes':len(names)})
            return d,names,elapsed
        assert kind=='styles'
        result={}
        for w,h,n in [(1920,1080,1),(3840,2160,1),(3840,2160,20)]:
            label=f'{w}x{h}-{n}'
            # The same style parameters as the 3532 benchmark. Use each installed build's JSX API.
            code=f'var w={w},h={h},n={n},c=app.project.items.addComp("{label}",w,h,1,3,25);'+'''
for(var j=0;j<n;j++){
 var l=c.layers.addSolid([0.9,0.65,0.3],"style"+j,w*4/5,h*4/5,1,3);
 var tr=l.property("ADBE Transform Group");tr.property("ADBE Opacity").setValue(50);
 var p=tr.property("ADBE Position"); p.setValueAtTime(0,[w/2+j,h/2]); p.setValueAtTime(2,[w/2+j+43,h/2+12]);
 var g=l.property("ADBE Layer Styles").property("outerGlow/enabled");g.enabled=true;
 g.property("outerGlow/opacity").setValue(85);g.property("outerGlow/blur").setValue(32);
}
c.numLayers;'''
            assert int(run_script(b,code))==n
            data=[]
            for frame in range(2 if lab else 7):
                path=d/(label+'-'+str(frame)+'.png')
                code='c.saveFrameToPng('+str(frame/25)+',new File('+json.dumps(path.as_posix())+')); "ok";'
                t=time.perf_counter()
                ok=run_script(b,code)
                data.append((time.perf_counter()-t)*1e3)
                assert path.exists() and ok=='ok'
                with Image.open(path) as pic:
                    assert pic.size==(w,h)
                if frame:path.unlink()
            result[label]={'cold_ms':data[0],'hot_ms':statistics.median(data[1:]),'all_ms':data}
            record(d,result)
        return result
    finally:
        b.close()
def scenes(old,new):
    first=None;times={old:[],new:[]};changes=[]
    for j,i in enumerate([old,new] if lab else [old,new,new,old]):
        d,names,t=measure(i,j,'scenes')
        times[i].append(t)
        if first is None:
            first=d;order=names
        else:
            assert names==order
            for k,n in enumerate(names):
                with Image.open(first/f'{k}.png') as a, Image.open(d/f'{k}.png') as b:
                    assert a.size==b.size
                    diff=ImageChops.difference(a.convert('RGBA'),b.convert('RGBA'))
                    peak=max(x[1] for x in diff.getextrema())
                    if peak:changes.append([j,n,peak])
        print('scenes',times,'changed',len(changes),flush=True)
    record(newdir('scene-summary'),{'time_s':times,'changed':changes})
def styles(old,new):
    data={old:[],new:[]}
    for j,i in enumerate([old,new] if lab else [old,new,new,old]):
        data[i].append(measure(i,j,'styles'))
    record(newdir('style-summary'),data)
def smoke(i,trial,count):
    d=newdir(f'smoke-{i}-{trial}-{count}')
    env=dict(os.environ,BAE_HOME=str(d/'home'),BAE_GPU_VALIDATION='0',BAE_SMOKE_SIZE='3840x2160',BAE_SMOKE_SCALE='1')
    p=sp.run([exe(i),'--headless','--smoke-test',str(count)],env=env,stdout=sp.PIPE,stderr=sp.STDOUT,timeout=300)
    (d/'log.txt').write_bytes(p.stdout);p.check_returncode()
    m=re.search(r'smoke test passed: (\d+) frames? 3840.?.?2160 offscreen in ([\d.]+) ms .*? on (.*)',p.stdout.decode('utf8','replace'))
    assert m and int(m[1])==count and (lab or '5090' in m[3]),p.stdout[-320:]
    return float(m[2])
def smoke_pair(old,new):
    # Fallback if individual frame observations cannot be gathered on the machine.
    rows=[]
    for trial,i in enumerate([old,new] if lab else [old,new,new,old]):
        obs={n:smoke(i,trial,n) for n in ((1,30) if trial%2==0 else (30,1))}
        rows.append(dict(version=i,single_ms=obs[1],all_ms=obs[30],estimated_next29_ms=obs[30]-obs[1]))
        print('smoke',rows[-1],flush=True)
    record(newdir('smoke-summary'),rows)
