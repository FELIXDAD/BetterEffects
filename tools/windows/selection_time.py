"""Windows CI only. Send real shortcuts, inspect both the cut boundary and the selected half."""
import os,sys,time,json,traceback
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae,U,until
from use_mouse import Mouse,press
from guides_and_axes import comp_named,result

ROOT=Path(sys.argv[2]).resolve()
ROOT.mkdir(exist_ok=True,parents=True)
b=Bae(os.path.abspath(sys.argv[1]),str(ROOT),{"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False})
assert until(b.endpoint,90,"endpoint")
b.prepared()
b.front()
d=Mouse(b,str(ROOT/"view.png"))
d.hand.frame=.24
read=comp_named("KEYS")
def shot(label):
    time.sleep(8)
    ImageGrab.grab((0,720,1500,1032)).save(ROOT/(label+".png"))
def flush():
    for _ in range(3):d.selection()
    time.sleep(.15)
def check():
    assert U.GetForegroundWindow()==b.window
    return str(result(d,read+'''var s=[];for(var i=1;i<=g.numLayers;i++){var a=g.layer(i);s.push([a.name,Math.round(a.inPoint*25),Math.round(a.outPoint*25),a.selected].join(":"));}s.join(",");'''))
def split():
    assert "made" in d.script('''var c=app.project.items.addComp("KEYS",480,300,1,20,25);
    var a=c.layers.addSolid([.48,.5,.5],"Ink",220,150,1);
    c.openInViewer();a.selected=true;"made";''')
    d.settle(3)
    d.hand.click(d.tab("timeline"))
    d.hand.click(d.layer("Ink"))
    d.settle(2)
    for mode in ["immediate","successive"]:
        for i in range(50):
            cut=400-i-(50 if mode=="successive" else 0)
            s=result(d,read+f'g.time={cut}/25;var a=g.layer(1);a.selected=true;'+('a.property("ADBE Transform Group").property("ADBE Opacity").selected=true;' if i%2 else '')+'"set";')
            assert s=="set",s
            flush()
            if i<2:print(mode,"before",check(),d.selection()[:360])
            assert U.GetForegroundWindow()==b.window
            press("Ctrl+Shift+D")
            if mode=="successive":
                flush()
                state=check()
                assert len(state.split(","))==2 and f":{cut}:" in state.split(",")[0] and state.split(",")[0].endswith("true"),state
                if i==0:shot("split-selected")
            press("Delete")
            flush()
            after=check()
            print(mode,i+1,cut,after,flush=True)
            assert after==f"Ink:0:{cut}:false",after
        shot("delete-"+mode)
def timing():
    read=comp_named("STRETCH")
    assert "set" in d.script('''var g=app.project.items.addComp("STRETCH",480,300,1,20,25);
    var a=g.layers.addSolid([.48,.5,.5],"Ink",220,150,1);
    g.openInViewer();a.inPoint=4;a.outPoint=12;g.time=5;a.selected=true;"set";''')
    d.settle(3)
    d.hand.click(d.middle("Expand or Collapse the In/Out/Duration/Stretch panes$"))
    d.settle(3)
    (ROOT/"columns.txt").write_text("\n".join(map(str,d.panels.read())),encoding="utf-8")
    shot("initial")
    def times():
        return result(d,read+'var a=g.layer(1);[Math.round(a.inPoint*25),Math.round(a.outPoint*25),Math.round(a.stretch*10)].join(":");')
    for col,want in [("Stretch","100:340:1200"),("Duration","100:321:1105"),("In","120:300:1000"),("Out","100:320:1000")]:
        at=d.middle("Ink.* · "+col+"$")
        d.hand.drag(at,(at[0]+20,at[1]),hold=1)
        d.settle(3)
        seen=times()
        print(col,at,seen,flush=True)
        shot("drag-"+col)
        assert seen==want,(seen,want)
        press("Ctrl+Z")
        d.settle(2)
        assert times()=="100:300:1000"
try:
    failures=[]
    for run in [split, timing]:
        try:
            run()
            print("PASS",run.__name__,flush=True)
        except Exception:
            traceback.print_exc()
            failures.append(run.__name__)
            shot("fail-"+run.__name__)
            (ROOT/(run.__name__+".txt")).write_text("\n".join(map(str,d.panels.read())),encoding="utf-8")
    assert not failures,failures
finally:
    b.process.kill()
