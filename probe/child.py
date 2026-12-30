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
if task in ('video','bokeh','roto','presence'):
    runpy.run_path(task+'.py',run_name='__main__')
else: sys.exit(94)
