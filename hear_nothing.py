"""A film whose sound this computer cannot read is brought in: what BAE says, in the real window."""
import json, os, sys, time
sys.path.insert(0, "tools/windows")
from bae_window import ESC, HOME_NEW_PROJECT, Results, click, press, start
exe, out, film = [os.path.abspath(a) for a in sys.argv[1:4]]
r = Results(); bae = start(exe, out)
try:
    click(*bae.at_points(HOME_NEW_PROJECT)); time.sleep(6)
    js = """var it=app.project.importFile(new ImportOptions(new File(%s)));
var c=app.project.items.addComp("Film",Math.max(it.width,4),Math.max(it.height,4),1,Math.max(it.duration,1),30); c.layers.add(it); c.openInViewer(); it.selected=true;
it.name+" "+it.hasAudio+" "+it.hasVideo""" % json.dumps(film.replace("\\", "/"))
    print(bae.tool("script_run", source=js)[-500:], flush=True)
    for i in range(6):
        time.sleep(2.5); bae.shot(f"sound_{i}")
    r.add(True, "pictures taken")
finally:
    r.end(bae)
