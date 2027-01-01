"""One real window, three independent local clients and synthetic color witnesses."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.parse
import urllib.request
import zipfile

from bae_window import Bae, U, press, until
from PIL import Image, ImageChops, ImageDraw, ImageGrab

NAMES = ("Claude", "ChatGPT", "DeepSeek")
FPS = 30
FLICKS = 705600000
SCENE = """
var c = app.project.items.addComp("Agent Companions", 1280, 720, 1, 12, 30);
function panel(n, color, x, from, until, angle, label) {
    var l = c.layers.addSolid(color, n, 168, 320, 1, 12);
    l.property("Transform").property("Position").setValue([x,360]);
    l.property("Transform").property("Rotation").setValueAtTime(2.6,angle);
    l.inPoint = from;
    l.outPoint = until;
    l.label = label;
}
panel("Ocean", [0.20,0.51,0.95], 914, 2, 6.8, 12, 8);
panel("Pearl", [0.74,0.67,0.96], 640, 1.2, 5.8, 0, 14);
panel("Citrus", [0.96,0.46,0.17], 366, 0.4, 5.1, -12, 11);
c.openInViewer(); c.time = 5.0;
for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = true;
"ready";
"""
VERIFY = """
var c = null;
for (var i = 1; i <= app.project.numItems; i++) {
    if (app.project.item(i).name == "Agent Companions") c = app.project.item(i);
}
var result = [];
for (var i = 1; i <= c.numLayers; i++) {
    var l=c.layer(i);
    result.push(l.name+":"+l.startTime+":"+l.property("Transform").property("Rotation").numKeys);
}
result.join("|");
"""



class Client:
    def __init__(self, process, endpoint, name):
        self.pid = process.pid
        self.proc = process
        self.info = endpoint
        self.session = None
        self.count = 0
        self.name = name
        self.request("initialize", {"protocolVersion":"2025-03-26", "capabilities":{},
            "clientInfo":{"name":name,"version":"1"}})
        self.request("notifications/initialized",{})

    def request(self, method, params):
        if self.proc.poll() is not None or self.pid != self.info["pid"]:
            raise RuntimeError("The test application has closed")
        self.count += 1
        data = {"jsonrpc":"2.0","method":method,"params":params}
        if not method.startswith("notifications/"):
            data["id"]=self.count
        headers = {"Authorization":"Bearer "+self.info["token"],"Content-Type":"application/json",
                   "Accept":"application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        target = urllib.parse.urlsplit(self.info["url"])
        if target.scheme != "http" or target.hostname != "127.0.0.1" or not target.port:
            raise RuntimeError("Expected this application’s loopback address")
        req = urllib.request.Request(self.info["url"],json.dumps(data).encode(),headers)
        direct = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with direct.open(req,timeout=55) as res:
            self.session=res.headers.get("Mcp-Session-Id") or self.session
            raw=res.read()
        if not raw.strip(): return None
        result=json.loads(raw)
        if "error" in result: raise RuntimeError(str(result["error"])[:240])
        return result["result"]

    def tool(self, tool, **params):
        reply=self.request("tools/call",{"name":tool,"arguments":params})
        text="".join(x.get("text","") for x in reply.get("content",[]))
        if reply.get("isError"): raise RuntimeError(f"{self.name} {tool}: {text[:240]}")
        return text



MARKERS = [(21,231,141), (238,42,161), (106,239,239)]
LABELS = ["claude", "gpt", "deepseek"]
OUT = Path("actor-check").resolve()
EXE = Path(sys.argv[1]).resolve()
HOME = OUT / "home"
SKIN = """skin_version = 2
name = "Witnesses"

[motion]
movement = 0.18
appear = 0.12
disappear = 0.08
bounce = 0.0
tint = 0.35
lean = 4.0
pose_fade = 0.08

[[actor]]
who = "agent:claude"
size = 44
anchor = [22, 44]
color = "#ed873c"
flip = false
portrait = "actors/claude-full.png"
idle = { file = "actors/claude.png" }

[[actor]]
who = "agent:gpt"
size = 44
anchor = [22, 44]
color = "#c9b9ee"
flip = false
portrait = "actors/gpt-full.png"
idle = { file = "actors/gpt.png" }

[[actor]]
who = "agent:deepseek"
size = 44
anchor = [22, 44]
color = "#55a7ff"
flip = false
portrait = "actors/deepseek-full.png"
idle = { file = "actors/deepseek.png" }
"""
MANIFEST = """schema_version = 1
[plugin]
id = "org.example.actor-check"
version = "1.0.0"
api = "1.1"
host = ">=0.2.18"
name = "Pointer checks"
[market]
category = "motion"
[[skin]]
id = "actors"
name = "Witnesses"
file = "skins/test.toml"
"""


def fixture():
    folder = OUT / "fixture"
    (folder/"skins/actors").mkdir(parents=True)
    (folder/"bae-plugin.toml").write_text(MANIFEST)
    (folder/"skins/test.toml").write_text(SKIN)
    for i, label in enumerate(LABELS):
        for suffix, size in (("", (176,176)), ("-full", (284,512))):
            img=Image.new("RGBA",size)
            draw=ImageDraw.Draw(img)
            draw.rounded_rectangle((2,2,size[0]-3,size[1]-3), radius=25, fill=MARKERS[i], outline="white", width=5)
            for x in range(i+1):
                draw.ellipse((26+45*x,34,52+45*x,60), fill="#10203d")
            img.save(folder/"skins/actors"/(label+suffix+".png"))
    archive = OUT/"test.baeplugin"
    with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_DEFLATED) as z:
        for path in folder.rglob("*"):
            if path.is_file():
                z.write(path,path.relative_to(folder).as_posix())
    (HOME/"config").mkdir(parents=True)
    prefs = {"startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,
             "appearance.language":"zh-CN","appearance.skin":"bae-slate",
             "appearance.motion_skin":"market:org.example.actor-check/actors","agent.mcp_endpoint":True}
    (HOME/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":prefs}))
    done=subprocess.run([str(EXE),"plugin","install",str(archive),"--json"],env={**os.environ,"BAE_HOME":str(HOME)},capture_output=True,timeout=60)
    print("install",done.returncode,done.stdout[:550],done.stderr[-400:])
    done.check_returncode()
    manifests=list((HOME/"plugins").rglob("bae-plugin.toml"))
    print("installed",len(manifests))


def witness(frame, i):
    y=int(frame.height*.60)
    image=frame.crop((0,y,frame.width,frame.height)).convert("RGB")
    delta=ImageChops.difference(image,Image.new("RGB",image.size,MARKERS[i]))
    r,g,b=delta.split()
    matches=ImageChops.lighter(r,ImageChops.lighter(g,b)).point(lambda c:255 if c<9 else 0)
    if matches.histogram()[255]<35:
        return None
    x0,y0,x1,y1=matches.getbbox()
    return [x0,y+y0,x1,y+y1,matches.histogram()[255]]


def observe(i, action):
    begin=time.monotonic()
    seen=[]
    while time.monotonic()-begin<3.6:
        frame=ImageGrab.grab()
        bounds=witness(frame,i)
        if bounds:
            seen.append([round(time.monotonic()-begin,3),bounds])
            if len(seen)==1:
                frame.save(OUT/(LABELS[i]+"-"+action+"-first.png"))
            if time.monotonic()-begin>1.3 and len(seen)>=2:
                break
        time.sleep(.045)
    frame.save(OUT/(LABELS[i]+"-"+action+".png"))
    print(NAMES[i],action,len(seen),seen[:2],seen[-1:])
    return seen


def test(bae):
    endpoint=until(bae.endpoint,60,"endpoint")
    assert endpoint
    bae.front()
    bae.prepared(100)
    agents=[Client(bae.process,endpoint,name) for name in NAMES]
    setup=agents[0]
    print("scene",setup.tool("script_run",source=SCENE)[:350])
    time.sleep(2)
    layers=json.loads(setup.tool("prim_find",prim_type="Layer",limit=16))["matches"]
    paths={item["name"]:item["path"] for item in layers}
    print("layers",paths)
    assert set(paths)=={"Citrus","Pearl","Ocean"}
    selection=json.loads(setup.tool("selection_get"))
    print("selection",selection)
    bae.front()
    assert U.GetForegroundWindow()==bae.window
    U.SetCursorPos(34,84)
    press(ord("R"))
    time.sleep(5)
    bae.shot("rotation")
    events={}
    for i,(agent,layer,delta,angle) in enumerate(zip(agents,("Citrus","Pearl","Ocean"),(42,54,30),(18,-25,32))):
        path=paths[layer]
        agent.tool("selection_get")
        print("drag",agent.tool("layer_shift_time",layers=[path],delta=delta*(FLICKS//FPS))[:150])
        events[agent.name+"-drag"]=observe(i,"drag")
        print("key",agent.tool("key_set",path=path,attr="transform:rotation",
              time=(150-delta)*(FLICKS//FPS),keyframe={"value":{"type":"float","value":angle}})[:150])
        events[agent.name+"-key"]=observe(i,"key")
    result=json.loads(setup.tool("script_run",source=VERIFY))["output"]["result"]
    print("final",result)
    (OUT/"evidence.json").write_text(json.dumps({"events":events,"result":result,"initial":selection},indent=2))
    assert set(selection["layers"])==set(paths.values()) and selection["frame"]==150,selection
    assert len(result.split("|"))==3 and all(layer.endswith(":2") for layer in result.split("|")),result
    assert all(events.values()),[k for k,v in events.items() if not v]


if __name__=="__main__":
    fixture()
    bae=Bae(str(EXE),str(OUT),home=str(HOME))
    try:
        test(bae)
    except Exception:
        bae.shot("end")
        raise
    finally:
        if bae.process.poll() is None:
            bae.process.terminate()
        bae.process.wait(timeout=20)
        bae.log.close()
        for line in Path(bae.log.name).read_text(errors="replace").splitlines():
            if ("WARN" in line or "ERROR" in line) and "token" not in line.lower():
                print(line[:200])
