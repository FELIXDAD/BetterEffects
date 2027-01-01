"""Reopen the runner's own mouse-drawn project on each side of the change."""
from pathlib import Path
import json
import os
import sys
import time

if os.name != 'nt' or os.getenv('GITHUB_ACTIONS') != 'true':
    raise SystemExit('Only for an unoccupied GitHub Windows runner.')

from bae_window import Bae, until, write, U
from press_keys import press

old, new, root = [Path(p).resolve() for p in sys.argv[1:]]
source = root / 'drawn.bae'
assert source.is_file()

def check(exe, stage, source, dest=None):
    out = root / stage
    out.mkdir()
    bae = Bae(str(exe), str(out), {'startup_repair.enable_home_screen': False})
    try:
        assert until(bae.endpoint, 90, 'endpoint')
        bae.prepared(100)
        bae.front()
        assert U.GetForegroundWindow() == bae.window
        print(stage, source.name, source.stat().st_size, flush=True)
        press('Ctrl+O')
        assert until(bae.dialog, 40, 'open project dialog')
        time.sleep(2)
        write(str(source))
        time.sleep(1)
        press('Enter')
        assert until(lambda: not bae.dialog(), 40, 'open dialog dismissed')
        def project():
            return bae.tool('script_run', source="app.project.file ? app.project.file.name : ''")
        assert until(lambda: source.name in project(), 60, 'project ' + source.name), project()
        print('opened', stage, project(), flush=True)
        def effect():
            fx = json.loads(bae.tool('prim_find', prim_type='Effect'))['matches']
            text = [bae.tool('prim_get', path=m['path']) for m in fx]
            return next((i for i in text if 'param:50010' in i and 'param:0000' in i), None)
        text = until(effect, 45, 'stored modes and strokes')
        assert text
        (out/'effect.txt').write_text(text, encoding='utf-8')
        bae.shot('reopened')
        if dest:
            res = bae.tool('script_run', source='app.project.save(new File(' + json.dumps(dest.as_posix()) + ')); "saved";')
            print('save result', res[:400], flush=True)
            assert until(lambda: dest.exists() and dest.stat().st_size>0, 60, 'saved by old build')
        return json.loads(text)
    finally:
        if bae.process.poll() is None:
            bae.shot('last')
            bae.process.kill()
            bae.process.wait(20)

def fields(x):
    if isinstance(x, dict):
        for k, v in x.items():
            if k in ('param:50010', 'param:0000'):
                yield k, v
            else:
                yield from fields(v)
    elif isinstance(x, list):
        for v in x:
            yield from fields(v)

through = root / 'through-old.bae'
original = dict(fields(json.loads((root / 'after.json').read_text(encoding='utf-8'))))
a = dict(fields(check(old, 'old', source, through)))
b = dict(fields(check(new, 'new', through)))
print('modes in original', original['param:50010'], flush=True)
assert len(a)==2 and original==a==b, (original,a,b)
print('0.2.18 -> 0.2.17 -> 0.2.18. Modes and strokes match.')
