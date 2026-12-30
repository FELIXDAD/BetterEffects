"""Start each sample in its own project and double-click its imported comp."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import traceback
import imageio_ffmpeg
from bae_window import Bae, until
from use_mouse import Mouse, press
from feedback_cases import inputs, project, clips
from own_folders import plug_in

def prepare(exe, folder, kind):
    records, remove = inputs(folder,kind,imageio_ffmpeg.get_ffmpeg_exe())
    source=folder/"Source.aep"
    home=folder/"builder"
    home.mkdir()
    with subprocess.Popen([exe,"mcp","--no-autosave","--name","probe","--audit-log",os.devnull],
            env={**os.environ,"BAE_HOME":str(home)},cwd=folder,
            stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL) as p:
        def rpc(method,args,i=1):
            req=dict(jsonrpc="2.0",method=method,params=args)
            if i:
                req["id"]=i
            p.stdin.write((json.dumps(req)+"\n").encode())
            p.stdin.flush()
            if i:
                return json.loads(p.stdout.readline())["result"]
        def tool(name,**args):
            got=rpc("tools/call",dict(name=name,arguments=args),2)
            result=got.get("structuredContent",{})
            assert result.get("ok"), str(got)[:600]
            return result["output"]
        try:
            rpc("initialize",dict(protocolVersion="2025-03-26",capabilities={},clientInfo=dict(name="probe",version="1")))
            rpc("notifications/initialized",{},0)
            if kind=="B":
                tool("script_run",source='app.project.items.addComp("BenchTarget",640,360,1,120,30);true;')
                tool("item_import",**clips(records))
            print(kind,tool("script_run",source=project(kind,source,records))["result"],flush=True)
        finally:
            p.stdin.close()
    assert source.is_file()
    for path in remove:
        path.unlink()
    return source

def run(exe,folder,kind,source):
    bae=Bae(str(exe),str(folder),{"previews.cache_frames_when_idle":False,
            "startup_repair.enable_home_screen":False},log="info")
    def lines():
        return Path(bae.log.name).read_text(errors="replace",encoding="utf-8")
    def mark():
        return Path(bae.log.name).stat().st_size
    offsets=[]
    try:
        until(bae.endpoint,90,"endpoint")
        bae.prepared(75)
        bae.front()
        d=Mouse(bae,"")
        if kind=="A":
            assert until(lambda:"all-present" in d.script('var n=0; for(var i=0;i<app.effects.length;i++) if(/^ProbeEffect/.test(app.effects[i].matchName))n++;n==20?"all-present":"";'),60,"plug-ins")
        d.script('app.project.items.addComp("Existing",640,360,1,120,30).openInViewer(); "ready";')
        d.settle()
        offsets.append(("import",mark()))
        result=bae.tool("ae_import",file=str(source))
        print(kind,"import",result[:260],flush=True)
        assert any("BenchTarget" in p for p in bae.comps()),result[:500]
        check=d.script('var c;for(var i=1;i<=app.project.numItems;i++)if(app.project.item(i).name=="BenchTarget")c=app.project.item(i); var e=0; for(var i=1;i<=c.numLayers;i++) e+=c.layer(i).property("Effects").numProperties; [c.numLayers,e].join("/");')
        print(kind,"layer/effect counts",check[:220],flush=True)
        if kind=="C":
            print(kind,"missing",d.script('app.fonts.missingOrSubstitutedFonts.length;')[:160])
        bae.front()
        time.sleep(0.5)
        bae.shot("imported")
        try:
            pos=d.row("BenchTarget")
        except Exception:
            hit=re.findall(r"PROBE row ([0-9.]+) ([0-9.]+)",lines())
            if not hit:
                d.hand.click(d.row("Source"),times=2)
                time.sleep(0.5)
                hit=re.findall(r"PROBE row ([0-9.]+) ([0-9.]+)",lines())
            pos=bae.at_points(tuple(map(float,hit[-1]))) if hit else d.row("BenchTarget")
        offsets.append(("click",mark()))
        d.hand.click(pos,times=2)
        if not until(lambda:"PROBE double" in lines(),5,None):
            hit=re.findall(r"PROBE row ([0-9.]+) ([0-9.]+)",lines())
            assert hit, "no target in project"
            d.hand.click(bae.at_points(tuple(map(float,hit[-1]))),times=2)
            assert until(lambda:"PROBE double" in lines(),10,"double-click")
        time.sleep(1.0)
        bae.shot("opened")
        if kind=="B":
            offsets.append(("sequence",mark()))
            d.script('var c=app.project.activeItem; c.time=0.25; c.time;')
            time.sleep(2)
            offsets.append(("missing",mark()))
            d.script('var c=app.project.activeItem; c.time=25; c.time;')
            time.sleep(2)
        if kind=="E":
            d.hand.click(d.layer(".*"))
            offsets.append(("wave",mark()))
            press("L")
            press("L")
            assert until(lambda:"PROBE peaks" in lines(),20,"waveform")
            time.sleep(0.5)
            bae.shot("waveform")
        time.sleep(4)
    finally:
        bae.process.kill()
        bae.process.wait(timeout=20)
        bae.log.close()
        data=Path(bae.log.name).read_bytes()
        offsets=[("startup",0),*offsets,("end",len(data))]
        with (folder/"timing.txt").open("w",encoding="utf8") as f:
            for (step,at),(_,end) in zip(offsets,offsets[1:]):
                print("STEP",step,file=f)
                for line in data[at:end].decode("utf8",errors="replace").splitlines():
                    line=re.sub(r"\x1b\[[0-9;]*m","",line)
                    if "PROBE " in line or "bae_frame" in line:
                        print(line,file=f)

def main(exe):
    errors=[]
    for kind in os.getenv("CASES","ACDEB"):
        folder=Path("out",kind).resolve()
        folder.mkdir(parents=True,exist_ok=True)
        try:
            plugins=folder/"plugins"
            plugins.mkdir()
            os.environ["BAE_AEX_PLUGIN_PATH"]=str(plugins)
            if kind=="A":
                for n in range(20):
                    plug_in("ProbeEffect"+str(n),(20,50+n*5,150),str(plugins/f"color{n}.aex"))
            source=prepare(exe,folder,kind)
            run(exe,folder,kind,source)
        except Exception:
            traceback.print_exc()
            errors.append(kind)
    assert not errors,errors

if __name__=="__main__":
    os.environ.update(BAE_LANG="en",BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_AEX_MEMORY="768")
    main(Path(sys.argv[1]).resolve())
