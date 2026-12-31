"""Check both marker owners by sending real mouse and keyboard events."""
import json
import os
from pathlib import Path
import sys
import time
from bae_window import Bae, until
from use_mouse import Mouse

scene = """
var c=app.project.items.addComp("CHECK",320,180,1,6,25);
var l=c.layers.addSolid([0.3,0.2,0.8],"Card",320,180,1,6);
c.markerProperty.setValueAtTime(1,new MarkerValue("AlphaPoint"));
l.marker.setValueAtTime(2,new MarkerValue("BetaPoint"));
c.openInViewer(); c.time=0; "made";
"""
read = """
var c;
for(var i=1;i<=app.project.numItems;i++) if(app.project.item(i).name=="CHECK") c=app.project.item(i);
function point(m,at) { return !m.numKeys ? "gone" : (m.keyTime(1)==at && m.keyValue(1).duration>0 ? "long" : "short"); }
"points=" + point(c.markerProperty,1) + "/" + point(c.layer(1).marker,2);
"""

def run(exe, out):
    out.mkdir(exist_ok=True, parents=True)
    prefs = {"startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False,
             "appearance.language": "en", "appearance.show_tool_tips": False}
    bae = Bae(exe, str(out), prefs)
    try:
        until(bae.endpoint, 90, "endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae, "")
        def check(name, wanted):
            d.hand.put(850, 500)
            d.settle()
            bae.shot(name)
            got = d.script(read)
            print(name, got[:600])
            assert "points=" + wanted in got
        assert "made" in d.script(scene)
        time.sleep(2)
        check("before","short/short")
        print([row for row in d.rows() if "Point" in row[0]])
        for label, wanted in (("AlphaPoint","long/short"), ("BetaPoint","long/long")):
            x,y = d.middle(label)
            d.hand.drag((x,y),(x+120,y),keys=("Alt",))
            check("extend-"+label, wanted)
        for label, wanted in (("AlphaPoint","gone/long"), ("BetaPoint","gone/gone")):
            d.hand.click(d.middle(label),keys=("Ctrl",))
            check("delete-"+label, wanted)
        source = out.resolve() / "小 表.csv"
        project = out.resolve() / "小 工程.aep"
        source.write_text("Name,Value\nAlpha,10\nBeta,25.5\n",encoding="utf-8")
        def file(path):
            return "new File(" + json.dumps(path.as_posix()) + ")"
        print(d.script(f'var it=app.project.importFile(new ImportOptions({file(source)})); it.name;')[:500])
        print(d.script(f'app.project.save({file(project)}); "save";')[:500])
        until(lambda: project.exists() and project.stat().st_size>0, 40, "aep saved")
        d.settle()
        source.write_text("Name,Value\nAlpha,10\nBeta,92.75\n",encoding="utf-8")
        reply=d.script(f'var o=new ImportOptions({file(project)}); var f=app.project.importFile(o); [o.importAs, f instanceof FolderItem, f.name].join(":");')
        print(reply[:500])
        assert "3815:true:" in reply
        d.settle()
        bae.shot("project")
        assets=json.loads(bae.tool("prim_find", prim_type="Asset"))["matches"]
        values=[bae.tool("prim_get",path=a["path"]) for a in assets]
        assert any("data:source" in v and "92.75" in v for v in values), [v[:500] for v in values]
        print("The imported folder has the current CSV data.")
    except Exception:
        bae.shot("failure")
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)

if __name__ == "__main__":
    run(os.path.abspath(sys.argv[1]), Path(sys.argv[2]))
