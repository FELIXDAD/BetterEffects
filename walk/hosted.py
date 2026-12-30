"""Hosted macOS runner only. Send input only to the BAE instance launched here."""
from pathlib import Path
import atexit,glob,json,os,re,shutil,subprocess,sys,time,urllib.request,plistlib,platform
from PIL import Image,ImageGrab
DIR = Path(__file__).resolve().parent
HERE=str(DIR)
ROOT=DIR.parent
MT=HERE+"/mt"
assert os.getenv("GITHUB_ACTIONS")=="true" and sys.platform=="darwin"
sys.path.insert(0,str(ROOT/"tools/windows"))
import extension_pages
PID=[0]
def mt(*a):
    """What sends something is told whose it is, and asks once more itself right before each key (it ends with 9)."""
    r=subprocess.run([MT,*map(str,a)],capture_output=True,text=True,env={**os.environ,'MT_PID':str(PID[0])})
    if r.returncode==9: raise SystemExit('STOPPED: '+r.stderr.strip())
    return r.stdout
def until(f,sec,what=None,every=0.3):
    end=time.time()+sec
    while time.time()<end:
        x=f()
        if x: return x
        time.sleep(every)
    if what: print('  (not in',sec,'s:',what+')',flush=True)
    return None
KEY=dict(a=0,s=1,d=2,f=3,h=4,g=5,z=6,x=7,c=8,v=9,b=11,q=12,w=13,e=14,r=15,y=16,t=17,o=31,u=32,i=34,p=35,l=37,j=38,k=40,n=45,m=46,enter=36,esc=53,space=49,tab=48,delete=51,comma=43,down=125,up=126,home=115,end=119)

def clear(*args):
    if mt("locked").strip() not in ("0","no"): raise SystemExit("screen locked")
    if mt("trusted").strip()!="1": raise SystemExit("Accessibility unavailable")
class Bae:
    def __init__(s,app,out,home=None,settings=None,files=(),lang=None,launch='exec'):
        os.makedirs(out,exist_ok=True); s.out=out; s.n=0; s.session=None; s.shots=getattr(Bae,'count',0)
        s.home=home or out+'/home'
        if not home:
            shutil.rmtree(s.home,True); os.makedirs(s.home+'/config')
        if settings is not None:
            p=s.home+'/config/preferences.json'; os.makedirs(s.home+'/config',exist_ok=True)
            json.dump({'kind':'bae-preferences','version':1,'data':settings},open(p,'w'))
        Bae.starts=getattr(Bae,'starts',0)+1
        s.log=out+f'/bae-{Bae.starts}.txt'
        s.app=app; s.exe=app+'/Contents/MacOS/bae'
        env={**os.environ,'BAE_HOME':s.home,'BAE_CLIPBOARD':'org.bae.market'}
        s.p=subprocess.Popen([s.exe,'--log',os.environ.get('MAC_LOG','info'),*files],stdout=open(s.log,'wb'),stderr=subprocess.STDOUT,env=env); s.pid=s.p.pid
        atexit.register(lambda p=s.p: p.poll() is None and p.kill()); until(s.window,60,"window")
    def windows(s): return json.loads(mt('windows',s.pid) or '[]')
    def window(s): return next((w for w in s.windows() if w['layer']==0 and w['at'][2]>500),None)
    def ready(s): until(s.endpoint,60,'endpoint'); time.sleep(3)
    def front(s):
        for _ in range(8):
            mt('front',s.pid); time.sleep(0.4)
            if int(mt('front'))==s.pid: return True
        raise SystemExit('STOPPED: BAE does not come to the front')
    def place(s,x=0,y=30,w=1920,h=1000): mt('place',s.pid,x,y,w,h); time.sleep(1.5)
    def ax(s): return [dict(role=a[0],name=a[1] or a[2] or (a[3] if a[0]=='AXStaticText' else ''),value=a[3],box=(a[4],a[5],a[4]+a[6],a[5]+a[7]),on=a[8]) for a in json.loads(mt('ax',s.pid) or '[]')]

    def mine(s,at=None):
        clear()
        PID[0]=s.pid
        ids=[int(p) for p in mt("hears",*(at or ())).split()]
        if not ids or ids[0]!=s.pid or (at and ids[1]!=s.pid):
            raise SystemExit("not our window")
    def key(s,k,mods=""):
        s.mine()
        mt("key",KEY[k],mods)
        time.sleep(.25)
    def text(s,t):
        s.mine()
        if t: mt("text",t)
        time.sleep(.45)
    def at(s,x,y):
        s.mine((x,y))
        mt("click",x,y,1,"")
        time.sleep(.5)
    def menu(s,*path):
        """Through the menu bar of this BAE (mbar.m: whole names, never the Apple menu)."""
        import subprocess as S
        s.mine(); clear()
        r=S.run([HERE+'/mbar',str(s.pid),*path],capture_output=True,text=True).stdout.strip(); time.sleep(0.8); 
        if not r.startswith('ok'): print('  (menu',path,r+')',flush=True)
        assert r.startswith('ok'),path
        return True
    def endpoint(s):
        for f in glob.glob(s.home+'/**/mcp-endpoint.json',recursive=True):
            try: d=json.load(open(f))
            except Exception: continue
            if d['pid']==s.pid: return d
    def ask(s,m,params):
        at=until(s.endpoint,30,'endpoint'); s.n+=1; b={'jsonrpc':'2.0','method':m,'params':params}
        if not m.startswith('notifications/'): b['id']=s.n
        h={'Authorization':'Bearer '+at['token'],'Content-Type':'application/json','Accept':'application/json, text/event-stream'}
        if s.session: h['Mcp-Session-Id']=s.session
        with urllib.request.urlopen(urllib.request.Request(at['url'],json.dumps(b).encode(),h),timeout=90) as r:
            s.session=r.headers.get('Mcp-Session-Id') or s.session; d=r.read()
        return json.loads(d) if d.strip() else None
    def tool(s,name,**a):
        if not s.session: s.ask('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'cand','version':'1'}}); s.ask('notifications/initialized',{})
        g=s.ask('tools/call',{'name':name,'arguments':a}); r=g.get('result',g)
        return ''.join(c.get('text','') for c in r.get('content',[])) or json.dumps(g)
    def js(s,src):
        t=s.tool('script_run',source=src)
        try: d=json.loads(t); return d['output']['result'] if 'output' in d else d.get('result',t)
        except Exception: return t
    def panel(s):
        """The system's open or save panel, as a window of BAE's or a service's over it."""
        return next((w for w in json.loads(mt('windows')) if w['layer']<30 and w['at'][2]>300 and (w['owner'].startswith('Open and Save') or 'openAndSave' in w['owner'] or (w['pid']==s.pid and re.search('Save|Open|保存|存储|打开|Import|导入',w['name'] or '') and w['at'][2]<1400))),None)
class Results:
    failed=0
    def add(s,good,text): s.failed+=not good; print('RESULT','ok ' if good else 'BAD',text,flush=True)
class Mac(Bae):
    def ask(s,js,params=None): return s.js(js) if params is None else Bae.ask(s,js,params)
    def script(s,js): return s.tool('script_run',source=js)
    def settle(s,sec=6): time.sleep(.8)
    def all(s): return [a for a in s.ax() if a['name'] and a['box'][2]>a['box'][0]]
    def names(s,pat): return {a['name'] for a in s.all() if re.search(pat,a['name'])}
    def rects(s,pat,inside=None): return sorted((a['box'] for a in s.all() if re.search(pat,a['name']) and (not inside or inside[0]<=a['box'][0]<inside[2] and inside[1]<=a['box'][1]<inside[3])),key=lambda b:(b[1],b[0]))
    def rect(s,pat):
        r=until(lambda:s.rects(pat),6); assert r,'nothing is named '+pat; return r[0]
    def open_market(s):
        if not s.rects('^All Plug-ins$'): s.menu('Window','Plug-in Market')
        assert until(lambda:s.rects('^All Plug-ins$'),30),'no market'; time.sleep(.6)

    def close_market(s):
        if not s.rects("^All Plug-ins$"): return
        left,top,*_=s.rect("^All Plug-ins$")
        print("closing market",left,top,"main",s.main,s.windows(),flush=True)
        for w in s.windows():
            x,y,width,height=w["at"]
            if w["id"]!=s.main and width>370 and height>300 and x<=left<x+width and y<=top<y+height:
                s.at(x+13,y+13)
                break
        if not until(lambda:not s.rects("^All Plug-ins$"),3):
            if s.rects("^Plug-in Market.*Close$"): s.at(*s.middle("^Plug-in Market.*Close$"))
            else: s.key("esc")
        assert until(lambda:not s.rects("^All Plug-ins$"),10),"the market does not close"
        s.settle()
    def cards(s): l,r=s.rect('^All Plug-ins$'),s.rect('^Install from File'); return (l[2]+r[2])/2,r[3]+260
    def shown(s,pat):
        l,r=s.rects('^All Plug-ins$'),s.rects('^Install from File'); found=s.rects(pat)
        if not l or not r: return found[0] if found else None
        l,r=l[0],r[0]
        for b in found:
            card=b[0]>l[2] and b[1]>r[3]  # (What is above what is seen has a place, too.)
            if not card or b[1]>r[3]+50 and b[3]<min(l[1]+690,s.height-60): return b
    def push(s,pat):
        if pat=="^Back$": s.at(*s.middle(pat)); s.settle(); return True
        for turn in range(24):
            b=s.shown(pat)
            if b: s.at((b[0]+b[2])/2,(b[1]+b[3])/2); s.settle(); return True
            s.wheel(12 if turn==0 else -1)
        print('  (without',pat+'; named:',sorted(s.names('^(Install|Allow|Remove|Enabled|Change|Go Back)'))[:40],')',flush=True); s.shot('without '+re.sub(r'\W+',' ',pat)); return False
    def wheel(s,k): s.mine(s.cards()); subprocess.run([HERE+'/wheel',*map(str,s.cards()),str(k)]); time.sleep(.5)
    def top(s): s.wheel(12)
    def down(s): s.wheel(-2)
    def search(s,words):
        b=s.rect('^Install from File'); s.at(s.rect('^All Plug-ins$')[2]+120,(b[1]+b[3])/2); s.key('a','c'); s.key('delete'); s.text(words); s.settle()
    def lit(s,pattern): return bool(s.rects(pattern))
    def shot(s,name):
        time.sleep(1)
        Bae.count=getattr(Bae,'count',0)+1; f=f'{s.out}/{Bae.count:02}_{name}.png'; subprocess.run(['screencapture','-x',f]); return f
    def choose(s,path):
        p=until(s.panel,15,'window for a file'); assert p,'no window for a file: nothing is typed'
        time.sleep(1); s.key('g','cs'); time.sleep(1); s.text(path); time.sleep(1); s.key('enter'); time.sleep(1.2); s.shot('a file is chosen'); s.key('enter'); until(lambda:not s.panel(),15)
        return p

    def install(s,name,plugin,asks):
        s.page("All Plug-ins")
        s.search(name)
        assert s.push("^Install "+name+"$")
        if asks: s.allow(name,plugin)
        there=until(lambda: current(s,plugin,"1.0.0"),60)
        s.settle()
        s.shot("installed "+name)
        s.results.add(bool(there),name+" is installed from the market")
    def middle(s,pat):
        x,y,a,b=s.rect(pat)
        return ((x+a)/2,(y+b)/2)
    def from_file(s,name,plugin,file,version="1.0.0",previous=None,asks=True):
        s.page("Installed")
        assert s.push("^Install from File")
        s.choose(file)
        if asks: s.allow(name,plugin,previous)
        there=until(lambda: current(s,plugin,version,previous),45)
        s.settle()
        s.shot("installed "+name)
        s.results.add(bool(there),name+" "+version+" is installed from a file")

class Hand:
    def __init__(s,d): s.d=d
    def click(s,xy): s.d.at(*xy)
    def go(s,xy): s.d.mine(xy); mt("move",*xy)
    def wheel(s,xy,k): s.d.wheel(k)

def ask(d,script): return d.js(script)
def viewer(d):
    rects=d.rects("^(Composition|合成)$")
    rects=[b for b in rects if b[2]-b[0]>200 and b[3]-b[1]>120]
    if not rects: return ImageGrab.grab(bbox=d.preview)
    return ImageGrab.grab(bbox=tuple(map(int,max(rects,key=lambda b:(b[2]-b[0])*(b[3]-b[1])))))

# Reuse the same checks, mock panel and sample version transitions on both hosts.
source=(ROOT/"tools/windows/market_kinds.py").read_text()
shared=source[source.index('SETTINGS = '):source.index('def main():')]
Market=object
CATEGORY="BAE Test"
exec(compile(shared,'market_kinds.py','exec'))
class Driver(Mac,Person):
    def __init__(s,app,out,results):
        Bae.__init__(s,app,out,settings=SETTINGS)
        s.bae=s
        s.hand=Hand(s)
        s.results=results
        s.ready()
        s.front()
        s.ax()
        width,height=ImageGrab.grab().size
        s.preview=(int(width*.18),int(height*.2),int(width*.68),int(height*.6))
        s.height=height
        print("display",width,height)
        s.place(0,30,min(width,1920),min(height-75,1000))
        s.main=s.window()['id']
        s.shot("ready")

def paint(folder,color):
    contents=folder/"mac"/"TestPaint.plugin"/"Contents"
    exe=contents/"MacOS"/"TestPaint"
    exe.parent.mkdir(parents=True,exist_ok=True)
    plist={"CFBundleExecutable":"TestPaint","CFBundlePackageType":"BNDL","CFBundleIdentifier":"com.example.paint","CFBundleVersion":"1"}
    (contents/"Info.plist").write_bytes(plistlib.dumps(plist))
    subprocess.run(["rustc","--edition","2024","--crate-type","cdylib","-C","panic=abort","-o",str(exe),str(ROOT/"tools/windows/test_plug_in.rs")],check=True,
        env={**os.environ,"PLUG_IN_NAME":"Test Paint","PLUG_IN_COLOR":",".join(map(str,color))})

def main():
    clear()
    app,out=map(os.path.abspath,sys.argv[1:3])
    exe=app+"/Contents/MacOS/bae"
    work=Path(out,"made")
    page=work/"page"
    home=str(work/"packer")
    made=extension_pages.make(str(work/"home"),{"one":PAGE},extension_pages.FIELD,360)
    shutil.copytree(made,page/"extension")
    panel=MANIFEST.format(id="page",name="Test Page",more='[[ae_extension]]\nid = "page"\nname = "Test Page"\nfolder = "extension"\n')
    page_file=package(exe,home,page,panel)
    native=MANIFEST.format(id="paint",name="Test Paint",more='platforms = ["macos-aarch64"]\n[[ae_plugin]]\nid = "paint"\nname = "Test Paint"\nmacos = "mac"\n')
    paints=[]
    for version,color in [("1.0.0",PAINT),("1.1.0",CYAN)]:
        paint(work/"paint",color)
        paints.append(package(exe,home,work/"paint",native.replace("1.0.0",version)))
    dots=shutil.copytree(ROOT/"plugins/market/signal-dots",work/"signal-dots")
    manifest=(dots/"bae-plugin.toml").read_text()
    font_file=package(exe,home,dots,manifest.replace('version = "1.0.0"','version = "1.1.0"'))
    results=Results()
    global press
    d=Driver(app,out,results)
    press=lambda k:d.key("esc")
    try:
        print(d.script(COMP+";"+SELECT%"false")[:200])
        d.settle()
        for step in (skin,lambda d,r:font(d,r,font_file),script,lambda d,r:extension(d,r,page_file),lambda d,r:effect(d,r,*paints),details):
            try: step(d,results)
            except Exception as e:
                results.add(False,str(e)[:320])
                d.shot("stopped")
                if d.p.poll() is not None: raise
                d.key("esc")
                print("after failure",d.windows(), sorted(d.names("^(Install|Open|Allow|Remove|Enabled|Go Back)"))[:30])
                if d.rects("^All Plug-ins$"): d.close_market()
        results.add(d.p.poll() is None,"BAE still runs")
    finally:
        if d.p.poll() is None: d.p.kill()
    print("RESULT failed",results.failed)
    sys.exit(bool(results.failed))
main()
