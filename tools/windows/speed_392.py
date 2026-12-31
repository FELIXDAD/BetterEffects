import hashlib, json, statistics, time, zipfile
from pathlib import Path
import shipped_shaders as ss
from PIL import Image, ImageChops

ss.MORE[:]=['--safe-mode']
folder=Path('results').resolve()
folder.mkdir()
archives=[Path('old.zip'),next(Path('candidate').rglob('BAE-0.2.16-x86_64-windows.zip'))]
expected=['aa0fb05327463a9da999d5c0ff12b813dabbc70ccab96f4fde5c4425c0bf656e','5b36227ab90ec95b2762e84d20d1428a57d862acd74e4130591bbefec3da0847']
progs={}
for v,z,sha in zip([15,16],archives,expected):
    assert hashlib.sha256(z.read_bytes()).hexdigest()==sha
    d=Path('bin'+str(v)).resolve()
    with zipfile.ZipFile(z) as f:
        f.extractall(d)
    exe,=d.rglob('bae.exe')
    progs[v]=exe
    print(v,sha,exe.stat().st_size)
scenes=Path(__file__).with_name('shipped_scenes.jsx').read_text('utf8')
names=None
both={15:[],16:[]}
for trial,v in enumerate([15,16,15,16,16,15]):
    version='0.2.'+str(v)
    home=folder/('user-'+version)
    home.mkdir(exist_ok=True)
    out=folder/str(trial)
    out.mkdir()
    b=ss.Bae(str(progs[v]),str(out/'draw.log'),'0',str(home))
    try:
        actual=sorted(b.script(scenes+ss.SCENES).splitlines())
        if names is None:
            names=actual
            (folder/'names.json').write_text(json.dumps(names))
        assert len(set(names))==len(names)==197 and names==actual,len(actual)
        draw="""var nn="""+json.dumps(names)+""",cc=[],d="""+json.dumps(out.as_posix())+""";
for (var j=1;j<=app.project.numItems;j++){var c=app.project.item(j);if(c instanceof CompItem){for(var k=0;k<nn.length;k++){if(c.name==nn[k]){cc[k]=c;break;}}}}
for(var k=0;k<nn.length;k++){cc[k].saveFrameToPng(0.5,new File(d+"/"+k+".png"));}nn.length;"""
        t=time.perf_counter()
        result=b.script(draw)
        elapsed=time.perf_counter()-t
        print('WARM' if trial<2 else 'DRAW',version,trial,round(elapsed,6),str(result)[:170],flush=True)
        assert str(result)=='197',result
    finally:
        b.close()
    assert len(list(out.glob('*.png')))==197
    if trial>=2:
        both[v].append(elapsed)
        (folder/'times.json').write_text(json.dumps(both))
print('197 TOTAL',both, 'change %',100*(statistics.mean(both[16])/statistics.mean(both[15])-1))
for i,j in [(2,3),(5,4)]:
    changes={}
    for k,n in enumerate(names):
        with Image.open(folder/str(i)/f'{k}.png') as p,Image.open(folder/str(j)/f'{k}.png') as q:
            delta=ImageChops.difference(p.convert('RGBA'),q.convert('RGBA'))
            peak=max(u for l,u in delta.getextrema())
            if peak:
                changes[n]=peak
    print(i,j,'diff',changes)
    (folder/f'diff-{i}.json').write_text(json.dumps(changes))
