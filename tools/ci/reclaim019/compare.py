"""Alternate paired release binaries. Keep every measurement even when it misses the limit."""
import threading,os,json,gzip,statistics,shutil,hashlib,subprocess as sp,sys,time
from pathlib import Path
kit=Path(__file__).resolve().parent
root=Path(os.environ['RUNNER_TEMP'])
out=root/'first'
data=root/'samples'
data.mkdir(exist_ok=True)
sample=Path('plugins/examples/composition-report')
plugins=data/'user20/plugins'
ids={f'com.example.launch-test-{n:02d}' for n in range(20)}
if not plugins.exists():
    for ident in sorted(ids):
        folder=plugins/ident
        shutil.copytree(sample,folder)
        p=folder/'bae-plugin.toml'
        p.write_text(p.read_text(encoding='utf-8').replace('com.example.composition-report',ident),encoding='utf-8')
os.environ.update(BAE_LANG='en',NO_COLOR='1',BAE_HOME=str(data/'empty'),HOME=str(data))
(data/'empty').mkdir(exist_ok=True)
aep=data/'effects.aep'
aep.write_bytes(gzip.open('crates/bae-interop-ae/tests/aep/t24.aep.gz').read())
assert aep.read_bytes().count(b'ADBE Effect Parade')==33
os.environ['MANY_AEP']=str(aep)
initial=max(Path('crates/bae-model/tests/versions').glob('*.bae'),key=lambda p:p.stat().st_size)
os.environ['BIG_BAE']=str(initial.absolute())
def run(exe,*args,input=None,env=None):
    start=time.perf_counter_ns()
    run=sp.run([exe,*map(str,args)],env=env,input=input,capture_output=True,timeout=240)
    t=time.perf_counter_ns()-start
    if run.returncode:
        print(run.stderr.decode(errors='replace')[-1800:])
        run.check_returncode()
    return t,run.stdout
def call(tool,args,n):
    return {'jsonrpc':'2.0','id':n,'method':'tools/call','params':{'name':tool,'arguments':args}}
first=[{'jsonrpc':'2.0','id':0,'method':'initialize','params':{'protocolVersion':'2025-11-25',
         'capabilities':{},'clientInfo':{'name':'speed','version':'1'}}},
         {'jsonrpc':'2.0','method':'notifications/initialized'}]
def talk(exe,project,calls,*more):
    text=''.join(json.dumps(m)+'\n' for m in first+calls)
    where=[project] if project.exists() else ['--create',project]
    ms,said=run(exe,'--safe-mode','mcp','--permission','any-layer',*more,*where,input=text.encode())
    rows=[json.loads(line) for line in said.splitlines() if line.strip()]
    assert len(rows)==len(calls)+1 and all('result' in r and not r['result'].get('isError') for r in rows),str(rows[-1:])[:200]
    return ms,rows
SCENE = """
(function () {
  var seed = 77 + %(n)d; function r() { seed = (seed * 16807) %% 2147483647; return seed / 2147483647; }
  var comp = app.project.items.addComp("C%(n)d", 1280, 720, 1, 10, 30);
  for (var i = 0; i < %(layers)d; i++) {
    var l = i %% 5 == 4 ? comp.layers.addText("Text " + i) : comp.layers.addSolid([r(), r(), r()], "S" + i, 40, 40, 1, 10);
    var t = l.property("ADBE Transform Group");
    var p = t.property("ADBE Position"), o = t.property("ADBE Opacity"), z = t.property("ADBE Rotate Z");
    for (var k = 0; k < 6; k++) { p.setValueAtTime(k * 1.5, [r() * 1280, r() * 720]); o.setValueAtTime(k * 1.5, 30 + r() * 70); }
    if (i %% 4 == 0) z.expression = "time * 40 + index"; else { z.setValueAtTime(0, 0); z.setValueAtTime(9, r() * 720); }
    if (i %% 6 == 0) l.property("ADBE Effect Parade").addProperty("ADBE Gaussian Blur 2").property(1).setValue(4);
  }
  return comp.numLayers;
}())
"""
def scene(exe):
    project=data/'big.bae'
    if not project.exists():
        for n in range(4):
            code=SCENE % dict(n=n,layers=250)
            _,said=talk(exe,project,[call('script_run',{'source':code},1)])
            obj=json.loads(said[-1]['result']['content'][0]['text'])
            assert obj['output']['result']==250, str(obj)[:100]
    return project
def desktop(exe):
    # The window prints this line only after its first successful present.
    # Measure from process start, including startup discovery but excluding shutdown.
    log=data/'desktop-errors.log'
    with log.open('wb') as err:
        start=time.perf_counter_ns()
        with sp.Popen([exe,'--smoke-test','1'],stdout=sp.PIPE,stderr=err,
                      env=dict(os.environ,BAE_HOME=str(data/'user20'))) as app:
            deadline=threading.Timer(120,app.kill)
            deadline.start()
            try:
                for line in app.stdout:
                    if b'smoke test passed: 1 frames' in line:
                        elapsed=time.perf_counter_ns()-start
                        assert b'(0 offscreen)' in line, line
                        assert app.wait(timeout=45)==0
                        return {'first_present20':elapsed}
            finally:
                deadline.cancel()
                if app.poll() is None:app.kill()
    raise RuntimeError(log.read_bytes()[-1400:])
def trial(v,mode):
    exe=kit/f'{v}.exe'
    if mode=='desktop':return desktop(exe)
    if mode=='startup':
        values={}
        for count in (0,20):
            home=data/('user20' if count else 'empty')
            t,said=run(exe,'plugin','list','--json',env=dict(os.environ,BAE_HOME=str(home)))
            loaded=[p for p in json.loads(said)['plugins'] if p['id'] in ids and p['status']=='loaded']
            assert len(loaded)==count
            values[f'startup{count}']=t
        return values
    if mode=='mcp':
        calls=[call('comp_create',{'name':f'N{i}','width':100,'height':100},i+1) for i in range(200)]
        t,_=talk(exe,scene(kit/'base.exe'),calls,'--no-autosave')
        return {'commands200':t}
    _,text=run(kit/f'{v}-probe.exe',mode)
    values={a:int(b) for a,b in (line.split() for line in text.decode().splitlines())}
    assert values
    return values
def compare(before,after,mode):
    # Warm file caches and system libraries, then balance AB and BA.
    trial(before,mode)
    trial(after,mode)
    runs=[]
    for i in range(20):
        order=[before,after] if i%2==0 else [after,before]
        runs.append({v:trial(v,mode) for v in order})
    metrics={}
    for key in runs[0][before]:
        a,b=[statistics.median(r[v][key] for r in runs) for v in [before,after]]
        metrics[key]={'before_ns':a,'after_ns':b,'change_pct':100*(b/a-1),
          'paired_median_pct':100*statistics.median(r[after][key]/r[before][key]-1 for r in runs)}
    print(before,after,mode,metrics)
    path=out/f'{before}-{after}-{mode}.json'
    path.write_text(json.dumps(dict(metrics=metrics,runs=runs),indent=2))
    return metrics
before,after,*modes=sys.argv[1:]
errors=[]
for mode in modes:
    try:
        metrics=compare(before,after,mode)
        if mode=='effects' and after=='manifest':
            if any(row['change_pct']>1.0 for row in metrics.values()):
                with open(os.environ['GITHUB_ENV'],'a') as f: print('RECHECK=1',file=f)
    except Exception as e:
        print('::error::',mode,repr(e))
        errors.append(mode)
assert not errors,errors
