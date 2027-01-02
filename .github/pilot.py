from pathlib import Path
import ctypes as C, json, os, psutil, subprocess as sp, time, win32job as j
MB=1<<20
import sys,statistics,shutil,hashlib
here=Path.cwd()
mode=sys.argv[1]
source='base' if mode=='control' else 'trial'
exe=next((here/'old').rglob('bae.exe'))
runner=next((here/'old').rglob('bae-aex-runner.exe'))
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
def current(ch,name):
    try:
        result=ch.request('tools/call',dict(name='prim_get',arguments=dict(path='/comps/'+name)))
        print('scene',name,str(result)[:140])
        return name in str(result)
    except Exception as exc:
        print('missing',name,str(exc)[:152])
        return False

def run_order():
    scene=fixture()
    p=start(h,[exe,scene],'ui')
    ch=connect(p,90)
    print('app ready',ch.script("app.version")['output']['result'])
    edit="var c=app.project.items.addComp('UnsavedMark',128,128,1,1,25); c.layers.addSolid([.7,.1,.7],'Marker',128,128,1,1); c.primPath+'|'+c.layer(1).primPath"
    result=ch.script(edit)
    print('first edit',result)
    time.sleep(2)
    assert current(ch,'Check')
    label=result['output']['result'].split('|')[0].removeprefix('/comps/')
    if not current(ch,label):
        print('first edit did not stay when the file opened')
        result=ch.script(edit)
        print('second edit',result)
    print('active scene',ch.script("var names=[]; for (var i=1;i<=app.project.numItems;i++) names.push(app.project.item(i).primPath); names.join('|');")['output'])
    assert current(ch,label)
    assert current(ch,result['output']['result'].split('|')[1].removeprefix('/comps/'))
h=job(6144)
try:
    run_order()
finally:
    j.TerminateJobObject(h,1)
    h.Close()
