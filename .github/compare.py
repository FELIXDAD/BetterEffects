"""Compare uncropped RGBA at a fixed frame. Missing or ineffective appearance controls fail."""
import os, subprocess, sys
from pathlib import Path
from hashlib import sha256
from struct import unpack_from

def pixels(path, scale):
    bmp = path.read_bytes()
    w, h = 1600*scale, 900*scale
    assert bmp[:2] == b'BM' and len(bmp) == 54+4*w*h
    assert unpack_from('<IIiiHHI', bmp, 10) == (54, 40, w, -h, 1, 32, 0), path
    out = bmp[54:]
    assert max(out[::4]) - min(out[::4]) > 50, ('empty screenshot',path)
    return out
def capture(binary, output):
    output = Path(output)
    output.mkdir(parents=True,exist_ok=True)
    for scale in [1,2]:
        seen=set()
        for theme in ['darkest','dark','light']:
            path = output / f'{theme}-{scale}.bmp'
            env=dict(os.environ, BAE_SMOKE_DEMO='1',BAE_SMOKE_APPEARANCE=theme,
                 BAE_SMOKE_SCALE=str(scale),BAE_SMOKE_SIZE='1600x900',BAE_SMOKE_SKIN='adobe',
                 BAE_SMOKE_INVOKE='smoke.time{"frame":42}', BAE_SMOKE_FIXED_TIME='1',
                 BAE_SMOKE_SCREENSHOT=str(path.resolve()))
            subprocess.run([str(Path(binary).resolve()),'--headless','--smoke-test','12'],env=env,check=True)
            seen.add(sha256(pixels(path,scale)).digest())
        assert len(seen)==3, ('identical brightness settings',scale)
def compare(before,after):
    failed=False
    for theme in ['darkest','dark','light']:
        for scale in [1,2]:
            name=f'{theme}-{scale}.bmp'
            a,b=(pixels(Path(d)/name,scale) for d in [before,after])
            count=0
            maxima=[0]*4
            if a!=b:
                for i,(l,r) in enumerate(zip(memoryview(a).cast('I'),memoryview(b).cast('I'))):
                    if l!=r:
                        count+=1
                        for k in range(4):
                            off=4*i+k
                            maxima[k]=max(maxima[k],abs(a[off]-b[off]))
            print('PIXELS',after,name,count,max(maxima),'BGRA',maxima,flush=True)
            failed |= count!=0 or max(maxima)!=0
    assert not failed
if __name__=='__main__':
    {'capture':capture,'compare':compare}[sys.argv[1]](*sys.argv[2:])
