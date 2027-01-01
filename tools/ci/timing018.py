from pathlib import Path
import os,json,statistics,shutil,subprocess as sp,time
kit = Path(__file__).resolve().parent
sample = Path('plugins/examples/composition-report')
destination = kit.parent / 'sizes' / 'timing'
destination.mkdir(parents=True,exist_ok=True)
variants = [name for name in ['base','ready','full'] if (kit/(name+'.exe')).is_file()]
assert 'base' in variants and len(variants) >= 2
homes = {n: kit/('home-'+str(n)) for n in [0,20]}
expected=set()
for n,home in homes.items():
    directory = home/'plugins'
    directory.mkdir(parents=True,exist_ok=True)
    for i in range(n):
        ident = f'com.example.launch-test-{i:02d}'
        expected.add(ident)
        plugin = directory/ident
        shutil.copytree(sample,plugin)
        p = plugin/'bae-plugin.toml'
        text = p.read_text(encoding='utf-8')
        assert 'com.example.composition-report' in text
        p.write_text(text.replace('com.example.composition-report',ident),encoding='utf-8')
def trial(label,n,mode):
    env = dict(os.environ, BAE_HOME=str(homes[n]))
    if mode=='scan':
        out=sp.check_output([kit/(label+'-scan.exe'),homes[n]/'plugins',str(n)],env=env,text=True)
        return int(out.strip().splitlines()[-1])/1e6
    start=time.perf_counter_ns()
    run=sp.run([kit/(label+'.exe'),'plugin','list','--json'],env=env,capture_output=True,timeout=60)
    ms=(time.perf_counter_ns()-start)/1e6
    if run.returncode:
        print(run.stderr.decode(errors='replace')[-1000:])
        run.check_returncode()
    rows=json.loads(run.stdout)['plugins']
    our=[r for r in rows if r['id'] in expected]
    assert len(our)==n and all(r['status']=='loaded' for r in our),our[:1]
    return ms
def compare(mode):
    rows={label:{n:[] for n in homes} for label in variants}
    # Each variant sees the same number of files. Rotate the first variant across trials.
    for j in range(3):
        for label in variants[j:]+variants[:j]:
            for n in ([20,0] if j==1 else [0,20]):
                elapsed=trial(label,n,mode)
                rows[label][n].append(elapsed)
                print(mode,j,label,n,elapsed)
    for label,row in rows.items():
        row['median20']=statistics.median(row[20])
        row['median0']=statistics.median(row[0])
        row['added']=row['median20']-row['median0']
        row['change20']=row['median20']-rows['base']['median20']
        row['added_change']=row['added']-rows['base']['added']
    (destination/(mode+'.json')).write_text(json.dumps(rows,indent=2))
if all((kit/(name+'-scan.exe')).is_file() for name in variants):
    compare('scan')
compare('startup')
