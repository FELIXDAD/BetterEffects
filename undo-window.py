from pathlib import Path
import os,json,time,subprocess as sp,glob,urllib.request,sys,re
from PIL import Image,ImageGrab
out=Path('proof').resolve()
out.mkdir(exist_ok=True)
home=Path(os.environ['BAE_HOME'])
(home/'config').mkdir(parents=True,exist_ok=True)
(home/'config/preferences.json').write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False}}))
class Service:
    def __init__(self):
        self.home=str(home)
        self.n=0
        self.session=None
# Use the same MCP client as the other real window tests.
client=Path('tools/windows/bae_window.py').read_text()
exec('class TestClient(Service):\n'+client[client.index('    def endpoint(self):'):client.index('    def layers(self):')].replace('paste-keys','editor'))
app=TestClient()
app.process=sp.Popen([sys.argv[1]],stderr=open("trace","wb"),stdout=open("stdout","wb"))
def wait(func,why,seconds=40):
    until=time.monotonic()+seconds
    while time.monotonic()<until:
        assert app.process.poll() is None, "terminated"
        v=func()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(why)
def x(*args):
    sp.check_call(["xdotool",*map(str,args)])
def find():
    got=sp.run(["xdotool","search","--onlyvisible","--name","BAE"],capture_output=True,text=True)
    return got.stdout.splitlines()[0] if got.stdout else None
def click(loc):
    x("mousemove",*map(round,loc),"sleep",0.32,"mousedown","1","sleep",0.22,"mouseup","1","sleep",0.4,"mousemove",3,3)
def trace():
    return Path('trace').read_text(errors='replace')[-160000:]
def layers():
    eyes={}
    for m in re.finditer(r'TRACE_EYE (\d+) (\S+) (true|false) (\S+) (\S+) (\S+)',trace()):
        i,path,on,opacity,x,y=m.groups()
        eyes[int(i)]=(path,on=='true',float(opacity),(float(x),float(y)))
    return eyes
def history():
    data=trace().split('TRACE_HIST ')
    if len(data)<2: return []
    last=data[-1]
    n=int(last.split()[0])
    rows=re.findall(r'TRACE_ROW (\d+) (\S+) (\d+) (.*)',last)
    if len(rows)!=n: return []
    return rows
def snap(name):
    time.sleep(2)
    pic=ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert('RGB')
    pic.save(out/(name+'.png'))
    print(name, [(i,e[1],e[2]) for i,e in sorted(layers().items())], history()[-3:])
    return pic
def act(command,**args):
    text=app.tool(command,**args)
    print(command,text[:190])
    return text
def check(enabled,opacity,undos,available):
    def right():
        eyes=layers()
        rows=history()
        return (len(eyes)==6 and [e[1] for _,e in sorted(eyes.items())]==enabled and
            [e[2] for _,e in sorted(eyes.items())]==opacity and
            int((trace().split("TRACE_HIST ")[-1]).split()[3])==undos and
            len([1 for i,w,s,l in rows if w=='agent:editor' and int(s)>0])==available)
    wait(right,'incorrect timeline, history or author',25)
try:
    win=wait(find,'no native window',100)
    x("windowsize",win,1800,1020,"windowmove",win,0,0,"windowfocus",win)
    wait(app.endpoint,'no endpoint',60)
    time.sleep(4)
    act("script_run", source="var c=app.project.items.addComp(\"Undo\", 720, 240, 1, 4, 25);\nvar colors=[[1,0,0],[0,1,0],[0,0,1],[1,1,0],[0,1,1],[1,0,1]];\nfor (var i=5;i>=0;i--) {\n    var l=c.layers.addSolid(colors[i],\"Band \"+(i+1),116,240,1,4);\n    l.property(\"Transform\").property(\"Position\").setValue([60+120*i,120]);\n}\nc.openInViewer();\n\"ready\";")
    wait(lambda:len(layers())==6,'no timeline',45)
    x('windowfocus',win)
    base=snap('00-base')
    on=[True]*6
    opacity=[100]*6
    check(on,opacity,0,1)
    def eye(i):
        click(layers()[i][3])
        on[i]=False
        wait(lambda: not layers()[i][1],f'eye {i}')
    def edit(i,n):
        act('attr_set',path=layers()[i][0],attr='transform:opacity',value={'type':'float','value':n})
        opacity[i]=n
        check(on,opacity,0,2+i)
    eye(5)
    eye(4)
    edit(0,20)
    eye(3)
    edit(1,35)
    edit(2,50)
    pics=[snap('01-before')]
    ids=[int(s) for i,w,s,l in history() if w=='agent:editor' and int(s)>0]
    assert len(ids)==4,ids
    for i in range(3):
        x('key','--clearmodifiers','ctrl+z')
        on[3+i]=True
        check(on,opacity,i+1,4)
        pics.append(snap(f'0{i+2}-ctrl-z'))
    middle=ids[2]
    buttons=re.findall(r'TRACE_BUTTON '+str(middle)+r' (\S+) (\S+)',trace())
    click(tuple(map(float,buttons[-1])))
    opacity[1]=100
    check(on,opacity,3,3)
    pics.append(snap('05-history'))
    kept=[int(s) for i,w,s,l in history() if w=='agent:editor' and int(s)>0]
    assert kept==ids[:2]+ids[3:], (ids,kept)
    # Locate each original colour in the actual native viewer. Use only its
    # interior pixels, well above the timeline and to the left of History.
    for i,channels in enumerate([(0,),(1,),(2,),(0,1),(1,2),(0,2)]):
        area=[(x,y) for x in range(30,1200,4) for y in range(125,645,4)
              if all((v>238 if c in channels else v<18) for c,v in enumerate(base.getpixel((x,y))))]
        assert len(area)>70,(i,len(area))
        def level(pic):
            values=sorted(pic.getpixel(xy)[channels[0]] for xy in area)
            return values[len(values)//2]
        values=[level(pic) for pic in pics]
        print('BAND',i,values)
        if i<3:
            assert max(values[:4])-min(values[:4])<5 and 10<values[0]<231
            assert values[-1]>238 if i==1 else abs(values[-1]-values[0])<5
        else:
            assert max(values[:i-2])<70 and min(values[i-2:])>238
    print('REAL WINDOW PASS')
finally:
    if app.process.poll() is None:
        snap('last')
        app.process.terminate()
    (out/'events.txt').write_text('\n'.join(l for l in trace().splitlines() if 'TRACE_' in l)[-35000:])
    print((out/'events.txt').read_text()[-1250:])
