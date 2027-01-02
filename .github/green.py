from pathlib import Path
import ctypes as C, json, os, psutil, subprocess as sp, time, win32job as j
MB=1<<20
import sys,statistics,shutil,hashlib
here=Path.cwd()
mode=sys.argv[1]
source='base' if mode=='control' else 'trial'
exe=next((here/source).rglob('bae.exe'))
runner=next((here/source).rglob('bae-aex-runner.exe'))
fx=here/'fx/plugins/Commit.aex'
out=here/('out-'+mode)
out.mkdir()
env=dict(os.environ,BAE_HOME=str(out/'home'),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH='',BAE_LANG='en',BAE_GPU_VALIDATION='0',BAE_LOG='info')
def left():
    data=(C.c_size_t*16)()
    assert C.windll.psapi.GetPerformanceInfo(C.byref(data),C.sizeof(data))
    return (data[2]-data[1])*data[10]//MB
def log(p,tag):
    try:
        m=psutil.Process(p.pid).memory_info()
        print(tag,p.pid,'private MiB',round(m.private/MB,1),'RSS MiB',round(m.rss/MB,1),'available commit MiB',left())
    except psutil.NoSuchProcess:
        pass
def job(mb):
    h=j.CreateJobObject(None,'BAE-commit-check-'+str(os.getpid()))
    set_limit(h,mb)
    return h
def set_limit(h,mb):
    typ=j.JobObjectExtendedLimitInformation
    limit=j.QueryInformationJobObject(h,typ)
    limit['BasicLimitInformation']['LimitFlags']=j.JOB_OBJECT_LIMIT_JOB_MEMORY|j.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    limit['JobMemoryLimit']=mb*MB
    j.SetInformationJobObject(h,typ,limit)
def start(h,cmd,tag,**kw):
    p=sp.Popen(cmd,cwd=out,creationflags=4,stdout=(out/(tag+'.txt')).open('wb'),stderr=sp.STDOUT,stdin=sp.PIPE,env=dict(env,**kw))
    try:
        j.AssignProcessToJobObject(h,int(p._handle))
        psutil.Process(p.pid).resume()
    except Exception:
        p.kill()
        raise
    return p
def run(h,cmd,tag,stdin=b''):
    p=start(h,cmd,tag)
    p.stdin.write(stdin)
    p.stdin.close()
    end=time.monotonic()+80
    high=0
    while p.poll() is None:
        assert left()>=4096 and time.monotonic()<end
        try:
            high=max(high,psutil.Process(p.pid).memory_info().private)
        except psutil.NoSuchProcess:
            break
        time.sleep(.025)
    code=p.wait(2)
    raw=(out/(tag+'.txt')).read_bytes()
    print(tag,'exit',hex(code & 0xffffffff),'peak private MiB',round(high/MB,2),'last lines',raw[-680:].decode(errors='replace'))
    return code,high
def fixture():
    scene=out/'test.bae'
    source="""var c=app.project.items.addComp('Check',1920,1080,1,1,25);
    c.layers.addSolid([.5,.4,.7],'color',1920,1080,1,1); c.name"""
    if mode=='idle':
        from PIL import Image
        f=out/'source.png'
        Image.new('RGB',(200,120),(123,150,30)).save(f)
        source+=';app.project.importFile(new ImportOptions('+json.dumps(str(f))+')).primPath;'
    def req(n,m,p):
        return json.dumps(dict(jsonrpc="2.0",method=m,params=p,**({'id':n} if n else {})))
    msg=[req(1,'initialize',dict(protocolVersion='2025-06-18',capabilities={},clientInfo=dict(name='check',version='1'))),
         req(None,'notifications/initialized',{}),req(2,'tools/call',dict(name='sublayer_set_edit_target',arguments=dict(id='root'))),
         req(3,'tools/call',dict(name='script_run',arguments=dict(source=source,time_limit=30)))]
    code,_=run(h,[exe,'mcp',scene,'--create','--permission','any-layer'],'create',('\n'.join(msg)+'\n').encode())
    assert not code and scene.exists()
    return scene
def export(h,tag):
    return run(h,[exe,'render',scene,'--comp','Check','--frames','0-1','-o',out/(tag+'_####.tif'),'--format','tiff','--depth','8','--json'],tag)

import http.client,re,threading,win32gui,win32process
clock=time.monotonic
class Channel:
    def __init__(self,endpoint,deadline):
        m=re.fullmatch(r'http://127\.0\.0\.1:(\d+)/mcp',endpoint['url'])
        if not m:
            raise RuntimeError('Expected the app on loopback')
        self.port=int(m.group(1))
        self.deadline=deadline
        self.headers={'Content-Type':'application/json','Authorization':'Bearer '+endpoint['token'],
                      'Accept':'application/json, text/event-stream'}
        self.n=0

    def request(self,method,params):
        self.n+=1
        data={'jsonrpc':'2.0','method':method,'params':params}
        if not method.startswith('notifications/'):
            data['id']=self.n
        left=self.deadline-clock()
        if left<=0:
            raise TimeoutError('No time left for the UI thread')
        h=http.client.HTTPConnection('127.0.0.1',self.port,timeout=min(8,left))
        try:
            h.request('POST','/mcp',json.dumps(data),self.headers)
            r=h.getresponse()
            body=r.read()
            if r.status//100!=2:
                raise RuntimeError('App returned HTTP '+str(r.status))
            if r.getheader('Mcp-Session-Id'):
                self.headers['Mcp-Session-Id']=r.getheader('Mcp-Session-Id')
            if 'id' not in data:
                return
            m=json.loads(body)
            if m.get('id')!=self.n or m.get('error') or m['result'].get('isError'):
                raise RuntimeError('UI request did not succeed')
            return m['result']
        finally:
            h.close()

    def initialize(self):
        self.request('initialize',{'protocolVersion':'2025-03-26','capabilities':{},
                                   'clientInfo':{'name':'bae-release-check','version':'1'}})
        self.request('notifications/initialized',{})

    def script(self,source):
        answer=self.request('tools/call',{'name':'script_run','arguments':{'source':source}})
        info=answer.get('structuredContent')
        if not isinstance(info,dict):
            text=''.join(v.get('text','') for v in answer.get('content',[]))
            info=json.loads(text)
        if info.get('ok')!=True:
            raise RuntimeError('Script did not receive a successful result')
        return info


def connect(p,timeout):
    ep=out/'home/state/mcp-endpoint.json'
    end=clock()+timeout
    while clock()<end and p.poll() is None:
        if ep.exists():
            try:
                data=json.loads(ep.read_text())
                if data['pid']==p.pid:
                    ch=Channel(data,clock()+150)
                    ch.initialize()
                    return ch
            except (ValueError,OSError) as exc: pass
        time.sleep(.2)
    raise RuntimeError('No live UI endpoint')
def dialogs(p):
    wins=[]
    def visit(w,_):
        if win32process.GetWindowThreadProcessId(w)[1]==p.pid and win32gui.GetClassName(w)=='#32770':
            wins.append(w)
        return True
    win32gui.EnumWindows(visit,None)
    return wins
def caption(w):
    labels=[]
    def visit(child,_):
        buf=C.create_unicode_buffer(2048)
        C.windll.user32.SendMessageW(C.c_void_p(child),13,2048,buf)
        labels.append(buf.value)
        return True
    win32gui.EnumChildWindows(w,visit,None)
    return ' '.join(labels)
def notes(p):
    print('UI exit',hex(p.returncode&0xffffffff) if p.returncode!=None else 'still running')
    for f in [out/'ui.txt',*sorted((out/'home/logs').glob('*.log'))[-1:]]:
        print('last messages',f.read_bytes()[-630:].decode(errors='replace'))
    print('Reports',[(p.suffix,p.stat().st_size) for p in (out/'home').rglob('*') if p.is_file() and 'crash' in str(p)])
def app(h):
    p=start(h,[exe,scene],'ui',BAE_LOG='info,bae_frame=debug,bae_why=debug')
    try:
        ch=connect(p,80)
        print('app ready',ch.script("app.version")['output']['result'])
        edit="var c=app.project.items.addComp('UnsavedMark',128,128,1,1,25); c.layers.addSolid([.7,.1,.7],'Marker',128,128,1,1); c.name"
        result=ch.script(edit)['output']['result']
        print('change',result)
        assert result=='UnsavedMark'
        time.sleep(2)
        return p,ch
    except Exception:
        notes(p)
        raise

def ask(ch):
    try:
        # A normal render request while the system is at the isolate's commit limit.
        answer=ch.request('tools/call',{'name':'render_frame','arguments':{'comp':'/comps/Check','frame':0,'scale':1.0}})
        print('render returned',len(str(answer)))
    except Exception as exc:
        print('render interrupted',type(exc).__name__)

def probe_open(pid):
    import uiautomation as auto
    # AccessKit: find the actual Open Project button, without global keystrokes or focus.
    end=clock()+60
    printed=set()
    while clock()<end:
        roots=[w for w in auto.GetRootControl().GetChildren() if w.ProcessId==pid]
        for root in roots:
            try:
                for control,depth in auto.WalkControl(root,includeTop=True,maxDepth=24):
                    name=control.Name
                    if not name:
                        continue
                    if len(printed)<5 or any(s in name for s in ('Crash Repair','copy of your project','Open Project','Safe Mode','Continue')):
                        print('UI control',control.ControlTypeName,repr(name[:65]))
                    printed.add(name)
                    if name=='Open Project' and control.ControlTypeName=='ButtonControl' and any(
                        ('Crash Repair' in t or 'last session' in t or 'copy of your project' in t) for t in printed):
                        try:
                            control.GetInvokePattern().Invoke()
                        except Exception:
                            rect=control.BoundingRectangle
                            point=((rect.left+rect.right)//2,(rect.top+rect.bottom)//2)
                            w=root.NativeWindowHandle
                            x,y=win32gui.ScreenToClient(w,point)
                            for m,k in ((0x200,0),(0x201,1),(0x202,0)):
                                win32gui.PostMessage(w,m,k,(y<<16)|x)
                                time.sleep(.1)
                        return True
            except Exception as exc:
                print('AccessKit retry',type(exc).__name__)
        if printed: print('UIA names',len(printed),'buttons',[s[:22] for s in printed if 'Open' in s or 'Safe Mode' in s][:5])
        printed.clear()
        time.sleep(1)
    return False

def restore(h):
    ep=out/'home/state/mcp-endpoint.json'
    reports=list((out/'home').rglob('last-crash.txt'))
    assert len(reports)==1
    report=Path(reports[0].read_text().strip())
    body=report.read_text()
    m=re.search(r'^  ok    project: (.+)$',body,re.M)
    assert m and Path(m[1]).exists() and Path(m[1])!=scene,body[-300:]
    print('recovery report and distinct copy present')
    log='\n'.join(f.read_text(errors='replace') for f in (out/'home/logs').glob('*.log'))
    codes=re.findall(r'Windows exception 0x[0-9A-F]+',log)
    print('exception codes',codes)
    print('commit log',[s[-180:] for s in log.splitlines() if 'commit MiB:' in s][-3:])
    p=start(h,[exe],'restart')
    try:
        assert probe_open(p.pid),'Open Project is missing in the crash repair prompt'
        assert not reports[0].exists(), 'restart did not consume the crash marker'
        ch=connect(p,90)
        motion=clock()+35
        while clock()<motion:
            try:
                for name in ('Check','Check/layers/color','UnsavedMark','UnsavedMark/layers/Marker'):
                    result=ch.request('tools/call',dict(name='prim_get',arguments=dict(path='/comps/'+name)))
                    assert name in str(result)
                print('verified original comp and unsaved comp and layer via the restarted GUI')
                return
            except Exception as exc:
                print('read retry',name,type(exc).__name__);time.sleep(.5)
        raise AssertionError('The newly edited comp did not return')
    finally:
        print('restart log', (out/'restart.txt').read_bytes()[-360:].decode(errors='replace'))

def bench(h):
    values={'base':[],'trial':[]}
    for n in range(3):
        for v in (['base','trial'] if n%2==0 else ['trial','base']):
            binary=here/v/'bae.exe'
            p=start(h,[binary,'--headless','--smoke-test','650',scene],v+str(n),
                BAE_SMOKE_PANELS='timeline@960x400',BAE_SMOKE_SIZE='960x400',BAE_SMOKE_SCALE='1',BAE_LOG='warn',
                BAE_SMOKE_INVOKE='smoke.select{"names":["color"]}|motion.reveal{"what":"transform:opacity","add":false}')
            p.stdin.close()
            status=p.wait(timeout=360)
            text=(out/(v+str(n)+'.txt')).read_text(errors='replace')
            m=re.search(r'smoke test passed: (\d+) frames .*?offscreen in ([\d.]+) ms',text)
            assert m and int(m[1])==650 and status==0,text[-360:]
            print('650 UI frames',n,v,m[2])
            values[v].append(float(m[2]))
    a,b=map(statistics.median,values.values())
    print('UI loop ms',a,b,'difference %',(b/a-1)*100)

def idle(h):
    main,ch=app(h)
    time.sleep(10)
    path=max((out/'home/logs').glob('bae-*.log'),key=lambda f:f.stat().st_mtime)
    before=path.stat().st_size
    print('idle sample starting after footage import')
    time.sleep(60)
    data=path.read_bytes()
    during=data[before:]
    print('60s idle: present, all reasons, footage status',during.count(b'bae_frame'),during.count(b'bae_why'),during.count(b'footage_status.rs'))
    import collections
    causes=collections.Counter()
    for line in during.splitlines():
        if b'bae_why' in line:
            causes[line.split(b'why=')[-1][-95:]]+=1
    print('top causes',causes.most_common(5))
    assert b'bae_why' in data and main.poll() is None
    assert during.count(b'footage_status.rs')<55

def acknowledge(main,dialog,h):
    time.sleep(.8)
    children=[]
    def visit(child,_):
        if win32gui.GetClassName(child)=='Button':
            children.append(child)
        return True
    win32gui.EnumChildWindows(dialog,visit,None)
    button=children[0] if children else None
    item=win32gui.GetDlgCtrlID(button) if button else 0
    print('system dialog',len(children),'button id',item)
    for action in ['button','close','command','enter']:
        if main.poll()!=None or not win32gui.IsWindow(dialog): break
        print('ack',action,'visible',win32gui.IsWindowVisible(dialog))
        if action=='button' and button: win32gui.PostMessage(button,0xf5,0,0)
        if action=='close': win32gui.PostMessage(dialog,0x10,0,0)
        if action=='command' and button: win32gui.PostMessage(dialog,0x111,item,button)
        if action=='enter':
            win32gui.PostMessage(dialog,0x100,13,1)
            win32gui.PostMessage(dialog,0x101,13,1)
        try: main.wait(timeout=4)
        except sp.TimeoutExpired:
            print('dialog still exists',win32gui.IsWindow(dialog))
            if action=='close': set_limit(h,6144)
    if main.poll() is None: main.wait(timeout=10)

def stress(h):
    main,ch=app(h)
    d=out/'ready'
    d.mkdir()
    runners=[]
    for n in range(2):
        p=start(h,[runner,'try','--frames','64x64x1',fx],'runner'+str(n),COMMIT_READY=str(d))
        runners.append(p)
        end=time.monotonic()+20
        while not (d/str(p.pid)).exists():
            if p.poll() is not None or time.monotonic()>end:
                print((out/('runner'+str(n)+'.txt')).read_text(errors='replace')[-680:])
                raise RuntimeError('Test effect did not reach render')
            time.sleep(.05)
        log(p,'committed but untouched')
    measured=sum(psutil.Process(p.pid).memory_info().private for p in runners)//MB
    log(main,'UI ready')
    cap=measured+psutil.Process(main.pid).memory_info().private//MB+12
    print('Isolated group cap MiB',cap,'leaving 12 MiB before a render request')
    set_limit(h,cap)
    threading.Thread(target=ask,args=(ch,),daemon=True).start()
    end=clock()+50
    seen=False
    while clock()<end and main.poll() is None:
        boxes=dialogs(main)
        if boxes:
            text=caption(boxes[0])
            if not text.strip():
                time.sleep(.05)
                continue
            print('message',text[:290])
            if 'Windows has run out of virtual memory' in text:
                assert 'Your project was saved and can be recovered the next time you open BAE.' in text
                acknowledge(main,boxes[0],h)
                seen=True
                break
        time.sleep(.1)
    notes(main)
    set_limit(h,6144)
    (d/'stop').touch()
    for p in runners: p.wait(timeout=8)
    if mode=='control':
        return
    assert seen,'expected a Windows commit exhaustion dialog'
    restore(h)

print('Host free commit MiB before',left())
assert left()>=9500
h=job(6144)
try:
    scene=fixture()
    {'bench':bench,'idle':idle,'stress':stress,'control':stress}[mode](h)
finally:
    j.TerminateJobObject(h,1)
    h.Close()
print('Host free commit MiB after',left())
