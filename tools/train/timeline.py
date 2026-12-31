"""Measure the boundaries of render_offscreen in the three unmodified packages.
The source has a per-frame Instant, but the release build prints only the sum.
Use the PDB line locations for the start and end of the frame loop and final
queue wait. Collect wall time at those points without inserting log statements.
"""
import json, os, re, sys, time, subprocess, hashlib, zipfile, shutil
from pathlib import Path
if 'gdb' in sys.modules:
    import gdb
    gdb.execute("set python print-stack full")
    stamps=[]
    class Mark(gdb.Breakpoint):
        def __init__(self, address, label):
            super().__init__('*'+hex(address),internal=True)
            self.label=label
            self.silent=True
        def stop(self):
            stamps.append((self.label,time.perf_counter_ns()))
            return False
    for cmd in ['set pagination off','set confirm off','set print thread-events off',
                'set auto-solib-add off',
                'set args --headless --smoke-test 30','starti']:
        print('Timing command:',cmd,flush=True)
        gdb.execute(cmd)
    inferior=gdb.selected_inferior()
    assert inferior.pid>0
    base=int(subprocess.check_output(['powershell.exe','-NoProfile','-NonInteractive','-Command',
        '(Get-Process -Id '+str(inferior.pid)+').MainModule.BaseAddress.ToInt64()'],text=True).strip())
    assert base>0
    timers=json.loads(os.environ['FRAME_POINTS'])
    points=[Mark(base+0x1000+i,key) for key,i in timers.items()]
    gdb.execute('continue')
    Path(os.environ['TIMES_FILE']).write_text(json.dumps(stamps))
else:
    me=Path(__file__).resolve()
    all_runs=json.loads(me.with_name('markers.json').read_text())
    out=Path('timings').resolve()
    out.mkdir()
    def sha(b):return hashlib.sha256(b).hexdigest()
    for v,rec in all_runs.items():
        path,=Path('zips',v).rglob('BAE-*-x86_64-windows.zip')
        assert sha(path.read_bytes())==rec['archive']
        folder=Path('programs',v).resolve()
        with zipfile.ZipFile(path) as a:a.extractall(folder)
        exe,=folder.rglob('bae.exe')
        assert sha(exe.read_bytes())==rec['exe']
        rec['path']=exe
        print(v,rec['archive'],rec['exe'],flush=True)
    (out/'points.json').write_bytes(me.with_name('markers.json').read_bytes())
    summary=[]
    for j,v in enumerate(['015','392','393','393','392','015']):
        rec=all_runs[v]
        prefix=f'{j+1}-{v}'
        raw=out/(prefix+'.json')
        t=rec['timers']
        assert len(t)==8 and t[1][1].endswith('Instant::now') and t[5][1].endswith('wait_idle') and t[6][1].endswith('Instant::elapsed')
        places={'begin':t[1][0],'wait':t[5][0],'done':t[6][0]}
        home=Path('isolated',prefix).resolve()
        home.mkdir(parents=True)
        env=dict(os.environ,BAE_HOME=str(home),BAE_GPU_VALIDATION='0',BAE_SMOKE_SIZE='3840x2160',
                 BAE_SMOKE_SCALE='1',FRAME_POINTS=json.dumps(places),TIMES_FILE=str(raw))
        result=subprocess.run([sys.argv[1],'-nx','-q','-batch','-x',str(me),str(rec['path'])],env=env,
            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=420)
        (out/(prefix+'.log')).write_bytes(result.stdout)
        log=result.stdout.decode('utf-8','replace')
        print(prefix,log[-1800:],flush=True)
        result.check_returncode()
        points=json.loads(raw.read_text())
        assert [x for x,y in points]==['begin']*30+['wait','done'],[x for x,y in points]
        times=[(p[1]-q[1])/1e6 for p,q in zip(points[1:],points)]
        match=re.search(r'smoke test passed: 30 frames 3840.?.?2160 offscreen in ([\d.]+) ms .*? on (.*)',log)
        assert match and 'Microsoft Basic Render Driver' in match[2],log[-500:]
        row=dict(label=v,order=j+1,device=match[2].strip(),total_ms=float(match[1]),frame_ms=times[:30],wait_ms=times[-1])
        row['difference_ms']=row['total_ms']-sum(times)
        print(prefix,'first',round(times[0],3),'remaining',round(sum(times[1:30]),3),'wait',round(times[-1],3),'delta',round(row['difference_ms'],3),flush=True)
        summary.append(row)
        (out/'summary.json').write_text(json.dumps(summary,indent=2))
    assert len(set(r['device'] for r in summary))==1
