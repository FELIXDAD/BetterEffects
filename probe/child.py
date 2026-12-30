from pathlib import Path
import sys, subprocess as sp, os, time, runpy
if sys.stdin.buffer.read(1)!=b'1': sys.exit(96)
task=sys.argv[1]
if task=='exercise':
    if os.environ.get('GITHUB_ACTIONS')!='true': sys.exit(95)
    time.sleep(1.7)
    if not Path('photo.exe').exists(): sys.exit(0)
    task='photo'
if task=='photo':
    photo=str(Path('photo.exe').resolve())
    p=sp.run([photo,'--nocapture','--test-threads=1'],creationflags=sp.CREATE_NO_WINDOW,capture_output=True)
    msg=(p.stdout+p.stderr).decode('utf-8','replace')
    print(msg,flush=True)
    if os.environ.get('GITHUB_ACTIONS')=='true' and p.returncode==101 and ('Cannot read HEIC' in msg or 'No Mac reference' in msg): sys.exit(0)
    sys.exit(p.returncode)
if task=='encode':
    import shutil
    assert shutil.which('ffmpeg'), 'no FFmpeg tool'
    out=Path('chart').resolve()
    exe=out/'chart.exe'
    assert exe.is_file() and len(list((out/'source').glob('grain-*.png')))==50
    assert not any((out/name).exists() for name in ('default15.mp4','high40.mp4'))
    shutil.copyfile('measure_ffmpeg.py',out/'measure_ffmpeg.py')
    env=dict(os.environ,CHART=str(out),CHART_HW_ONLY='1',BAE_HOME=str(out/'home'))
    env.pop('CHART_SOFTWARE',None)
    for args in ([str(exe),'--nocapture'],[sys.executable,'-B','measure_ffmpeg.py','default15.mp4','high40.mp4']):
        start=time.monotonic()
        p=sp.run(args,cwd=out,env=env,creationflags=sp.CREATE_NO_WINDOW,capture_output=True)
        print((p.stdout+p.stderr).decode('utf-8','replace'),flush=True)
        print('code',p.returncode,'seconds',round(time.monotonic()-start,3),flush=True)
        if p.returncode: sys.exit(p.returncode)
    sys.exit(0)
if task in ('video','bokeh','roto','presence'):
    runpy.run_path(task+'.py',run_name='__main__')
else: sys.exit(94)
