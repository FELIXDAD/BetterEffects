from pathlib import Path
import ctypes as C, json, os, psutil, subprocess as sp, time, win32job as j
MB=1<<20
here=Path.cwd()
exe=next((here/'old').rglob('bae.exe'))
runner=next((here/'old').rglob('bae-aex-runner.exe'))
fx=here/'fx/plugins/Commit.aex'
out=here/'out'
out.mkdir()
env=dict(os.environ,BAE_HOME=str(out/'home'),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(fx.parent),RUST_LOG='info')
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
print('Host free commit MiB before',left())
assert left()>=10000
h=job(5120)
try:
    scene=fixture()
    code,peak=export(h,'ample')
    assert code==0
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
    allowance=max(32,int(.65*peak/MB))
    print('Isolated group cap MiB',measured+allowance,'remaining for render',allowance)
    set_limit(h,measured+allowance)
    code,_=export(h,'limited')
    print('Old render under pressure, exit',hex(code&0xffffffff),'completed frames',len(list(out.glob('limited*.tif'))))
    (d/'stop').touch()
    for p in runners:
        print('runner',p.pid,'exit',p.wait(timeout=10))
    print('Reports',[(p.suffix,p.stat().st_size) for p in (out/'home').rglob('*') if p.is_file() and 'crash' in str(p)])
finally:
    j.TerminateJobObject(h,1)
    h.Close()
print('Host free commit MiB after',left())
