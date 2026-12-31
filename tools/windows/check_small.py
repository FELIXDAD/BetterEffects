"""Use an isolated, unsaved sample and inspect the three UI changes in a real window."""
from pathlib import Path
import os, re, sys, time
from bae_window import Bae, until
from use_mouse import Mouse, press, middle

lang=sys.argv[2]
os.environ["BAE_LANG"]=lang
out=(Path("result")/lang).resolve()
out.mkdir(exist_ok=True,parents=True)
b=Bae(str(Path(sys.argv[1]).resolve()),str(out),{
    "startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True,
    "previews.cache_frames_when_idle":False,
})
issues=[]
try:
    assert until(b.endpoint,90,"endpoint")
    b.front()
    b.prepared(180)
    b.front()
    d=Mouse(b,str(out/"unused.png"))
    print(d.script("""
var c=app.project.items.addComp("Tests",960,540,1,3,25);
var l=c.layers.addSolid([0.3,0.6,0.7],"Paper",960,540,1,3);
l.label=5;
var g=l.property("ADBE Effect Parade").addProperty("ADBE Fill");
g.name="Review Color Adjustment Professional Edition v3.7";
c.openInViewer(); l.selected=true; "ready";
""")[:500],flush=True)
    time.sleep(2)
    def shot(name):
        time.sleep(1.7)
        b.shot(name)
    def check(name,work):
        try:
            work()
        except Exception as e:
            import traceback
            traceback.print_exc()
            issues.append(name)
            print(name,[n[:5] for n in d.panels.read() if re.search("Label|Review|Effect|Save|Paper|标签|绿色|无",n[0])][:36],flush=True)
            b.shot("fail-"+name)
            press("Esc")
            time.sleep(1.2)
    def labels():
        group="^选择标签组$" if lang=="zh" else "^Select Label Group$"
        for name,pattern,expected in [("color","^(None|无)$",0),("none","^(Green|绿色)$",9)]:
            rect=until(lambda:d.rects("Paper.*(Label|标签)$"),20,"layer label")
            assert rect
            d.hand.click(middle(rect[-1]))
            header=until(lambda:d.rects(group),15,"menu")
            assert header
            d.hand.go((840,330))
            shot("labels-"+name)
            x,y=middle(header[0])
            entries=[r for r in d.rects(pattern) if r[1]>y and abs(r[0]-header[0][0])<50]
            print(group,header,pattern,entries,flush=True)
            assert entries
            d.hand.click(middle(entries[0]))
            assert until(lambda:not d.rects(group),15,"label chosen")
            v=d.script('"layer-label-" + app.project.activeItem.layer(1).label;')
            print("label after click",v,flush=True)
            assert "layer-label-"+str(expected) in v,v
    def title():
        d.effect_controls()
        where=until(lambda:d.rects(r"^Review Color Adjustment Professional Edition v3\.7$",(0,90,480,715)),20,"effect name")
        assert where
        print("effect name",where,flush=True)
        d.hand.go((840,330))
        shot("title")
        d.hand.go(middle(where[0]))
        shot("hover")
    def alerts():
        d.hand.go((845,330))
        press("Ctrl+Alt+N")
        assert until(lambda:d.rects("^Don't Save"),20,"save question")
        shot("save")
        press("Right")
        shot("discard")
        press("Right")
        shot("cancel")
        press("Enter")
        assert until(lambda:not d.rects("^Don't Save"),15,"canceled")
        assert "Tests" in d.script("app.project.activeItem.name;")
        press("Ctrl+Alt+N")
        assert until(lambda:d.rects("^Don't Save"),20,"reset save question")
        press("Right")
        time.sleep(.8)
        press("Space")
        assert until(lambda:not d.rects("^Don't Save"),15,"new project")
        assert until(lambda:b.comps()==[],30,"empty sample project")
        shot("new")
    check("labels",labels)
    if lang=="en":
        check("title",title)
        check("alert",alerts)
    assert not issues,issues
finally:
    if b.process.poll() is None:
        b.process.kill()
        b.process.wait(timeout=20)
    b.log.close()
