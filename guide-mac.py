"""One isolated replacement and guide pass beside the combined market test."""
from pathlib import Path
import tempfile, sys, glob, shutil, json, os, subprocess, time, urllib.request
from PIL import Image
assert sys.platform=="darwin" and os.environ.get("GITHUB_ACTIONS")=="true"
class App:
    n, session = 0, None

    def endpoint(self):
        for file in glob.glob(os.path.join(self.home, "**", "mcp-endpoint.json"), recursive=True):
            there = json.load(open(file, encoding="utf-8"))
            if there["pid"] == self.process.pid:
                return there
        return None

    def ask(self, method, params):
        for _ in range(100):
            at = self.endpoint()
            if at:
                break
            time.sleep(0.2)
        self.n += 1
        note = method.startswith("notifications/")
        body = {"jsonrpc": "2.0", "method": method, "params": params}
        if not note:
            body["id"] = self.n
        head = {"Authorization": "Bearer " + at["token"], "Content-Type": "application/json",
                "Accept": "application/json, text/event-stream"}
        if self.session:
            head["Mcp-Session-Id"] = self.session
        import urllib.parse
        assert urllib.parse.urlparse(at['url']).hostname in ('localhost','::1','127.0.0.1')
        request = urllib.request.Request(at["url"], json.dumps(body).encode(), head)
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=30) as answer:
            self.session = answer.headers.get("Mcp-Session-Id") or self.session
            data = answer.read()
        return json.loads(data) if data.strip() else None

    def tool(self, name, **arguments):
        if not self.session:
            self.ask("initialize", {"protocolVersion": "2025-03-26", "capabilities": {},
                                    "clientInfo": {"name": "paste-keys", "version": "1"}})
            self.ask("notifications/initialized", {})
        got = self.ask("tools/call", {"name": name, "arguments": arguments})
        result = got.get("result", got)
        return "".join(c.get("text", "") for c in result.get("content", [])) or json.dumps(got)

    def script(self, source):
        return self.tool("script_run", source=source)


d=App()
out=Path("evidence").resolve()
out.mkdir(exist_ok=True)
def mt(*args):
    return subprocess.check_output(["./mt",*map(str,args)],env={**os.environ,"MT_PID":str(d.process.pid),"MT_ALSO":""},text=True,timeout=10).strip()
def ax():
    return json.loads(mt("ax",d.process.pid) or "[]")
def find(name):
    for _,title,desc,val,x,y,w,h,_ in ax():
        if w>0 and h>0 and name.lower() in [s.strip().lower() for s in (title,desc,val)]:
            return (int(x+w/2),int(y+h/2))
def click(name,right=False):
    for _ in range(10):
        p=find(name)
        if p:break
        time.sleep(.25)
    if not p:
        shot("missing-"+name.replace(" ","-"))
        raise RuntimeError("no visible item "+name)
    mt("rclick" if right else "click",*p)
    time.sleep(.65)
def shot(name):
    time.sleep(.55)
    subprocess.run(["screencapture","-x","-D","1",out/("pen-"+name+".png")],check=True)
    (out/("pen-"+name+".json")).write_text(json.dumps(ax()))
    print("SHOT",name,flush=True)
def comp_rect():
    screen=Image.open(out/"pen-comp.png").convert("RGB")
    if screen.width>=2048 and screen.height>=1536:screen=screen.resize((screen.width//2,screen.height//2))
    rows=[]
    for y in range(int(.15*screen.height),int(.77*screen.height),4):
        xs=[]
        for x in range(int(.14*screen.width),int(.88*screen.width),4):
            r,g,b=screen.getpixel((x,y))
            if b>133 and b>g+25 and g>r+25:xs.append(x)
        if len(xs)>20: rows.append((xs[0],y,xs[-1]))
    assert len(rows)>7
    return (sorted(r[0] for r in rows)[len(rows)//2], rows[0][1],
            sorted(r[2] for r in rows)[len(rows)//2], rows[-1][1])
def report(stage):
    print(stage,d.script("""
    var l=app.project.activeItem.layer(1), ms=l.property("ADBE Mask Parade");
    [ms.numProperties,ms.property(1).property("ADBE Mask Shape").value.vertices.length,
    ms.property(1).property("ADBE Mask Shape").value.vertices].join("|");
    """)[:550],flush=True)

with tempfile.TemporaryDirectory(prefix="viewer-guide-") as root:
    d.home=os.path.join(root,"data")
    os.makedirs(os.path.join(root,"Documents"))
    os.makedirs(os.path.join(d.home,"config"))
    with open(os.path.join(d.home,"config","preferences.json"),"w") as f:
        json.dump({"kind":"bae-preferences","version":1,"data":{
            "startup_repair.enable_home_screen":False,"appearance.language":"en",
            "appearance.show_tool_tips":False,"previews.cache_frames_when_idle":False}}, f)
    for folder in ("bspline","framing","portrait-safe"):
        shutil.copytree("plugins/examples/"+folder,os.path.join(d.home,"plugins",folder))
    log=open(out/"pen-host.log","wb")
    d.process=subprocess.Popen(["target/debug/bae","--log","info"], stdout=log,stderr=log,
        env={**os.environ,"HOME":root,"BAE_HOME":d.home,"BAE_LANG":"en"})
    try:
        for _ in range(100):
            if d.endpoint():break
            assert d.process.poll() is None
            time.sleep(.28)
        assert d.endpoint()
        mt("front",d.process.pid)
        mt("place",d.process.pid,0,30,1024,728)
        ax()
        time.sleep(2.)
        print(d.script("""
        var c=app.project.items.addComp("Curve",960,540,1,4,25);
        var l=c.layers.addSolid([0.11,0.46,0.78],"Ribbon",680,250,1,4);
        l.label=1;c.openInViewer();l.selected=true;"made";
        """)[:300],flush=True)
        time.sleep(1.7)
        shot("comp")
        # Guides remain screen-only and do not execute a panel or a command.
        for item,tag in [("Rule of Thirds","thirds"),("Portrait Safe Area","safe")]:
            try:
                click("Choose grid and guide options")
                shot("menu-"+tag)
                click(item)
                shot(tag)
            except RuntimeError as err:
                print(err,flush=True)
                mt("key",53)
        click("Pen Tool",True)
        shot("flyout")
        click("B-Spline Pen")
        x,y,r,b=comp_rect()
        def pt(u,v):return int(x+(r-x)*u),int(y+(b-y)*v)
        for u,v in ((.1,.7),(.28,.18),(.55,.75),(.86,.2)):
            mt("click",*pt(u,v))
            time.sleep(.36)
        shot("points")
        report("added")
        mt("drag",*pt(.55,.75),*pt(.60,.9))
        shot("drag")
        report("dragged")
        mt("key",6,"c")
        shot("undo")
        report("undo")
        mt("key",41,"co")
        time.sleep(.65)
        if find("Previews"): click("Previews")
        shot("prefs")
    finally:
        if d.process.poll() is None:d.process.kill()
        d.process.wait()
        log.close()
