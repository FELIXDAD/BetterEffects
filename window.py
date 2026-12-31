"""X11 on a disposable Linux runner. No changes to the render path."""
import shutil,os,subprocess as sp,sys,time,json,glob,urllib.request,re,traceback,signal
from pathlib import Path
from PIL import Image,ImageGrab
assert os.environ["GITHUB_ACTIONS"]=="true"
base=Path(sys.argv[1])
exe=Path("target/debug/bae").resolve()
wd=base.parent.parent/("cases"+base.name)
wd.mkdir()
def x(*a):
    return sp.check_output(["xdotool",*map(str,a)],timeout=6,stderr=sp.DEVNULL).decode().strip()
def until(fn,timeout):
    limit=time.monotonic()+timeout
    while time.monotonic()<limit:
        got=fn()
        if got: return got
        time.sleep(.15)
    raise RuntimeError("timeout: "+str(fn))
def framefiles(path):
    return sorted(path.rglob('*.png'),key=lambda f:int(re.findall(r'\d+',f.stem)[-1]))
def newhome(name):
    h=wd/name
    (h/'config').mkdir(parents=True)
    (h/'config/preferences.json').write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"startup_repair.enable_home_screen":False}}))
    f=base/(name+'.calls')
    f.touch()
    return dict(os.environ,BAE_HOME=str(h),BAE_TAKES_MEMORY_LOG=str(f))
def kill(p):
    if p.poll() is None:
        os.killpg(p.pid,signal.SIGTERM)
        try: p.wait(timeout=5)
        except sp.TimeoutExpired:
            os.killpg(p.pid,signal.SIGKILL)
            p.wait()
def shot(name):
    try: ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).save(base/(name+'.png'))
    except Exception as e: print("no screenshot",e)
class Bae:
    def __init__(self,name):
        self.n,self.session=0,None
        env=newhome(name)
        self.home=env['BAE_HOME']
        self.log=base/(name+'.txt')
        self.process=sp.Popen([exe,'--log','info'],stdout=self.log.open('w'),stderr=sp.STDOUT,env=env,start_new_session=True)
    def read(self):
        if self.process.poll()!=None: raise RuntimeError('window exited')
        return self.log.read_text(errors='replace')
    def connect(self):
        def find():
            self.read()
            try:
                for win in x('search','--onlyvisible','--pid',self.process.pid).splitlines():
                    geo=x('getwindowgeometry','--shell',win)
                    if int(re.search('WIDTH=(\\d+)',geo)[1])>500: return win
            except sp.CalledProcessError: pass
        self.win=until(find,60)
        x('windowactivate',self.win)
        x('windowsize',self.win,1480,900)
        x('windowmove',self.win,20,45)
        for _ in range(125):
            if self.endpoint() and ('warm-up done' in self.read() or _>35): break
            time.sleep(.4)
        time.sleep(.6)
    def script(self,src):
        got=self.tool("script_run",source=src)
        print(got[:410])
        return got
    def points(self,key):
        return [s.split() for s in re.findall("POINT "+key+" ([^\\n]+)",self.read())]
    def click(self,p):
        print('click',p)
        x('mousemove','--window',self.win,round(float(p[0])),round(float(p[1])),'sleep',.15,'click',1)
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
        request = urllib.request.Request(at["url"], json.dumps(body).encode(), head)
        with urllib.request.urlopen(request, timeout=30) as answer:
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

scene="""
app.newProject();
function make(n,col){
 var src=app.project.items.addComp(n+"Source",320,180,1,4,30);
 src.layers.addSolid(col,n+"Base",320,180,1,4);
 var l=src.layers.addSolid([1,1,1],n+"Dot",20,42,1,4);
 l.transform.position.setValueAtTime(0,[25,90]);
 l.transform.position.setValueAtTime(4,[290,90]);
 var c=app.project.items.addComp(n,320,180,1,4,30);
 var p=c.layers.add(src);
 p.property("ADBE Effect Parade").addProperty("BAE Takes Memory");
 return c;
}
var t=make("Target",[1,0,0]),o=make("Other",[0,1,0]);
t.openInViewer(); app.project.save(new File(PROJECT)); "created";
"""
lookup="""var t,o;for(var k=1;k<=app.project.numItems;k++){var c=app.project.item(k); if(c.name=="Target")t=c;if(c.name=="Other")o=c;}"""
def cli(name,project,out):
    return sp.Popen([exe,'render',project,'--comp','Target','--frames','all','-o',out/'frame_####.png'],env=newhome(name),stdout=(base/(name+'.txt')).open('w'),stderr=sp.STDOUT,start_new_session=True)
def calls(name):
    return (base/(name+'.calls')).read_text().splitlines()
def exercise(b,out,name,queued):
    until(lambda:len(framefiles(out))>=2,40)
    print("activity begins",len(framefiles(out)),time.time())
    if queued:
        tabs=b.points('TAB')[-50:]
        print('tabs',tabs[-15:])
        for tab in reversed(tabs):
            if any(w in ' '.join(tab[2:]) for w in ['Other','Timeline','时间轴']) and float(tab[1])>385:
                b.click(tab)
                time.sleep(.5)
                break
    print("selection",b.tool('selection_get')[:220])
    x("key","space")
    time.sleep(1.45)
    print("selection",b.tool('selection_get')[:220])
    x("key","space")
    time.sleep(.35)
    r=b.points('RULER')
    if not r:
        b.script(lookup+"o.openInViewer(); 'reveal';")
        time.sleep(.6)
        r=b.points('RULER')
    left,y,right=map(lambda z:round(float(z)),r[-1])
    print("ruler",left,y,right)
    x("mousemove","--window",b.win,left,y,"mousedown",1)
    try:
        for i in range(50):
            x("mousemove","--window",b.win,left+round((right-left)*(i+1)/53),y)
            time.sleep(.039)
            if i==18: shot(name+'-drag')
    finally: x("mouseup",1)
    print("selection",b.tool('selection_get')[:220])
    print("activity ends",len(framefiles(out)),time.time())
def rgb(p):
    with Image.open(p) as im:
        assert im.size==(320,180)
        return im.convert('RGBA').tobytes()
def check(name,out,ref):
    files=framefiles(out)
    print(name,len(files),'outputs')
    assert len(files)==len(ref)==120
    bad=[]
    for i,(a,b) in enumerate(zip(ref,files)):
        if rgb(a)!=rgb(b):
            if not bad: Image.open(b).save(base/(name+'-bad.png'))
            bad.append(i)
    print("DIFF",name,len(bad),bad)
    return bad
def case(name,ref):
    project=wd/(name+'.bae')
    out=wd/(name+'-png')
    out.mkdir()
    b=Bae(name)
    proc=None
    try:
        b.connect()
        source=scene
        if name!='setup':
            shutil.copyfile(wd/'setup.bae',project)
            source='app.open(new File(PROJECT)); "created";'
        for attempt in range(2):
            result=b.script(source.replace("PROJECT",json.dumps(str(project))))
            if 'created' in result: break
            if name!='setup': source=scene
            time.sleep(4)
        until(project.exists,8)
        if name!='setup':
            time.sleep(.8)
            b.script(lookup+"t.openInViewer(); 'target';")
        until(lambda:calls(name),15)
        if name=='setup': return
        viewer='t' if name=='same' else 'o'
        b.script(lookup+viewer+'.openInViewer(); "opened";')
        time.sleep(.7)
        if name!='separate':
            b.script(lookup+"""
var q=app.project.renderQueue.items.add(t);var om=q.outputModule(1);
om.applyTemplate("_HIDDEN X-Factor 8 Premul");om.file=new File(OUTPUT);
""".replace("OUTPUT",json.dumps(str(out/'frame_[####].png')))+viewer+""".openInViewer();app.project.renderQueue.showWindow(true);"queued";""")
            time.sleep(1)
            if not b.points("RENDER"): x('key','ctrl+alt+0')
            pos=until(lambda:b.points('RENDER'),8)[-1]
            time.sleep(.6)
            shot(name+'-ready')
            print(name,'start',time.time(),len(calls(name)))
            b.click(pos)
        else:
            proc=cli('concurrent',project,out)
        if name in ['drag','separate']: exercise(b,out,name,name=='drag')
        until(lambda: len(framefiles(out))>=120,90)
        if proc: assert proc.wait(timeout=20)==0
        time.sleep(.7)
        print(name,'finish',time.time(),len(calls(name)))
        shot(name+'-end')
        assert len(calls('concurrent' if proc else name))>=120
        return check(name,out,ref)
    finally:
        shot(name+'-last')
        if proc:kill(proc)
        kill(b.process)
case('setup',None)
out=wd/'ref'
out.mkdir()
p=cli('reference',wd/'setup.bae',out)
try: assert p.wait(timeout=110)==0
finally: kill(p)
ref=framefiles(out)
print("reference",len(ref),len(calls("reference")))
assert len(ref)==120 and len(calls("reference"))>=120
assert all(rgb(a)!=rgb(b) for a,b in zip(ref,ref[1:]))
print('first pixel',rgb(ref[0])[:4])
results={}
for name in ['same','other','drag','separate']:
    try: results[name]=case(name,ref)
    except Exception: traceback.print_exc()
if len(results)==4: print("COMPLETE",results)
