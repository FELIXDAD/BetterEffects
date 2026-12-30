"""lag.py bae.exe out project.aep: after a number is typed and after a script, how long until the window shows it, with the mouse still; and does it need the mouse to move?"""
import os,sys,time
sys.path.insert(0,os.path.join(os.path.dirname(os.path.abspath(__file__)),'walk')); sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from PIL import Image,ImageChops,ImageGrab
from bae_window import Bae,Results,until,write
from press_keys import Panels
from use_mouse import FIND,TIMELINE,Mouse,U,press
exe,out,project=(os.path.abspath(a) for a in sys.argv[1:4]); os.makedirs(out,exist_ok=True); picture=os.path.join(out,'picture.png'); Image.new('RGB',(120,90),(255,140,0)).save(picture)
b=Bae(exe,out,{"previews.cache_frames_when_idle":False}); until(b.endpoint,60,'endpoint'); b.prepared(); b.front(); d=Mouse(b,picture); d.open(project); b.front(); d.scene(); until(lambda: d.rects("“Blue” · Duration Bar$"),30,'layer'); d.ready(); d.pace()
def parts():
    s=ImageGrab.grab().convert('RGB'); return {'viewer':s.crop((330,130,1580,700)),'timeline':s.crop((0,780,540,1020)),'properties':s.crop((1605,150,1915,700))}
def watch(what,do,seconds=6):
    before=parts(); t=time.time(); do(); seen={k:[] for k in before}; last=before
    while time.time()-t<seconds:
        now=parts()
        for k in now:
            if ImageChops.difference(now[k],last[k]).getbbox(): seen[k].append(round(time.time()-t,2))
        last=now; time.sleep(.04)
    b.shot(what+' still'); x=U.GetSystemMetrics(0)//2; d.hand.go((x+40,400)); d.hand.go((x,404)); time.sleep(1.5); after=parts(); b.shot(what+' moved')
    print('LAG',what,'| changed at',seen,'| changed again once the mouse moved:',{k:bool(ImageChops.difference(after[k],last[k]).point(lambda v:255 if v>40 else 0).getbbox()) for k in after},flush=True)
d.ready('c.layer("Blue").selected = true'); d.settle()
at=d.number("Blue","T","Opacity"); d.hand.click(at); d.settle(); press("Ctrl+A"); write("20"); watch('typed 20',lambda: press("Enter"))
d.hand.click(at); d.settle(); press("Ctrl+A"); write("90"); watch('typed 90',lambda: press("Enter"))
F=FIND.split("\n")[0]
watch('script opacity 30',lambda: d.script(F+' c.layer("Blue").opacity.setValue(30); 1'))
T=F+' var t=c.layer("Words").property("ADBE Text Properties").property("ADBE Text Document"), v=t.value; '
watch('script text large',lambda: d.script(T+'v.fontSize=90; t.setValue(v); 1')); watch('script text small',lambda: d.script(T+'v.fontSize=30; t.setValue(v); 1')); watch('undo',lambda: press("Ctrl+Z"))
b.process.kill()
