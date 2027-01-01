"""Reopen the runner's own mouse-drawn project on each side of the change."""
from pathlib import Path
import json
import os
import sys
import time

if os.name != 'nt' or os.getenv('GITHUB_ACTIONS') != 'true':
    raise SystemExit('Only for an unoccupied GitHub Windows runner.')

from bae_window import Bae, until

old, new, root = [Path(p).resolve() for p in sys.argv[1:]]
source = root / 'drawn.bae'
assert source.is_file()

def check(exe, stage, source, dest=None):
    out = root / stage
    out.mkdir()
    bae = Bae(str(exe), str(out), {'startup_repair.enable_home_screen': False})
    try:
        assert until(bae.endpoint, 90, 'endpoint')
        assert 'opened' in bae.tool('script_run', source='app.open(new File(' + json.dumps(source.as_posix()) + ')); "opened";')
        def effect():
            fx = json.loads(bae.tool('prim_find', prim_type='Effect'))['matches']
            text = [bae.tool('prim_get', path=m['path']) for m in fx]
            return next((i for i in text if 'param:50010' in i and 'param:0000' in i), None)
        text = until(effect, 45, 'stored modes and strokes')
        assert text
        (out/'effect.txt').write_text(text, encoding='utf-8')
        bae.shot('reopened')
        if dest:
            assert 'saved' in bae.tool('script_run', source='app.project.save(new File(' + json.dumps(dest.as_posix()) + ')); "saved";')
            assert until(lambda: dest.exists() and dest.stat().st_size>0, 60, 'saved by old build')
        return json.loads(text)
    finally:
        if bae.process.poll() is None:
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
a = dict(fields(check(old, 'old', source, through)))
b = dict(fields(check(new, 'new', through)))
assert len(a)==2 and a==b, (a,b)
print('0.2.18 -> 0.2.17 -> 0.2.18. Modes and strokes match.')
