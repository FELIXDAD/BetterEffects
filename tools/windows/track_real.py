"""Two real Track Motion clicks, timeline Delete and Ctrl+Z."""
import os, sys, time
from pathlib import Path
from bae_window import Bae, until
from press_keys import press
from use_mouse import Mouse

exe,out=[Path(x).resolve() for x in sys.argv[1:3]]
out.mkdir(parents=True,exist_ok=True)
os.environ["HOME"]=str(out)
app=Bae(str(exe),str(out),{"appearance.language":"en","startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
try:
    assert until(app.endpoint,90,"endpoint")
    app.prepared()
    app.front()
    mouse=Mouse(app,"")
    mouse.hand.frame=0.25
    def click(pattern):
        point=mouse.middle(pattern)
        print(pattern,point,flush=True)
        mouse.hand.click(point)
        mouse.settle()
    def check(title,n):
        mouse.hand.go((210,305))
        mouse.settle()
        count=mouse.script("""var c=app.project.activeItem; "layers="+c.numLayers+";tracks="+c.layer(1).motionTracker.numProperties;""")
        print(title,count[-350:],flush=True)
        assert f"layers=1;tracks={n}" in count
        for pos in ((455,60),(236,65),(215,305)):
            mouse.hand.go(pos)
            time.sleep(.65)
        mouse.settle()
        app.shot(title)
    print(mouse.script("""var c=app.project.items.addComp("Scene",600,360,1,1,25);
    var l=c.layers.addSolid([0.3,0.5,0.55],"Subject",600,360,1,1);c.openInViewer();l.selected=true;"ok";""")[-160:])
    mouse.settle()
    if not mouse.rects("^Track Motion$"):
        mouse.menu("Window","Tracker")
    for n in (1,2):
        if mouse.rects("^Track Motion$"):
            click("^Track Motion$")
        else:
            mouse.menu("Animation","Track Motion")
        check("created-"+str(n),n)
    if mouse.rects("Subject.* · Expand$"):
        click("Subject.* · Expand$")
    if not mouse.rects("Subject.* · Tracker 2 · Select$"):
        click("Subject.* · Motion Trackers$")
    click("Subject.* · Tracker 2 · Select$")
    app.shot("selected")
    press("Delete")
    check("deleted",1)
    assert not mouse.rects("Subject.* · Tracker 2 · Select$")
    assert mouse.rects("Subject.* · Tracker 1 · Select$")
    press("Ctrl+Z")
    check("undo",2)
    assert mouse.rects("Subject.* · Tracker 2 · Select$")
except Exception:
    app.shot("problem")
    if 'mouse' in globals():
        print([x for x in mouse.panels.read() if any(y in x[0] for y in ("Subject","Track","Source"))][:65])
    raise
finally:
    app.process.kill()
    app.process.wait(timeout=20)
    app.log.close()
