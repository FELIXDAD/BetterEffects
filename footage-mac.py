"""Isolated extension footage smoke test for GitHub macOS runners with ./mt."""
import json, os, re, runpy, subprocess as sp, sys, tempfile, time
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="darwin"
from PIL import Image
sys.path.insert(0,"tools/market")
from check import run

exe=Path("target/debug/bae").resolve()
out=Path("evidence").resolve()
out.mkdir(exist_ok=True)
work=Path(tempfile.mkdtemp(dir=os.environ["RUNNER_TEMP"],prefix="footage-")).resolve()
user=work/"client"
home=work/"app"
(user/"Documents").mkdir(parents=True)
(home/"config").mkdir(parents=True)
(home/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"updates.check_automatically":False,"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False}}))
os.environ.update(HOME=str(user),BAE_HOME=str(home),BAE_LANG="en")
grid=runpy.run_path("plugins/examples/footage/make.py")["grid"]()
sample=work/"picture"
sample.mkdir()
(sample/"grid.png").write_bytes(grid)
manifest=Path("docs/plugins/market-footage.en.md").read_text().split("```toml\n",1)[1].split("\n```",1)[0]
(sample/"bae-plugin.toml").write_text(manifest+"\n")

def stop(p):
    if p.poll() is None:p.terminate()
    try:p.wait(5)
    except sp.TimeoutExpired:p.kill()

def mt(*args):
    return sp.check_output(['./mt',*map(str,args)],env=dict(os.environ, MT_PID=str(app.pid)),text=True,timeout=22).strip()
def until(get,wait=15):
    end=time.monotonic()+wait
    while time.monotonic()<end:
        assert app.poll() is None, f'host exited {app.returncode}'
        res=get()
        if res:return res
        time.sleep(.28)
    return None
def ax():
    return json.loads(mt('ax',app.pid) or '[]')
def shot(name):
    sp.run(['screencapture','-x',out/(name+'.png')],check=False)
    (out/(name+'.json')).write_text(json.dumps(ax(),indent=1))

def run_js(source):
    import urllib.request,urllib.parse
    def endpoint():
        for f in home.rglob('mcp-endpoint.json'):
            d=json.loads(f.read_text('utf-8'))
            if d.get('pid')==app.pid:return d
    ep=until(endpoint,10)
    if not ep:raise RuntimeError('No app endpoint')
    assert urllib.parse.urlparse(ep['url']).hostname in ('127.0.0.1','localhost','::1')
    headers={'Authorization':'Bearer '+ep['token'],'Accept':'application/json, text/event-stream','Content-Type':'application/json'}
    def send(method,params,n=None):
        data={'jsonrpc':'2.0','method':method,'params':params}
        if n is not None:data.update(id=n)
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(urllib.request.Request(ep['url'],json.dumps(data).encode(),headers),timeout=15) as result:
            if result.headers.get('Mcp-Session-Id'):
                headers['Mcp-Session-Id']=result.headers['Mcp-Session-Id']
            if n is not None:return json.loads(result.read())
    send('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'check','version':'1'}},1)
    send('notifications/initialized',{})
    response=send('tools/call',{'name':'script_run','arguments':{'source':source}},2)
    result=response.get('result',{})
    assert not result.get('isError'), 'fixture script failed'
    text=''.join(c.get('text','') for c in result.get('content',[]))
    try:return str(json.loads(text)['output']['result'])
    except Exception:return text

def plugin(*args):
    status, info=run(exe,home,*map(str,args))
    assert not status and not info.get("not_here"), (args,info)
    return info

def rect(label,below=0):
    matches=[(x,y,w,h) for role,t,d,v,x,y,w,h,en in ax() if y>below and w>6 and h>4 and any(s.strip()==label for s in (t,d,v))]
    return max(matches,key=lambda r:r[2]) if matches else None

def picture():
    r=until(lambda:rect("Effects & Presets"),10)
    assert r,"Effects & Presets missing"
    x,y,w,h=r
    mt("click",x+w/2,y+h/2)
    time.sleep(.6)
    x,y,w,h=rect("Effects & Presets")
    mt("click",x+50,y+h+14)
    mt("key",0,"c")
    mt("text","two-tone")
    time.sleep(.6)
    shot("footage-search")
    row=until(lambda:rect("Two-tone grid",y+h+18),8)
    assert row,"picture missing from effects search"
    x,y,w,h=row
    X,Y,W,H=max((e["at"] for e in json.loads(mt("windows",app.pid)) if e["layer"]==0),key=lambda q:q[2]*q[3])
    mt("drag",x+w/2,y+h/2,X+W*.46,Y+H*.36,.65)
    time.sleep(1.0)
    count='var n=-1;for(var i=1;i<=app.project.numItems;i++)if(app.project.item(i).name=="C")n=app.project.item(i).numLayers;n;'
    assert until(lambda:run_js(count) in ("2","2.0"),10),"drop did not add layer"
    shot("footage-drag")
    assert [f.read_bytes() for f in (home/"data/BAE Footage").glob("*.png")]==[grid],"no staged image"
    result=run_js("app.project.save(new File("+json.dumps(str(film))+"));'saved';")
    assert "saved" in result and until(film.exists,10),result[:120]
    assert [f.read_bytes() for f in (work/"BAE Footage").glob("*.png")]==[grid],"no project image"
    time.sleep(.7)
    shot("footage-save")

film=work/"Film.bae"
spec=plugin("info",sample)
plugin("install",sample,*(["--approve",spec["approval"]] if "approval" in spec else []))
limited={k:os.environ[k] for k in ('PATH','HOME','TMPDIR','BAE_HOME','BAE_LANG') if k in os.environ}
app=sp.Popen([exe,"--log","info"],env=limited,stdout=open(work/"host.log","wb"),stderr=sp.STDOUT)
try:
    assert until(lambda:any(w["at"][2]>500 for w in json.loads(mt("windows",app.pid))),30)
    mt("front",app.pid)
    ax()
    time.sleep(1.5)
    assert "made" in run_js('var c=app.project.items.addComp("C",640,360,1,1,25);c.layers.addSolid([1,0,0],"Red",640,360,1);c.openInViewer();"made";')
    time.sleep(1)
    picture()
except Exception:
    if app.poll() is None:shot("footage-error")
    raise
finally:
    stop(app)
plugin("remove",spec["id"])
(home/"data/BAE Footage").rename(work/"staging-inaccessible")
pic=out/"footage-reopened.png"
sp.run([exe,"render",film,"--comp","C","-o",pic],env=dict(limited,BAE_HOME=str(work/"peer")),timeout=32,check=True)
im=Image.open(pic).convert("RGB")
a,b=im.getpixel((316,176)),im.getpixel((324,176))
assert max(abs(i-j) for i,j in zip(a,b))>45 and max(a[1],b[1])>120,(a,b)
(out/"footage-result.json").write_text(json.dumps({"layer_count":2,"copies":1,"removed":True,"peer_pixels":[a,b]}))
print("PASS footage: drag, first save, remove and render with a fresh peer",a,b)
