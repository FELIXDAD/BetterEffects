from pathlib import Path
import os,json,subprocess as sp,psutil,sys,time
label=sys.argv[1]
r=Path("results")
r.mkdir(exist_ok=True)
with (r/(label+'-build.txt')).open('wb') as log:
    sp.run(['cargo','build','--release','--locked','-p','bae-aex-runner','--example','takes_memory'],stderr=log,check=True)
    data=sp.check_output(['cargo','test','--release','--locked','-p','bae-aex-runner','--test','focused_probe','--no-run','--message-format=json-render-diagnostics'],stderr=log,text=True)
exe=next(d['executable'] for d in map(json.loads,data.splitlines()) if d.get('executable') and d['target']['name']=='focused_probe')
for mode in ('pair','half','slice','read24','write24'):
  for w in (1920,3840):
    dst=r/(label+'-'+mode+'-'+str(w)+'.txt')
    with dst.open('wb') as log:
        proc=sp.Popen([exe,'sample','--nocapture','--test-threads=1'],stdout=log,stderr=sp.STDOUT,env=dict(os.environ,LABEL=label,WIDTH=str(w),MODE=mode,BAE_HOME=str((r/(label+mode+str(w))).absolute())))
        peak=0
        private=0
        family=psutil.Process(proc.pid)
        while proc.poll() is None:
            try:
                mem=[p.memory_info() for p in [family]+family.children(recursive=True)]
                peak=max(peak,sum(m.rss for m in mem))
                private=max(private,sum(getattr(m,'private',0) for m in mem))
            except psutil.Error: pass
            time.sleep(.01)
        print('peak_sum_rss',peak,'peak_private',private,flush=True)
        log.write(f'peak_sum_rss={peak} peak_private={private}\n'.encode())
    print(dst.read_text(encoding='utf-8',errors='replace')[-2400:])
    if proc.returncode: raise SystemExit(proc.returncode)
