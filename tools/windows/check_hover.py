"""One real floating viewer. Compare rendered glyphs and the stored font independently."""
import os, sys, time
from PIL import ImageChops, ImageGrab
from bae_window import Bae, U, until, write
from docked_panel import own_windows
from guides_and_axes import result, comp_named
from use_mouse import Mouse, press

def exercise(d):
    b=d.bae
    h=d.hand
    h.frame=.6
    get=comp_named("Proof")+'var t=g.layer(1).property("ADBE Text Properties").property("ADBE Text Document");'
    assert result(d,'''var c=app.project.items.addComp("Proof",640,360,1,5,25);
var l=c.layers.addText("Wallace");l.name="Words";
l.property("Transform").property("Position").setValue([90,210]);
var a=l.property("ADBE Text Properties").property("ADBE Text Document");
var v=a.value; v.font="ArialMT";v.fontSize=88;a.setValue(v);
c.openInViewer();c.time=0;l.selected=true;"ready";''')=="ready"
    d.settle()
    h.click(d.layer("Words"))
    d.settle()
    before=result(d,get+'t.value.font;')
    print('font before',before,flush=True)
    left,top,_,bottom=d.rect('^Composition.*Panel Menu$')
    h.click((left-20,(top+bottom)/2),button='right')
    h.click(d.middle('^Undock Panel$'))
    w=until(lambda:own_windows(b),20,'detached viewer')[0]
    assert w!=b.window
    print('main and detached viewer HWND',b.window,w,flush=True)
    U.MoveWindow(w,233,150,1065,540,True)
    time.sleep(2.)
    once=d.panels.once
    d.panels.once=lambda:once()+d.inside(w)
    def still():
        d.settle(12)
        time.sleep(1.7)
    def glyphs():
        r,g,b=ImageGrab.grab((464,307,1072,575)).convert("RGB").split()
        return ImageChops.darker(ImageChops.darker(r,g),b).point(lambda n: 255 if n>165 else 0)
    def diff(a,b):
        return ImageChops.difference(a,b).histogram()[255]
    still()
    assert until(lambda:glyphs().histogram()[255]>1000,25,"visible text")
    base=glyphs()
    print('white pixels',base.histogram()[255])
    b.shot('initial')
    h.click(d.middle(r'^\(?(Full|Half|Third|Quarter)\)?$'))
    assert until(lambda:d.rects('^Quarter$'),15,'resolution')
    still()
    b.shot('resolution')
    h.click(d.layer('Words'))
    still()
    b.shot('outside')
    dismissed=not d.rects('^Quarter$')
    print("dismissed",dismissed,flush=True)
    if not dismissed:
        h.click(d.middle(r'^Quarter$'))
        still()
        base=glyphs()
    problems=[]
    for title, row, query in [('Set the font style',r'^Bold( M T| MT)?$',''),('Set the font family','^Bahnschrift$','bahn-sch')]:
        h.click(d.middle('^'+title+'$'))
        if query:
            assert until(lambda:d.rects('^Show Favorite Fonts Only$'),25,'font menu')
            write(query)
        assert until(lambda:d.rects(row),30,row),[n[0] for n in d.panels.read() if 'Bold' in n[0]]
        at=d.middle(row)
        h.go(at)
        until(lambda:diff(base,glyphs())>500,25,'hovered glyphs')
        still()
        shown=glyphs()
        b.shot('hover-'+title)
        hovering=result(d,get+'t.value.font;')
        press("Esc")
        still()
        b.shot('escaped-'+title)
        restored=diff(base,glyphs())
        print(title,'hovered pixels',diff(base,shown),'hover font',hovering,'escaped pixels',restored,flush=True)
        if not (hovering==before and diff(base,shown)>500 and restored<200): problems.append(title)
    h.click(d.middle('^Set the font style$'))
    h.click(d.middle(r'^Bold( M T| MT)?$'))
    still()
    selected=result(d,get+'t.value.font;')
    press("Ctrl+Z")
    still()
    print('commit',selected,'undo',result(d,get+'t.value.font;'),flush=True)
    assert 'Bold' in selected and result(d,get+'t.value.font;')==before
    assert not problems,problems
    assert dismissed,'popup survived press in main window'

exe,root=map(os.path.abspath,sys.argv[1:3])
os.environ.update(BAE_LANG="en",BAE_NATIVE_FLOATING="1")
os.makedirs(root,exist_ok=True)
b=Bae(exe,root,{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
try:
    until(b.endpoint,60,'endpoint')
    b.prepared()
    b.front()
    d=Mouse(b,os.path.join(root,"picture.png"))
    exercise(d)
except Exception:
    b.shot('failed')
    if 'd' in locals(): print([x for x in d.panels.read() if any(t in x[0] for t in ['font','Full','Quarter','Bold','Words','Panel Menu','Half'])][:42])
    raise
finally:
    b.process.kill()
    b.process.wait(timeout=20)
