from pathlib import Path
import json,os,sys,time,traceback
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted" and sys.platform=="win32"
sys.path.insert(0,str(Path.cwd()/"tools/windows"))
from bae_window import Bae,until,U
from use_mouse import Mouse
from press_keys import press
phase=sys.argv[1]
src=Path(os.environ["RUNNER_TEMP"])/"signal"
cases=json.loads((src/"cases.json").read_text())
exe=Path(json.loads(Path("reports",phase+".json").read_text(encoding="utf-8"))["binary"]).resolve()
out=Path("reports",phase).resolve()
home=out/"home"
(home/"config").mkdir(parents=True)
os.environ.update(HOME=str(home),BAE_HOME=str(home),BAE_GPU_VALIDATION="0",BAE_REQUIRE_GPU="1")
config={"appearance.language":"en","updates.check_automatically":False,
        "updates.install_automatically":False,"startup_repair.enable_home_screen":False,
        "previews.cache_frames_when_idle":False}
def js(code):
    raw=b.tool("script_run",source=code)
    data=json.loads(raw)
    if "result" not in data.get("output",{}) or data["output"].get("error"):raise ValueError(raw[:540])
    return data["output"]["result"]
def assets():
    return {entry["path"] for entry in json.loads(b.tool("prim_find",prim_type="Asset",limit=500))["matches"]}
def focus(name):
    return 'var c=null;for(var n=1;n<=app.project.numItems;n++){var i=app.project.item(n);if(i.name==='+json.dumps(name)+'){c=i;break;}}'
def run(case,index):
    file=src/case["name"]
    print("CASE",phase,file.name,flush=True)
    before=assets()
    started=time.perf_counter()
    imported=js("var f=app.project.importFile(new ImportOptions(new File("+json.dumps(file.as_posix())+")));JSON.stringify([f.name,f.duration,f.hasAudio,f.hasVideo]);")
    ms=round((time.perf_counter()-started)*1000,2)
    print("import",imported,ms,flush=True)
    delta=assets()-before
    assert len(delta)==1,delta
    comp=b.tool("comp_create_from_items",items=sorted(delta),fps=30.0)
    print("comp",comp[:200],flush=True)
    title=file.stem
    if "comps" not in comp:
        raise ValueError(comp[:380])
    find=focus(title)
    scene=json.loads(js(find+'if(!c){throw Error("Missing "+'+json.dumps(title)+');} c.openInViewer();c.time=0;c.layer(1).selected=true;JSON.stringify([c.duration,c.layer(1).outPoint,c.numLayers,c.layer(1).name]);'))
    print("scene",scene,flush=True)
    m.settle()
    if file.name=="unknown.flac":
        until(lambda:m.rects("^Layer [0-9]+ “unknown.flac”$"),30,"initial waveform layer")
        m.hand.click(m.layer("unknown.flac"))
        m.settle()
        press("L L")
        until(lambda:m.rects("Waveform"),20,None)
        m.settle()
        time.sleep(2)
        b.shot("waveform")
    started=time.perf_counter()
    m.menu("Animation","Keyframe Assistant","Convert Audio to Keyframes")
    if phase=="before" and file.name=="truncated.flac":
        time.sleep(2)
        b.shot("truncated")
        visible=[x[0] for x in m.panels.read() if any(t in x[0].lower() for t in ("audio", "decode", "error", "truncated", "end of", "failed", "fill whole", "stream", "eof"))]
        print("Short stream alert",visible[:24])
        (out/"alert.json").write_text(json.dumps(visible))
        return
    result=None
    while time.perf_counter()-started<120:
        result=json.loads(js(find+"""
        var a=[];
        for(var j=1;j<=c.numLayers;j++){
            var l=c.layer(j);
            if(l.name!=="Audio Amplitude")continue;
            var e=l.property("Effects");
            for(var k=1;k<=e.numProperties;k++){
                var p=e.property(k).property(1);
                a.push([e.property(k).name,p.numKeys,p.keyValue(4),p.keyValue(18),p.keyValue(p.numKeys),p.keyTime(p.numKeys)]);
            }
        }
        JSON.stringify(a);"""))
        if result:break
        time.sleep(0.6)
    took=round((time.perf_counter()-started)*1000)
    print("menu",file.name,result,took,flush=True)
    assert result
    if until(lambda:m.rects("^Layer [0-9]+ “Audio Amplitude”$"),25,None):
        m.hand.click(m.layer("Audio Amplitude"))
        m.settle()
        if not m.rects("“Audio Amplitude” · Slider"):
            press("U")
        until(lambda:m.rects("Slider|Left Channel"),9,None)
        U.SetCursorPos(4,4)
        m.settle()
    time.sleep(2)
    b.shot(file.name.replace(".","_"))
    row=dict(file=file.name,imported=json.loads(imported),import_ms=ms,comp=scene,keys=result,menu_ms=took)
    rows.append(row)
    (out/"report.json").write_text(json.dumps(rows,indent=2))
    assert len(result)==3 and result[0][3]>15 and result[0][3]>2*result[0][2],row
    if file.name=="truncated.flac":
        assert all(r[1]==30 and r[4]==0 for r in result),row
    elif phase!="before" and file.suffix in (".flac",".wav",".aiff"):
        assert scene[0]==case["seconds"] and all(r[1]==30*case["seconds"] and r[4]>9 for r in result),row
        for row,expected in zip(result,([26.5165]*3 if case["channels"]==1 else [26.5165,13.2583,19.8874])):
            assert abs(row[3]-expected)<0.05,row
rows=[]
b=Bae(str(exe),str(out),config,home=str(home))
try:
    until(b.endpoint,90,"endpoint")
    b.front()
    U.SetCursorPos(4,4)
    m=Mouse(b,"")
    inside=m.inside
    seen=False
    def capture(menu):
        global seen
        lines=inside(menu)
        if not seen and any("Convert Audio to Keyframes" in row[0] for row in lines):
            time.sleep(0.25)
            b.shot("menu")
            seen=True
        return lines
    m.inside=capture
    order=["unknown.flac","unknown_long.flac","long.flac","unknown_all.flac","truncated.flac","unknown_narrow.flac","unknown_wide.flac","unknown_unbounded.flac"]
    for i,name in enumerate(order):
        run(next(c for c in cases if c["name"]==name),i)
    print("PASS",len(rows),flush=True)
except Exception:
    b.shot("stopped")
    raise
finally:
    b.process.terminate()
    b.process.wait(timeout=15)
    b.log.close()
