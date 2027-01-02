from pathlib import Path
import ctypes as C, json, os, psutil, subprocess as sp, time, win32job as j
MB=1<<20
import sys,statistics,shutil,hashlib
here=Path.cwd()
mode=sys.argv[1]
source='base' if mode=='control' else 'trial'
exe=next((here/source).rglob('bae.exe'))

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


def read(ch,path):
    out=ch.request('tools/call',dict(name='prim_get',arguments=dict(path=path)))
    info=out.get('structuredContent')
    if not isinstance(info,dict) or 'path' not in info:
        info=json.loads(''.join(v.get('text','') for v in out.get('content',[])))
    assert info['path']==path
    return info

def read_when_ready(ch,paths,timeout=60):
    end=clock()+timeout
    while True:
        try:
            return {k: read(ch,k) for k in paths}
        except Exception as exc:
            if clock()>end:raise
            print('waiting for the scene',type(exc).__name__)
            time.sleep(.8)

def wait_dialog(p,required):
    end=clock()+50
    while clock()<end and p.poll() is None:
        for box in dialogs(p):
            text=caption(box)
            if 'Windows has run out of virtual memory' in text:
                print('message',text[:290])
                assert required in text and 'Before reopening' in text
                acknowledge(p,box,h)
                assert p.returncode==1
                return
        time.sleep(.2)
    raise AssertionError('No end-of-session notice')

def test_saved():
    project=fixture()
    assert project.is_file()
    before=hashlib.sha256(project.read_bytes()).digest()
    marker=out/'recover-now'
    p=start(h,[exe,project],'edit',BAE_TEST_RECOVER=str(marker))
    ch=connect(p,120)
    original=['/comps/Check','/comps/Check/layers/color']
    read_when_ready(ch,original)
    edit="""var c=app.project.items.addComp('UnsavedMark',128,128,1,1,25);
    var layer=c.layers.addSolid([.7,.1,.7],'Marker',128,128,1,1);
    c.primPath+'|'+layer.primPath"""
    result=ch.script(edit)
    changed=result['changed']
    names=result['output']['result'].split('|')
    print('live added paths',names,changed)
    assert len(names)==2 and all(path in changed for path in names)
    assert '/comps/UnsavedMark' in names[0] and '/layers/Marker' in names[1]
    expected=read_when_ready(ch,list(dict.fromkeys(original+changed)))
    assert expected[names[0]]['comp']['width']==128
    time.sleep(1)
    marker.touch()
    wait_dialog(p,'Your project was saved and can be recovered the next time you open BAE.')
    reports=list((out/'home').rglob('last-crash.txt'))
    assert len(reports)==1
    body=Path(reports[0].read_text().strip()).read_text()
    m=re.search(r'^  ok    project: (.+)$',body,re.M)
    assert m and Path(m[1]).exists() and Path(m[1])!=project
    assert hashlib.sha256(project.read_bytes()).digest()==before
    print('recovery report and distinct copy present, original project unchanged')
    log='\n'.join(f.read_text(errors='replace') for f in (out/'home/logs').glob('*.log'))
    assert 'Windows exception 0xC000012D' in log
    print('exception codes',re.findall(r'Windows exception 0x[0-9A-F]+',log))
    p=start(h,[exe],'restart')
    assert probe_open(p.pid),'Open Project is missing in the crash repair prompt'
    assert not reports[0].exists()
    ch=connect(p,90)
    actual=read_when_ready(ch,list(expected))
    for k in sorted(actual):
        diffs=[v for v in set(actual[k])|set(expected[k]) if actual[k].get(v)!=expected[k].get(v)]
        print('restored',k,'attributes',len(actual[k]['attributes']),'differences',diffs)
        for v in diffs: print('detail',k,v,str(expected[k].get(v))[:256],str(actual[k].get(v))[:256])
    assert expected==actual
    assert hashlib.sha256(project.read_bytes()).digest()==before
    print('verified original, all edits and their attributes via the restarted GUI')

h=job(6144)
try:
    if mode=='empty':
        p=start(h,[exe],'empty',BAE_TEST_RECOVER='before-snapshot')
        wait_dialog(p,'Your latest changes could not be saved.')
        print('verified the separate notice without a snapshot')
    else:
        test_saved()
finally:
    j.TerminateJobObject(h,1)
    h.Close()
