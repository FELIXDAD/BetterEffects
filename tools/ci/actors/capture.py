"""Capture only a disposable BAE window on Apple silicon, using its own local MCP endpoint."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.parse
import urllib.request

HERE = Path(__file__).resolve().parent
if os.environ.get("GITHUB_ACTIONS")!="true" or os.environ.get("RUNNER_ENVIRONMENT")!="github-hosted" or sys.platform!="darwin":
    raise RuntimeError("Only a dedicated GitHub-hosted Mac may run this demonstration")
import mac_guard as guard
import AVFoundation as AV
import CoreMedia as CM
import Foundation as F
import AppKit as AK
import Quartz as Q
import ScreenCaptureKit as SC
import objc

PLUGIN="org.bae.agent-companions"
NAMES = ("Claude", "ChatGPT", "DeepSeek")
FPS = 30
FLICKS = 705600000
SCENE = """
var c = app.project.items.addComp("协作演示", 1280, 720, 1, 12, 30);
function panel(n, color, x, from, until, angle, label) {
    var l = c.layers.addSolid(color, n, 168, 320, 1, 12);
    l.property("Transform").property("Position").setValue([x,360]);
    l.property("Transform").property("Rotation").setValueAtTime(2.6,angle);
    l.inPoint = from;
    l.outPoint = until;
    l.label = label;
}
panel("深蓝", [0.20,0.51,0.95], 1005, 2, 6.8, 12, 8);
panel("浅紫", [0.74,0.67,0.96], 640, 1.2, 5.8, 0, 14);
panel("暖橙", [0.96,0.46,0.17], 275, 0.4, 5.1, -12, 11);
c.openInViewer(); c.time = 5.0;
for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = true;
"ready";
"""
VERIFY = """
var c = null;
for (var i = 1; i <= app.project.numItems; i++) {
    if (app.project.item(i).name == "协作演示") c = app.project.item(i);
}
var result = [];
for (var i = 1; i <= c.numLayers; i++) {
    var l=c.layer(i);
    result.push(l.name+":"+l.startTime+":"+l.property("Transform").property("Rotation").numKeys);
}
result.join("|");
"""


def fit_display():
    # The disposable runner defaults to 1024x768. Use a display mode large
    # enough for a native 1080p window, including the menu bar and Dock.
    display = Q.CGMainDisplayID()
    modes = Q.CGDisplayCopyAllDisplayModes(display, None) or []
    def dims(m):
        return (Q.CGDisplayModeGetWidth(m), Q.CGDisplayModeGetHeight(m))
    print("Available modes", sorted({dims(mode) for mode in modes}))
    def score(mode):
        w,h = dims(mode)
        return (min(w,1920),min(h,1080),-abs(w-1920),-abs(h-1080))
    for mode in sorted(modes, key=score, reverse=True):
        w,h=dims(mode)
        if w>=1280 and h>=900 and Q.CGDisplaySetDisplayMode(display, mode, None)==0:
            time.sleep(1.0)
            break
    w,h = Q.CGDisplayPixelsWide(display), Q.CGDisplayPixelsHigh(display)
    print("Screen",w,h)
    return w,h


def install(directory, exe):
    (directory / "config").mkdir(parents=True)
    (directory / "user/Documents").mkdir(parents=True)
    (directory / "state").mkdir()
    try:
        w,h = fit_display()
    except Exception as error:
        print("Keeping the current display mode",error)
        display = Q.CGMainDisplayID()
        w,h = Q.CGDisplayPixelsWide(display), Q.CGDisplayPixelsHigh(display)
    window={"kind":"bae-window-state","version":1,"data":{"size":[1920,980]}}
    def group(index, *tabs):
        return {"frame":{"id":index, "tabs":list(tabs),"active":0}}
    def split(axis, sizes, *children):
        return {"split":{"axis":axis, "children":list(children), "sizes":sizes}}
    top=group(2,"composition")
    lower = 52
    layout={"root":split("Column",[100-lower,lower],top,group(4,"timeline"))}
    state={"kind":"bae-workspaces","version":1,"data":{"active":"motion","current":{"motion":layout}}}
    (directory/"state/workspaces.json").write_text(json.dumps(state),encoding="utf-8")
    (directory/"state/window.json").write_text(json.dumps(window),encoding="utf-8")
    data = {"updates.check_automatically":False,"startup_repair.enable_home_screen":False, "memory_cpu.performance_level_asked":True,
            "appearance.language":"zh-CN", "appearance.skin":"bae-slate",
            "appearance.motion_skin":f"market:{PLUGIN}/agent-companions", "agent.mcp_endpoint":True}
    (directory/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences",
        "version":1,"data":data}), encoding="utf-8")
    result=subprocess.run([str(exe),"plugin","install",PLUGIN],
            env=isolated(directory),cwd=directory,capture_output=True,timeout=80)
    if result.returncode:
        print(result.stderr.decode("utf-8","replace")[-500:])
        raise RuntimeError(f"Data-only pack unavailable or requires approval ({result.returncode})")
    manifests=[(path,tomllib.loads(path.read_text(encoding="utf-8"))) for path in
               (directory/"plugins").rglob("bae-plugin.toml")]
    installed=[(path,m) for path,m in manifests if m["plugin"]["id"]==PLUGIN]
    if len(installed)!=1:
        raise RuntimeError("Market pack not installed exactly once")
    path,manifest=installed[0]
    assert manifest["plugin"]["version"]=="1.0.0"
    assert manifest["market"]["category"]=="motion" and "permissions" not in manifest
    item,=manifest["skin"]
    assert item["id"]=="agent-companions"
    source=(path.parent/item["file"]).resolve(strict=True)
    assert source.is_relative_to(path.parent)
    settings=tomllib.loads(source.read_text(encoding="utf-8"))
    print("Motion",settings["motion"])
    roles=settings["actor"]
    assert {role["who"] for role in roles}=={"agent:claude","agent:gpt","agent:deepseek"}
    print("Installed",PLUGIN,manifest["plugin"]["version"])


def isolated(directory):
    clean={k:v for k,v in os.environ.items() if not k.startswith("BAE_")}
    return {**clean,"HOME":str(directory/"user"),"BAE_HOME":str(directory),"BAE_LANG":"zh-CN","BAE_LEVEL":"high"}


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
        with direct.open(req,timeout=12) as res:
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


def wait_for(predicate, seconds=12):
    until=time.monotonic()+seconds
    while time.monotonic()<until:
        value=predicate()
        if value: return value
        F.NSRunLoop.currentRunLoop().runUntilDate_(F.NSDate.dateWithTimeIntervalSinceNow_(0.025))
    raise TimeoutError("Timed out waiting for "+predicate.__name__)


def endpoint(proc, directory):
    def ready():
        if proc.poll() is not None: raise RuntimeError("BAE failed to start")
        path=directory/"state/mcp-endpoint.json"
        if path.is_file():
            info=json.loads(path.read_text())
            if info.get("pid")==proc.pid: return info
    return wait_for(ready,60)


class Recorder(F.NSObject, protocols=[objc.protocolNamed("SCRecordingOutputDelegate")]):
    started=False
    finished=False
    error=None

    def recordingOutputDidStartRecording_(self, output):
        self.started=True

    def recordingOutputDidFinishRecording_(self, output):
        self.finished=True

    def recordingOutput_didFailWithError_(self, output, error):
        self.error=str(error)


def complete(method):
    status=[]
    method(lambda error: status.append(error))
    wait_for(lambda: len(status)>0)
    if status[0] is not None: raise RuntimeError(str(status[0]))


@contextlib.contextmanager
def record(proc, file):
    assert not file.exists()
    matches=[]
    def list_windows(content, error):
        if error is not None:
            matches.append(error)
            return
        matches.append([w for w in content.windows()
            if w.owningApplication() is not None
            and w.owningApplication().processID() == proc.pid
            and w.windowLayer()==0 and w.frame().size.width>=800 and w.frame().size.height>=480])
    SC.SCShareableContent.getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler_(True,False,list_windows)
    wait_for(lambda: len(matches)>0)
    windows=matches[0]
    if not isinstance(windows,list) or not windows: raise RuntimeError("No matching BAE window")
    window=max(windows,key=lambda w:w.frame().size.width*w.frame().size.height)
    target=SC.SCContentFilter.alloc().initWithDesktopIndependentWindow_(window)
    width,height=window.frame().size
    print("Capture window",width,height,"at",target.pointPixelScale(),flush=True)
    scale=min(float(target.pointPixelScale()),2560/width,1800/height)
    cfg=SC.SCStreamConfiguration.alloc().init()
    cfg.setWidth_(2*round(width*scale/2))
    cfg.setHeight_(2*round(height*scale/2))
    cfg.setMinimumFrameInterval_(CM.CMTimeMake(1,60))
    cfg.setShowsCursor_(False)
    cfg.setIgnoreShadowsSingleWindow_(True)
    cfg.setCapturesAudio_(False)
    cfg.setCaptureMicrophone_(False)
    stream=SC.SCStream.alloc().initWithFilter_configuration_delegate_(target,cfg,None)
    out=SC.SCRecordingOutputConfiguration.alloc().init()
    out.setOutputURL_(F.NSURL.fileURLWithPath_(str(file)))
    out.setVideoCodecType_(AV.AVVideoCodecTypeH264)
    out.setOutputFileType_(AV.AVFileTypeMPEG4)
    state=Recorder.alloc().init()
    output=SC.SCRecordingOutput.alloc().initWithConfiguration_delegate_(out,state)
    ok, err=stream.addRecordingOutput_error_(output,None)
    if not ok: raise RuntimeError(str(err))
    complete(stream.startCaptureWithCompletionHandler_)
    try:
        wait_for(lambda:state.error or state.started,8)
        if state.error: raise RuntimeError(state.error)
        yield
    finally:
        complete(stream.stopCaptureWithCompletionHandler_)
        wait_for(lambda:state.error or state.finished)
        if state.error: raise RuntimeError(state.error)


def zoom_interface(pid):
    for _ in range(5):
        with guard.pressing(pid,"=", "command"):
            for code,down in [(55,True),(24,True),(24,False),(55,False)]:
                event=Q.CGEventCreateKeyboardEvent(None,code,down)
                Q.CGEventSetFlags(event,Q.kCGEventFlagMaskCommand if code!=55 or down else 0)
                Q.CGEventPostToPid(pid,event)
                time.sleep(.045)
    time.sleep(0.7)


def reveal_rotation(pid):
    with guard.pressing(pid,"r"):
        for down in (True,False):
            event=Q.CGEventCreateKeyboardEvent(None,15,down)
            Q.CGEventSetFlags(event,0)
            Q.CGEventPostToPid(pid,event)
            time.sleep(.045)


def short_probe(proc,directory,path,client):
    import imageio_ffmpeg
    import re
    run=directory.parent
    out=HERE/"evidence"
    out.mkdir(exist_ok=True)
    log=run/"app.log"
    def lines():
        return log.read_text(encoding="utf-8",errors="replace").splitlines()
    levels=[re.sub(r"\x1b\[[0-9;]*m", "", l) for l in lines() if "performance level" in l]
    print("Performance log", levels, flush=True)
    assert levels and re.search(r'level="?high',levels[-1])
    assert not AK.NSWorkspace.sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    offset=len(lines())
    name=out/"probe.mp4"
    with record(proc,name):
        t=time.monotonic()
        time.sleep(0.35)
        client.tool("layer_shift_time",layers=[path],delta=42*(FLICKS//FPS))
        time.sleep(max(0,t+2.05-time.monotonic()))
    trace=levels+[l for l in lines()[offset:] if "TRACE019" in l or " bae_frame: " in l]
    (out/"probe.log").write_text("\n".join(trace))
    frames=subprocess.check_output([imageio_ffmpeg.get_ffmpeg_exe(),"-v","error","-nostdin",
        "-i",str(name),"-vf","fps=60,crop=800:2:1056:666","-pix_fmt","rgb24","-f","rawvideo","-"])
    rows=[]
    for i in range(len(frames)//4800):
        line=frames[i*4800:i*4800+2400]
        orange=[1056+x for x,(r,g,b) in enumerate(zip(line[0::3],line[1::3],line[2::3]))
                if r>120 and r>1.17*g and g>1.30*b]
        rows.append((i,round(i/60,4),min(orange,default=-1),max(orange,default=-1)))
    (out/"probe.csv").write_text("frame,time,left,right\n"+"".join(",".join(map(str,r))+"\n" for r in rows))
    distinct=[]
    for row in rows:
        if row[2]>0 and (not distinct or abs(row[2]-distinct[-1][2])>=2):
            distinct.append(row)
    print("Visible left-edge samples",distinct,flush=True)
    if len(distinct)<9:
        return False
    client.tool("layer_shift_time",layers=[path],delta=-42*(FLICKS//FPS))
    time.sleep(4.5)
    return True


def demo(proc,directory,file):
    info=endpoint(proc,directory)
    agents=[Client(proc,info,n) for n in NAMES]
    setup=agents[0]
    time.sleep(2)
    app = AK.NSRunningApplication.runningApplicationWithProcessIdentifier_(proc.pid)
    if app is None:
        raise RuntimeError("Missing BAE window process")
    if not app.isActive():
        app.activateWithOptions_(AK.NSApplicationActivateIgnoringOtherApps)
        time.sleep(0.7)
    guard.check(proc.pid)
    zoom_interface(proc.pid)
    setup.tool("script_run",source=SCENE)
    time.sleep(1.0)
    layers=json.loads(setup.tool("prim_find",prim_type="Layer",limit=16))["matches"]
    paths={item["name"]:item["path"] for item in layers}
    assert set(paths)=={"暖橙","浅紫","深蓝"},paths
    selection=json.loads(setup.tool("selection_get"))
    if set(selection["layers"])!=set(paths.values()) or selection["frame"]!=150:
        raise RuntimeError("Unexpected demo selection or playhead: "+str(selection)[:320])
    reveal_rotation(proc.pid)
    time.sleep(0.7)
    setup.tool("script_run", source="""
        var c = app.project.activeItem;
        for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = false;
        "clear";
    """)
    time.sleep(4.5)
    guard.check(proc.pid)
    if not short_probe(proc,directory,paths["暖橙"],setup): return
    events=[]
    with record(proc,file):
        clock=time.monotonic()
        def mark(agent,what):
            elapsed=round(time.monotonic()-clock,3)
            events.append((elapsed,agent.name,what))
            print(events[-1],flush=True)

        def beat(t):
            time.sleep(max(0, clock+t-time.monotonic()))

        for n,(agent,layer,delta,angle,pos) in enumerate(zip(
                agents,("暖橙","浅紫","深蓝"),(42,54,30),(18,-25,32),
                ([223,247,0],[640,465,0],[1030,260,0]))):
            t=0.8+5.25*n
            beat(t)
            path=paths[layer]
            agent.tool("selection_get")
            mark(agent,"drag")
            agent.tool("layer_shift_time",layers=[path],delta=delta*(FLICKS//FPS))
            beat(t+0.9)
            mark(agent,"in")
            agent.tool("layer_trim",layers=[path],in_point=(90,59,126)[n]*(FLICKS//FPS))
            beat(t+1.9)
            mark(agent,"out")
            agent.tool("layer_trim",layers=[path],out_point=(251,272,293)[n]*(FLICKS//FPS))
            beat(t+2.9)
            mark(agent,"key")
            agent.tool("key_set",path=path,attr="transform:rotation",
                       time=(150-delta)*(FLICKS//FPS),keyframe={"value":{"type":"float","value":angle}})
            beat(t+4.15)
            mark(agent,"position")
            agent.tool("attr_set",path=path,attr="transform:position",value={"type":"vec3","value":pos})
        beat(17.3)
    result=setup.tool("script_run",source=VERIFY)
    counts=json.loads(result)["output"]["result"]
    if counts!="暖橙:1.4:2|浅紫:1.8:2|深蓝:1:2":
        raise RuntimeError("Unexpected layer offsets or key counts: "+str(counts)[:320])
    (file.parent/"timings.json").write_text(json.dumps({"events":events,"result":counts,"keyboard":True},indent=2))
    asset=AV.AVURLAsset.URLAssetWithURL_options_(F.NSURL.fileURLWithPath_(str(file)),None)
    seconds=CM.CMTimeGetSeconds(asset.duration())
    assert len(asset.tracksWithMediaType_(AV.AVMediaTypeVideo))==1
    assert not asset.tracksWithMediaType_(AV.AVMediaTypeAudio)
    assert seconds>=15 and file.stat().st_size>50000, (seconds,file.stat().st_size)
    print("Recorded",round(seconds,2),"seconds")


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--app",type=Path)
    args=parser.parse_args()
    if not os.environ.get("PL_OWNER"): raise RuntimeError("Run under pointer_lock.sh")
    print("Screen recording preflight",Q.CGPreflightScreenCaptureAccess())
    print("Reduce Motion before launch",bool(AK.NSWorkspace.sharedWorkspace().accessibilityDisplayShouldReduceMotion()))
    exe=args.app.resolve(strict=True)
    if not exe.is_file(): raise RuntimeError("Missing candidate executable")
    run=Path(tempfile.mkdtemp(prefix="take-",dir=os.environ["RUNNER_TEMP"]))
    directory=run/"home"
    install(directory,exe)
    with guard.ours(),(run/"app.log").open("xb") as log:
        proc=subprocess.Popen([str(exe),"--log","info,bae_frame=debug"],cwd=run,
           env=isolated(directory),
           stdout=log,stderr=log)
        try:
            print("BAE",proc.pid,flush=True)
            demo(proc,directory,run/"Agent-Companions.mp4")
        except BaseException:
            for line in (run/"app.log").read_text(encoding="utf-8", errors="replace").splitlines()[-24:]:
                if "adapter" in line or "GPU" in line or "skin" in line or "panic" in line:
                    print(line[:200])
            raise
        finally:
            if proc.poll() is None: proc.terminate()
            proc.wait(timeout=8)
    output=HERE/"evidence"
    output.mkdir(exist_ok=True)
    samples=[line.partition(" bae_frame: ")[2] for line in (run/"app.log").read_text(encoding="utf-8",errors="replace").splitlines() if " bae_frame: " in line]
    (output/"frames.txt").write_text("\n".join(samples))
    print("BAE frames",len(samples))
    for name in ("Agent-Companions.mp4","timings.json"):
        if (run/name).exists(): shutil.copyfile(run/name,output/name)


if __name__=="__main__":
    main()
