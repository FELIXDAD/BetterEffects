"""Measure every pixel and channel of the six fixed demo frames."""
import json, os, struct, subprocess, sys
from pathlib import Path

def read(path, scale):
    raw=path.read_bytes()
    assert raw[:2]==b'BM' and struct.unpack_from('<H',raw,28)[0]==32
    offset=struct.unpack_from('<I',raw,10)[0]
    width,height=struct.unpack_from('<ii',raw,18)
    assert (width,height)==(1440*scale,-900*scale), (path,width,height)
    pixels=raw[offset:]
    assert len(pixels)==-4*width*height and len(set(pixels[::4]))>10
    return pixels

def compare(a,b):
    if a==b:
        return 0,0
    assert len(a)==len(b)
    diff=sum(x!=y for x,y in zip(memoryview(a).cast('I'), memoryview(b).cast('I')))
    return diff, max(abs(x-y) for x,y in zip(a,b))

def run(exe,name,root):
    for scale in [1,2]:
        for key in ['darkest','dark','light']:
            path=root/f'{name}-{key}-{scale}.bmp'
            env=dict(os.environ, BAE_SMOKE_DEMO='1', BAE_SMOKE_FIXED_TIME='1',
                BAE_SMOKE_SCALE=str(scale),BAE_SMOKE_APPEARANCE=key,
                BAE_SMOKE_SIZE='1440x900',BAE_SMOKE_SKIN='adobe',BAE_SMOKE_SCREENSHOT=str(path))
            subprocess.run([exe,'--headless','--smoke-test','12'],check=True,env=env,timeout=140)
            actual=read(path,scale)
            if name=='base':
                if key!='darkest':
                    assert actual!=read(root/f'base-darkest-{scale}.bmp',scale)
                continue
            reference=read(root/f'base-{key}-{scale}.bmp',scale)
            count,mx=compare(reference,actual)
            print(name,key,scale,'different pixels',count,'max channel delta',mx,flush=True)
            with (root/'frames.jsonl').open('a') as out:
                print(json.dumps(dict(candidate=name,appearance=key,scale=scale,pixels=count,max_delta=mx)),file=out)
            if count==0:
                path.unlink()

if __name__=='__main__':
    root=Path(sys.argv[1])
    root.mkdir(exist_ok=True,parents=True)
    for name in sys.argv[2:]:
        run(str((root.parent/(name+('.exe' if os.name=='nt' else ''))).resolve()),name,root)
    rows=[json.loads(line) for line in (root/'frames.jsonl').read_text().splitlines()]
    assert len(rows)==6*(len(sys.argv)-3) and not any(r['pixels'] or r['max_delta'] for r in rows)
