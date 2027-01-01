"""Read the color of a control from five separate clicks on an isolated Windows desktop."""
import os, shutil, sys, time
from pathlib import Path
from PIL import Image, ImageGrab
from bae_window import Bae, Results, until
from plugin_asks import NAME, EFFECT, bar, button, windows_called
from use_mouse import Mouse, picked
assert os.environ['GITHUB_ACTIONS']=='true' and sys.platform=='win32'
exe,project,plugin,out=[Path(x).resolve() for x in sys.argv[1:]]
plugins=out/'Plug-ins'
plugins.mkdir(parents=True)
shutil.copy(plugin,plugins/'asks_first.aex')
log=out/'probe.log'
picture=out/'picture.png'
Image.new("RGB",(120,90),(0,160,160)).save(picture)
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins),BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_TEST_ASKS=str(log))
def samples():
    return [l.partition(" probe ")[2].split() for l in log.read_text().splitlines() if ' probe ' in l] if log.exists() else []
results=Results()
bae=Bae(str(exe),str(out),{"previews.cache_frames_when_idle":False},"info")
try:
    until(bae.endpoint,60,'endpoint')
    bae.prepared()
    bae.front()
    d=Mouse(bae,str(picture))
    d.open(str(project))
    bae.front()
    d.scene()
    until(lambda:d.rects("“Blue” · Duration Bar$"),30,'layer in the Timeline')
    d.ready(picked("Blue"))
    d.menu("Effect","BAE",EFFECT)
    box=until(lambda:windows_called(NAME),30,"options")
    d.hand.click(button(box[0],"OK"))
    until(lambda:not windows_called(NAME),12,"close options")
    d.settle()
    d.ready(picked("Blue"))
    at=until(bar,20,'custom control')
    bae.shot("orange")
    x,y=(at[0]+at[2])//2,(at[1]+at[3])//2
    print('control',at,'expected global',x,y,flush=True)
    ref=ImageGrab.grab().convert('RGB').getpixel((x,y))
    assert ref[0]>249 and abs(ref[1]-128)<=6 and ref[2]<6,ref
    for i in range(5):
        d.hand.click((x,y))
        until(lambda:len(samples())>i,12,"pixel")
        line=samples()[i]
        print('probe',line,flush=True)
        index,rc,code,h,v,r,g,b,a=map(int,line)
        results.add(index==i and rc==0,f'event {i}')
        if i==4:
            results.add(code==515 and (r,g,b,a)==(0,0,0,0),"outside is refused with a cleared result")
        else:
            results.add(abs(h-x)<=1 and abs(v-y)<=1,f'global point {h} {v}')
            results.add(code==0 and a==255 and max(abs(c-d) for c,d in zip(ref,(r,g,b)))<=1,f'{ref} vs {r} {g} {b} {a}')
        time.sleep(0.7)
    results.add(len(samples())==5 and bae.process.poll() is None,"five answers, window still open")
    results.end(bae)
except Exception:
    bae.shot("exception")
    bae.process.kill()
    raise
