from pathlib import Path
import json,os,sys,time
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="win32"
sys.path.insert(0,str(Path.cwd()/"tools/windows"))
from bae_window import Bae,until,U
phase=sys.argv[1]
src=Path("crates/bae-media/tests/fixtures/h264-192x128.mp4").resolve()
exe=Path(json.loads(Path("reports",phase+".json").read_text(encoding="utf-8"))["binary"]).resolve()
out=Path("reports",phase).resolve()
home=out/"home"
(home/"config").mkdir(parents=True)
os.environ.update(HOME=str(home),BAE_HOME=str(home),BAE_GPU_VALIDATION="0",BAE_REQUIRE_GPU="1")
config={"appearance.language":"zh-CN","updates.check_automatically":False,
        "updates.install_automatically":False,"startup_repair.enable_home_screen":False,
        "previews.cache_frames_when_idle":False}
b=Bae(str(exe),str(out),config,home=str(home))
try:
    until(b.endpoint,90,"endpoint")
    b.front()
    U.SetCursorPos(4,4)
    code="""
    var clip=app.project.importFile(new ImportOptions(new File(PATH)));
    var pre=app.project.items.addComp("Nested",192,128,1,6,30);
    pre.layers.addSolid([0.3,0.6,0.9],"Inside",192,128,1);
    var c=app.project.items.addComp("Bar samples",192,128,1,6,30);
    var v0=c.layers.add(clip);
    var v1=c.layers.add(clip);
    var a=c.layers.add(pre);
    var b=c.layers.add(pre);
    function marked(end,text){
        var r=c.layers.add(pre);
        r.inPoint=1;
        r.outPoint=end;
        r.marker.setValueAtTime(1+1/30,new MarkerValue(text));
    }
    marked(3,"Cut");marked(1.6,"Full sentence should fit");marked(1.1,"Cut");
    c.openInViewer();
    for(var k=1;k<=c.numLayers;k++)c.layer(k).selected=false;
    v1.selected=true;b.selected=true;
    "ready-"+c.numLayers;
    """.replace("PATH",json.dumps(src.as_posix()))
    response=json.loads(b.tool("script_run",source=code))
    print("Scene",response.get("output"))
    time.sleep(6)
    b.shot("media")
    (out/"scene.json").write_text(json.dumps(response,ensure_ascii=False),encoding="utf-8")
finally:
    b.process.terminate()
    b.process.wait(timeout=15)
    b.log.close()
