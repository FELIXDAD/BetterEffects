from pathlib import Path
import os,json,statistics,sys,subprocess,re,shutil
rev=os.environ['BAE_BUILD_SHA']
name={'3e2d49919041114882eaba0387fc4fd903ac6121':'base','91b9d25d7e74e00ca565abef4c65fc12700c4cb7':'next'}[rev]
out=Path('results')
if sys.argv[1]=='size':
    d=json.loads(Path('size.json').read_text())
    exe=Path(d.pop('binary'))
    assert d['target']=='x86_64-pc-windows-msvc' and d['profile']=='release' and d['version']=='0.2.19'
    assert d['budget_bytes']==52*1048576 and d['enforced'] and d['pass']==(int(sys.argv[2])==0)==(d['bytes']<=d['budget_bytes'])
    assert exe.stat().st_size==d['built_bytes']==d['bytes'] and rev.encode() in exe.read_bytes()
    d.update(commit=rev,helper=exe.with_name('bae-aex-runner.exe').stat().st_size,left=53*1048576-d['bytes'])
    print(name,d['bytes'],d['helper'],d['left'],flush=True)
    (out/(name+'.json')).write_text(json.dumps(d,indent=2))
elif sys.argv[1]=='probe':
    files=[s['executable'] for s in map(json.loads,Path('target/probes.json').read_text().splitlines()) if s.get('executable') and s.get('target',{}).get('name')=='whole_layers']
    assert len(files)==1
    shutil.copyfile(files[0],Path('target')/(name+'.exe'))
else:
    values={'base':{},'next':{}}
    with (out/'pairs.log').open('w') as f:
        for i in range(20):
            for n in (['base','next'] if i%2==0 else ['next','base']):
                r=subprocess.run([Path('target')/(n+'.exe'),'--exact','effect_crop_cost','--nocapture'],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,timeout=120)
                print(i,n,r.stdout,file=f,flush=True)
                r.check_returncode()
                lines=re.findall(r'BENCH (\w+) (\d+) (\d+) (\d+)',r.stdout)
                assert [l[0] for l in lines]==['matte','plain'],r.stdout
                for label,area,a,b in lines:
                    values[n].setdefault(label,[]).append((int(a)+int(b))/2e6)
                print(i,n,lines,flush=True)
    (out/'samples.json').write_text(json.dumps(values,indent=2))
    for label in ('matte','plain'):
        a,b=[statistics.median(values[n][label]) for n in ('base','next')]
        print(label,a,b,100*(b/a-1))
