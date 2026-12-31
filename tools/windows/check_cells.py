"""Read the actual desktop at two DPI settings on an isolated CI machine."""
import ctypes as C
import os, sys, time
from bae_window import Bae, U, until
from change_scale import scale
from guides_and_axes import result
from use_mouse import Mouse, press
from PIL import ImageGrab
exe, root = map(os.path.abspath,sys.argv[1:3])
os.environ['BAE_LANG']='zh'
U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
sys.stdout.reconfigure(encoding='utf-8')
def run(pct):
    scale(pct)
    time.sleep(3)
    folder=os.path.join(root,str(pct))
    os.makedirs(folder,exist_ok=True)
    b=Bae(exe,folder,{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,60,'endpoint')
        b.prepared()
        b.front()
        d=Mouse(b,os.path.join(folder,'picture.png'))
        d.hand.frame=.5
        assert abs(b.scale()-pct*.01)<.02,b.scale()
        print('scale',pct,result(d,'var t=app.project.items.addComp("标尺",640,360,1,6,25);t.openInViewer(); "ready";'))
        d.settle()
        a,y,z,bot=d.rect('^时间图表$')
        width=z-a-14*b.scale()
        for target in ([10,25,50] if pct==100 else [10,25,50,63]):
            n=int(width/target)
            title='帧格 '+str(target)
            code='''var c=app.project.items.addComp("%s",640,360,1,%d/25,25);
var l=c.layers.addSolid([.08,.18,.27],"背景",640,360,1);
var k=c.layers.addSolid([.95,.58,.24],"方块",126,126,1);
var q=k.transform.position;
q.setValueAtTime(%d/25,[192,180]); q.setValueAtTime(%d/25,[448,180]);
k.transform.opacity.setValueAtTime(%d/25,70); k.transform.opacity.setValueAtTime(%d/25,100);
var j=c.layers.addSolid([.12,.65,.76],"色条",460,12,1);
j.transform.position.setValue([320,298]);j.inPoint=2/25;j.outPoint=%d/25;
c.openInViewer();c.time=%d/25;"ready";'''%(title,n,n//2-3,n//2+3,n//2-2,n//2+1,n-2,n//2)
            assert result(d,code)=='ready'
            d.settle()
            d.hand.click(d.middle('^图层 .*“方块”$'))
            d.settle()
            press('U')
            d.hand.go((900,480))
            d.settle(12)
            time.sleep(2.)
            b.shot('frame-'+str(target))
            im=ImageGrab.grab()
            line = [im.getpixel((x,bot-27))[:3] for x in range(a,z)]
            lit=[i for i,(r,g,blue) in enumerate(line) if abs(r-77)<=2 and r==g==blue]
            print(pct,target,width/n,n,len(lit),sorted(set(line))[:12],flush=True)
            assert im.size==(1920,1080)
    except Exception:
        b.shot('error')
        print([i for i in d.panels.read() if any(k in i[0] for k in ['图表','方块','标尺','图层'])][:32])
        raise
    finally:
        b.process.kill()
        b.process.wait(timeout=20)
was=scale()
try:
    for pct in [100,125]:run(pct)
finally:
    scale(was)
