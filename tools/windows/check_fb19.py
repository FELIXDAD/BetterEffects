"""Synthetic solid, two independent HWNDs and real mouse input on an idle CI desktop."""
import os,sys,time,traceback
from PIL import ImageChops, ImageGrab
from bae_window import Bae, U, until
from docked_panel import own_windows
from guides_and_axes import result, comp_named
from use_mouse import Mouse, press, TIMELINE

exe,out = map(os.path.abspath,sys.argv[1:3])
old = '--before' in sys.argv
os.environ.update(BAE_LANG='en',BAE_NATIVE_FLOATING='1')
sys.stdout.reconfigure(encoding="utf-8", errors="replace")

def run(name):
    folder=os.path.join(out,name)
    os.makedirs(folder,exist_ok=True)
    b=Bae(exe,folder,{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,60,'endpoint')
        b.prepared()
        b.front()
        d=Mouse(b,os.path.join(folder,'picture.png'))
        h=d.hand
        h.frame=.45
        three=name in ['Composition','Timeline']
        config='l.threeDLayer=true;' if three else 'l.transform.rotation.setValue(355);'
        assert result(d,'''\nvar c=app.project.items.addComp("Check",640,360,1,5,25);
var l=c.layers.addSolid([0,1,0],"Card",340,130,1);
'''+config+'c.openInViewer(); c.time=0; "made";')=='made'
        until(lambda:d.rects('^Layer 1 .*Card'),30,'Card')
        d.settle()
        if name=='menu':
            graph=next(iter(d.rects('^Time Graph$')),d.part((610,800,1540,1000)))
            print('graph',graph)
            spots=[(graph[0]+45,graph[3]-70),(graph[2]-350,graph[3]-70)]
            positions=[]
            for i,point in enumerate(spots):
                h.click(point,button='right')
                d.settle(12)
                time.sleep(3.)
                found=d.rects('^Composition Settings')
                b.shot('first' if not i else 'second')
                print(name,i,point,found)
                positions.append(found[0][0] if found else None)
            press("Esc")
            d.settle()
            assert not d.rects('^Composition Settings')
            if not old:
                assert None not in positions and positions[1]>positions[0]+80,positions
            return
        label=('Y Rotation' if three else 'Rotation')+' · Degrees$'
        d.show('Card','R',label)
        d.settle()
        if three:
            left,top,_,bottom=d.rect('^'+name+'.*Panel Menu$')
            h.click((left-20,(top+bottom)/2),button='right')
            h.click(d.middle('^Undock Panel$'))
            win=until(lambda:own_windows(b),20,'detached '+name)[0]
            assert b.window!=win
            print(name,'main and panel HWND',b.window,win,flush=True)
            box=(168,670,1370,330) if name=='Timeline' else (233,150,1065,540)
            U.MoveWindow(win,*box,True)
            time.sleep(2.)
            once=d.panels.once
            d.panels.once=lambda:once()+d.inside(win)
            d.settle()
        def green():
            r,g,b=ImageGrab.grab().convert('RGB').split()
            return sum(ImageChops.subtract(g,ImageChops.lighter(r,b)).histogram()[150:])
        prop='yRotation' if three else 'rotation'
        def value():
            return float(result(d,comp_named('Check')+'String(g.layer(1).transform.'+prop+'.value);'))
        start=value()
        x,y=d.middle('“Card” · '+label, None if name=='Timeline' else TIMELINE)
        dx=60 if three else 20
        assert until(lambda:green()>2000,25,"visible card")
        time.sleep(2.)
        base=green()
        b.shot('start')
        h.go((x,y))
        h.press()
        try:
            time.sleep(.8)
            h.go((x+7,y))
            time.sleep(3.)
            h.go((x+dx,y))
            # Wait through software-rendered frames with the button still down.
            if three:
                projected=until(lambda:.28*base<green()<.72*base,30,'held projection')
            else:
                time.sleep(6.)
            time.sleep(2.)
            held=green()
            b.shot('held')
        finally:
            h.release()
        d.settle(12)
        done=value()
        time.sleep(3.)
        end=green()
        b.shot('released')
        press('Ctrl+Z')
        d.settle()
        undo=value()
        print(name,(x,y),'degrees',start,done,undo,'green pixels',base,held,end,flush=True)
        if not old:
            assert abs(done-start-dx)<2 and undo==start
            if three:
                assert projected and base>2000 and end<.77*base and abs(end-held)<.1*base,(base,held,end)
    except Exception:
        b.shot('failed')
        if 'd' in locals():
            print([n for n in d.panels.read() if any(k in n[0] for k in ['Rotation','Check','Time Graph','Panel Menu','Composition Settings'])][:55])
        raise
    finally:
        b.process.kill()
        b.process.wait(timeout=20)

bad=[]
for case in ['angle','menu','Timeline','Composition']:
    try:
        run(case)
    except Exception:
        traceback.print_exc()
        bad.append(case)
if bad:
    raise RuntimeError(bad)
