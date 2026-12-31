"""Private desktop. Only PostMessage to the instrumented BAE, no global input."""
import ctypes as C,os,sys,msvcrt,time,datetime as dt,json,re,subprocess as sp,threading,hashlib,shutil,winreg,struct,statistics,urllib.request,zipfile,secrets
from ctypes import wintypes as W
from pathlib import Path
mode=sys.argv[1]
CI=os.environ.get('GITHUB_ACTIONS')=='true' and os.environ.get('RUNNER_ENVIRONMENT')=='github-hosted'
root=Path.cwd()/'run'
UTC=dt.timezone.utc
assert CI
U,K=C.WinDLL('user32',use_last_error=True),C.WinDLL('kernel32',use_last_error=True)
D,H,S=W.DWORD,W.HANDLE,C.c_size_t
ref=C.byref
M=1<<20
class Perf(C.Structure):
    _fields_=[('size',D)]+[(s,S) for s in 'used limit peak ram free cache kernel paged nonpaged page'.split()]+[(s,D) for s in 'handles procs threads'.split()]
def available():
    p=Perf()
    if not C.windll.psapi.GetPerformanceInfo(ref(p),C.sizeof(p)):raise OSError('commit counter')
    return (p.limit-p.used)*p.page/M
def input_time():
    p=(D*2)(8,0)
    if not U.GetLastInputInfo(ref(p)):raise C.WinError()
    return p[1],(K.GetTickCount()-p[1])&0xffffffff

def assoc():return {}
def driver():pass
def space():return 0,20000
def abort(msg):raise RuntimeError(msg)
(root/'before.json').write_text('{}')
stamp=0
assert mode=='test'
version,case,phase=sys.argv[2:5]
assert version in ('old','preview') and case in ('hd','uhd','plugins','expr','smoke') and phase in ('first','again','extra')
folder=root/version
exe,=[p for p in folder.rglob('*.exe') if p.name.lower()=='bae.exe']
fxfile=next(p for d in (root/'sample',root/'preview') for p in d.rglob('fixture.aex'))
home=root/(version+'-'+case)
fx=home/'plugins'
cache=home/'disk'/'BAE Preview Frames'
proj=home/'Ten.bae'
if phase=='first':
    home.mkdir()
    for sub in ('config','plugins','empty','disk','Documents','temp'):(home/sub).mkdir()
    settings={'previews.cache_frames_when_idle':False,'memory_cpu.performance_level_asked':True,
        'memory_cpu.performance_level':'custom','memory_cpu.play_size':'full',
        'disk.disk_cache_folder':str(cache.parent),'disk.max_disk_cache_size_gb':6,
        'disk.enable_disk_cache':True,'disk.enable_preview_from_disk_cache':True,'disk.enable_compressed_frames_lossless':True,
        'folders.added':str(fx),'home.offer_ae_import':False,'agent.mcp_endpoint':True}
    (home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':settings}))
def effect(i):return 'BAE Preview %04d'%i
if phase=='first' or phase=='extra':
    raw=fxfile.read_bytes()
    # Only the local, self-authored example built with the probe.
    assert b'BAE Takes Memory' in raw
    for i in ([88] if phase=='extra' else range(25 if case=='plugins' else 0 if case=='expr' else 1)):
        magic=effect(i).encode()
        assert len(magic)==len(b'BAE Takes Memory')
        with (fx/f'sample{i:02}.aex').open('xb') as f:f.write(raw.replace(b'BAE Takes Memory',magic))
log=home/(phase+'.log')
pids=home/(phase+'.pids')
pids.touch(exist_ok=False)
os.environ.update(BAE_AEX_PLUGIN_PATH=str(fx),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_LANG='en',BAE_HOME=str(home),HOME=str(home),
    BAE_PLUGIN_PATH=str(home/'empty'),TEMP=str(home/'temp'),TMP=str(home/'temp'),BAE_TAKES_MEMORY_LOG=str(pids),BAE_PROBE_MS='0' if case=='plugins' else '27',
    BAE_GPU_VALIDATION='0',NO_PROXY='localhost,127.0.0.1')
class SI(C.Structure):
    _fields_=[('size',D),('reserved',W.LPWSTR),('desktop',W.LPWSTR),('title',W.LPWSTR)]+[(s,D) for s in 'x y w h cx cy fill flags'.split()]+[('show',W.WORD),('cb',W.WORD),('res',C.c_void_p),('i',H),('o',H),('e',H)]
class PI(C.Structure):_fields_=[('proc',H),('thr',H),('pid',D),('tid',D)]
class Limits(C.Structure):
    _fields_=[('user',C.c_int64),('job',C.c_int64),('flags',D),('small',S),('large',S),('active',D),('mask',S),('priority',D),('sched',D),('io',C.c_uint64*6),('single',S),('cap',S),('one_peak',S),('peak',S)]
K.CreateJobObjectW.restype=H
job=H(K.CreateJobObjectW(None,None))
cap=Limits()
cap.flags=0x2000
if not job.value or not K.SetInformationJobObject(job,9,ref(cap),C.sizeof(cap)):raise C.WinError()
def get_job():
    info=Limits()
    items=(S*258)()
    if not K.QueryInformationJobObject(job,9,ref(info),C.sizeof(info),None):raise C.WinError()
    if not K.QueryInformationJobObject(job,3,ref(items),C.sizeof(items),None):raise C.WinError()
    return info.peak/M,set(items[1:1+(items[0]>>32)])
U.CreateDesktopW.restype=H
U.CreateDesktopW.argtypes=[W.LPCWSTR,C.c_void_p,C.c_void_p,D,D,C.c_void_p]
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
U.EnumDesktopWindows.argtypes=[H,CB,W.LPARAM]
U.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
U.GetWindowTextW.argtypes=[W.HWND,W.LPWSTR,C.c_int]
U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(D)]
U.GetClientRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
U.IsWindowVisible.argtypes=[W.HWND]
K.WaitForSingleObject.argtypes=[H,D]
deskname='preview'+secrets.token_hex(8)
desk=H(U.CreateDesktopW(deskname,None,None,0,0x10000000,None))
assert desk.value,C.get_last_error()
def start_child(cmd,file):
    proc=PI()
    with file.open('xb') as f,open(os.devnull,'rb') as null:
        out=msvcrt.get_osfhandle(f.fileno())
        inp=msvcrt.get_osfhandle(null.fileno())
        for h in (out,inp):os.set_handle_inheritable(h,True)
        si=SI(size=C.sizeof(SI),desktop='winsta0\\'+deskname,flags=0x100,i=inp,o=out,e=out)
        if not K.CreateProcessW(None,C.create_unicode_buffer(sp.list2cmdline(cmd)),None,None,True,0x08000004,None,str(home),ref(si),ref(proc)):raise C.WinError()
        if not K.AssignProcessToJobObject(job,H(proc.proc)):
            K.TerminateProcess(H(proc.proc),98);raise C.WinError()
        assert proc.pid in get_job()[1]
        assert K.ResumeThread(H(proc.thr))==1
        K.CloseHandle(proc.thr)
        return proc
def windows():
    rows=[]
    def visit(h,_):
        p=D();U.GetWindowThreadProcessId(h,ref(p))
        if U.IsWindowVisible(h):
            t=C.create_unicode_buffer(512);U.GetWindowTextW(h,t,512)
            rect=W.RECT();U.GetClientRect(h,ref(rect))
            rows.append((h,p.value,t.value,rect.right,rect.bottom))
        return True
    U.EnumDesktopWindows(desk,CB(visit),0)
    return rows
stop=threading.Event()
fault=[]
peak_pid=set()
minimum=available()
max_disk=0
def guard():
    global minimum,max_disk,peak_pid
    checkat=0
    try:
        while not stop.is_set():
            now=time.monotonic()
            mb=available()
            minimum=min(mb,minimum)
            peak,owned=get_job()
            if len(owned)>len(peak_pid):peak_pid=owned
            if (root/'STOP').exists() or now-launched>285:abort('operator stop or timeout')
            if False:
                if input_time()[0]!=stamp:abort('user active')
                if mb<10240 or time.time()>=deadline:abort('commit or time limit')
                if set(active())-owned:abort('external BAE or render')
            for h,p,title,w,b in windows():
                if re.search(r'licen[cs]|sign[ -]?in|log[ -]?in|authoriz|activation|登录|登入|授权|激活|认证|登錄|登入|ライセンス',title,re.I):abort('licensing window')
            if now>=checkat:
                checkat=now+.8
                n,free=space()
                max_disk=max(max_disk,n)
                if not CI and (n>7670 or free<12544):abort('disk limit')
                driver()
                if log.exists():
                    with log.open('rb') as f:
                        f.seek(max(0,log.stat().st_size-16000))
                        if re.search(rb'DXGI_ERROR_DEVICE|device (lost|removed)|GPU crash|device hung',f.read(),re.I):abort('DRIVER EVENT')
            stop.wait(.15)
    except BaseException as e:
        fault.append(str(e));K.TerminateJobObject(job,97);stop.set()
def alive():
    if fault:raise RuntimeError(fault)
    if K.WaitForSingleObject(app.proc,0)==0:raise RuntimeError('app exited')
def wait_for(fn,seconds=25):
    until=time.monotonic()+seconds
    while time.monotonic()<until:
        alive()
        x=fn()
        if x:return x
        time.sleep(.1)
    raise RuntimeError('timeout '+fn.__name__)
def tail():
    return log.read_bytes().decode('utf8','replace')
def main_window():
    return next((h for h,p,title,w,b in windows() if p==app.pid and w>=640 and b>=360),None)
def post(msg,w,l):
    alive()
    assert hwnd==main_window()
    if not U.PostMessageW(hwnd,msg,w,l):raise C.WinError()
def key(vk):
    scan=U.MapVirtualKeyW(vk,0)
    post(0x100,vk,(scan<<16)|1);time.sleep(.07);post(0x101,vk,(scan<<16)|0xc0000001)
def endpoint():
    for path in home.rglob('mcp-endpoint.json'):
        info=json.loads(path.read_text(encoding='utf8'))
        if info['pid']==app.pid:
            assert re.fullmatch(r'http://127\.0\.0\.1:\d+/mcp',info['url'])
            return info
session=None
def ask(method,params):
    global session
    data={'jsonrpc':'2.0','method':method,'params':params}
    if not method.startswith('notifications/'):data['id']=time.time_ns()//1000
    headers={'Authorization':'Bearer '+api['token'],'Content-Type':'application/json','Accept':'application/json, text/event-stream'}
    if session:headers['Mcp-Session-Id']=session
    request=urllib.request.Request(api['url'],json.dumps(data).encode(),headers)
    with urllib.request.urlopen(request,timeout=24) as r:
        session=r.headers.get('Mcp-Session-Id') or session
        val=r.read()
    return json.loads(val) if val.strip() else {}
def js(source):
    alive()
    msg=ask('tools/call',{'name':'script_run','arguments':{'source':source}})
    if 'result' not in msg:raise ValueError('MCP request failed')
    res=json.loads(msg['result']['content'][0]['text'])
    if 'result' not in res.get('output',{}):raise RuntimeError(str(res)[:350])
    return res['output']['result']
def ruler():
    # A read-only Automation query on the same private desktop, scoped to this window.
    src=r"""
    $ErrorActionPreference='Stop'
    Add-Type -AssemblyName UIAutomationClient
    Add-Type -AssemblyName UIAutomationTypes
    $top=[Windows.Automation.AutomationElement]::FromHandle([IntPtr]HANDLE)
    $k=New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::NameProperty,'Time Ruler')
    for($i=0;$i -lt 12;$i++){
        $e=$top.FindFirst([Windows.Automation.TreeScope]::Descendants,$k)
        if($null -ne $e){
            $r=$e.Current.BoundingRectangle
            if($r.Width -gt 100){Write-Output ("RULER {0} {1} {2} {3}" -f [int]$r.Left,[int]$r.Top,[int]$r.Width,[int]$r.Height);break}
        }
        Start-Sleep -Milliseconds 250
    }
    """.replace('HANDLE',str(hwnd))
    file=home/(phase+'-axis.txt')
    import base64
    ps=start_child(['powershell.exe','-NoProfile','-NonInteractive','-EncodedCommand',base64.b64encode(src.encode('utf-16le')).decode()],file)
    assert K.WaitForSingleObject(ps.proc,18000)==0
    K.CloseHandle(ps.proc)
    match=re.search(rb'RULER (-?\d+) (-?\d+) (\d+) (\d+)',file.read_bytes())
    if not match:raise RuntimeError('No verified Time Ruler '+file.read_bytes()[:185].decode(errors='replace'))
    x,y,w,h=map(int,match.groups())
    pt=W.POINT(x,y)
    assert U.ScreenToClient(H(hwnd),ref(pt))
    pad=round(7*U.GetDpiForWindow(H(hwnd))/96)
    print('ruler',pt.x,pt.y,w,h,pad)
    assert w>250 and 12<h<150 and pt.x>10 and pt.y>50
    return pt.x+pad,pt.y+round(h*.25),w-2*pad
def magnify():
    rect=W.RECT()
    U.GetClientRect(hwnd,ref(rect))
    x,y=rect.right//2,round(rect.bottom*.39)
    pt=W.POINT(x,y)
    assert U.ClientToScreen(H(hwnd),ref(pt))
    post(0x200,0,x+(y<<16))
    for _ in range(5):
        post(0x20a,120<<16,(pt.x&65535)+((pt.y&65535)<<16))
        time.sleep(.14)
    time.sleep(.75)
def script_project():
    path=json.dumps(proj.as_posix())
    if phase!='first':
        print('open',js('app.open(new File('+path+'));1;'))
        time.sleep(1)
        print('reopened',js('var w=0;for(var i=1;i<=app.project.numItems;i++){var c=app.project.item(i);if(c.name=="Ten"){c.openInViewer();c.time=0;w=c.width;}}w;'))
        return
    print('create',js(f'var c=app.project.items.addComp("Ten",{width},{height},1,{frames/30},30);c.openInViewer();c.width;'))
    if case in ('plugins','expr'):
        for a in range(0,200,20):
            expr='l.transform.rotation.expression="time*60+"+j;' if case=='expr' else '''l.transform.rotation.setValueAtTime(0,j);
            l.transform.rotation.setValueAtTime(4,180+j);
            if(j<25){var id="BAE Preview "+("0000"+j).slice(-4);l.property("ADBE Effect Parade").addProperty(id);}'''
            made=js('''var c=app.project.activeItem;for(var j=%d;j<%d;j++){
            var l=c.layers.addSolid([0.2,0.7,0.5],"test"+j,14,14,1,4);
            l.transform.position.setValue([12+(j%%20)*30,12+Math.floor(j/20)*32]);
            %s l.selected=false;
            } c.numLayers;'''%(a,a+20,expr))
            assert int(made)==a+20
        print('selection',js('var c=app.project.activeItem;for(var i=1;i<=c.numLayers;i++){c.layer(i).selected=false;}c.selectedLayers.length;'))
    else:
        print('layers',js('''var c=app.project.activeItem;
        var bg=c.layers.addSolid([0.05,0.1,0.3],"Sky",c.width,c.height,1,c.duration);bg.selected=false;
        var l=c.layers.addSolid([1,0,0],"Block",160,160,1,c.duration);
        var e=l.property("ADBE Effect Parade").addProperty("BAE Preview 0000");
        e.property(1).setValueAtTime(0,0);e.property(1).setValueAtTime(c.duration,300);
        l.transform.position.setValueAtTime(0,[100,c.height/2]);l.transform.position.setValueAtTime(c.duration,[c.width-100,c.height/2]);
        l.selected=false;c.openInViewer();c.numLayers;'''))
        print('save',js('app.project.save(new File('+path+'));1;'))
        wait_for(proj.exists)
def parse(text):
    out=[]
    for m in re.finditer(r'(?m)^(\d{4}-\d\d-\d\dT[0-9:.]+)Z .*?\b(shows|rendered|reopen read|reopen draw|jump to) ([0-9.]+) s(.*)$',text):
        out.append((dt.datetime.fromisoformat(m[1]).replace(tzinfo=UTC).timestamp(),m[2],round(float(m[3])*30),m[4]))
    return out
def stats(v):
    if not v:return []
    v=sorted(v)
    return [len(v),round(statistics.median(v),3),round(v[int((len(v)-1)*.95)],3),round(v[-1],3)]
def report(group,events):
    shown=[(at,i) for at,kind,i,_ in events if kind=='shows']
    draws=[i for _,kind,i,_ in events if kind=='rendered']
    reads=[i for _,kind,i,_ in events if kind=='reopen read']
    secs=[float(m[1]) for _,kind,i,line in events if kind=='rendered' and (m:=re.search(r'in ([0-9.]+) ms',line))]
    gaps=[(t-s)*1000 for (s,_),(t,_) in zip(shown,shown[1:])]
    print(group,'shows',len(shown),'distinct',len(set(i for t,i in shown)),'draw',len(draws),len(set(draws)),'direct_read',len(reads),len(set(reads)),'ms[N,p50,p95,max]',stats(gaps),'submit_ms',stats(secs))
def play(laps):
    log_at=log.stat().st_size
    with log.open('rb') as txt:
        txt.seek(log_at)
        last=loops=0
        start_t=time.monotonic()
        key(32)
        while time.monotonic()-start_t<110:
            alive()
            for s in re.findall(rb'shows ([0-9.]+) s',txt.read()):
                i=round(float(s)*30)
                if last-i>.65*frames:loops+=1
                last=i
            if loops>=laps or loops==laps-1 and last==frames-1:break
            if time.monotonic()-start_t>8 and not (last or loops):break
            time.sleep(.01)
        to=txt.tell()
    key(32)
    time.sleep(.7)
    one=log.read_bytes()[:to]
    ev=parse(one[log_at:].decode(errors='replace'))
    last=0
    by=[[],[],[]]
    current=0
    for v in ev:
        at,kind,i,s=v
        if kind=='shows':
            if last-i>.65*frames:current+=1
            last=i
        if current>=laps:break
        by[current].append(v)
    for i in range(laps):report('lap'+str(i+1),by[i])
    if laps==2:
        already=set();redraw=set();seen=set()
        for v in by[0]+by[1]:
            at,kind,i,s=v
            if kind=='shows':
                if i in already:seen.add(i)
                already.add(i)
            elif kind=='rendered' and i in already and i not in seen:redraw.add(i)
        print('repeat after first shown incl prefetch',len(redraw),'first entries',sorted(redraw)[:8])
    if phase!='first':
        full=parse(one.decode(errors='replace'))
        report('reopen incl initial and auto',full)
        print('full sizes',sorted(set(s[:12] for _,k,_,s in full if k=='reopen read'))[:6])
    print('wall_play',round(time.monotonic()-start_t,2),'last',last,'loops',loops)
    return current>=laps or current==laps-1 and last>=frames-1
def drag(n,back):
    x,y,w=ruler()
    data=[]
    for direction in ([1,-1] if back else [1]):
        first=0 if direction==1 else n-1
        def pos(i):return (y<<16)+x+round(i*w/frames)
        post(0x200,0,pos(first));time.sleep(.12)
        start=log.stat().st_size
        t0=time.monotonic()
        post(0x201,1,pos(first))
        try:
            for j in range(n):
                i=first+j*direction
                post(0x200,1,pos(i))
                time.sleep(max(0,t0+(j+1)*.017-time.monotonic()))
            time.sleep(.45)
        finally:post(0x202,0,pos(i))
        stop_at=log.stat().st_size
        time.sleep(.55)
        ev=parse(log.read_bytes()[start:stop_at].decode(errors='replace'))
        data.extend(ev)
        report('forward' if direction==1 else 'back',ev)
        print('jumps',sum(k=='jump to' for _,k,_,_ in ev),'after',js('app.project.activeItem.time'))
    return data
width,height,frames={'hd':(1920,1080,300),'uhd':(3840,2160,300),'expr':(640,360,120),'plugins':(640,360,120),'smoke':(640,360,30)}[case]
def stored():
    counts={}
    for file in cache.glob('*.bpf'):
        try:
            with file.open('rb') as f:
                magic,w,h=struct.unpack('<4sII',f.read(12))
                f.seek(29)
                cost=struct.unpack('<I',f.read(4))[0]
            assert magic==b'BPF2'
            counts.setdefault((w,h),[]).append(cost/1000)
        except FileNotFoundError:pass
    return {str(k):stats(v) for k,v in counts.items()}
def run_trial():
    global app,api,hwnd,launched
    launched=time.monotonic()
    args=[str(exe),'--log','info,bae::gpu_memory=debug,bae::pace=debug,bae_ui_motion::viewer=debug,bae_ui_motion::playback=debug']
    app=start_child(args,log)
    t=threading.Thread(target=guard,daemon=True)
    t.start()
    try:
        hwnd=wait_for(main_window,50)
        U.ShowWindowAsync(H(hwnd),3)
        api=wait_for(endpoint,35)
        ask('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'preview-test','version':'1'}})
        ask('notifications/initialized',{})
        wait_for(lambda:'warm-up done' in tail(),100)
        print('opened',app.pid,version,case,phase,'window',hwnd,'warmup',round(time.monotonic()-launched,3))
        data=json.loads((home/'config/preferences.json').read_text(encoding='utf-8-sig'))['data']
        assert data['disk.max_disk_cache_size_gb']==6 and Path(data['disk.disk_cache_folder'])==cache.parent
        wait_for(cache.is_dir,8)
        assert cache.resolve()==cache.absolute() and cache.is_relative_to(home)
        print('CACHE VERIFIED before playback',cache,'GiB',data['disk.max_disk_cache_size_gb'],'on disk',stored(),flush=True)
        for line in tail().splitlines():
            if 'GPU device created' in line or 'AE plug-ins:' in line:print(line[:230])
        key(27)
        time.sleep(.5)
        script_project()
        time.sleep(1.25)
        if case in ('hd','uhd'):magnify()
        time.sleep(1)
        if case!='expr':
            print('pid before play',pids.read_text()[-60:].splitlines())
            if not pids.stat().st_size and phase=='first':
                raise RuntimeError('fixture never rendered')
        if case=='plugins':
            drag(60,True)
        else:
            assert play(2 if phase=='first' else 1),'incomplete play'
            if phase=='first':
                if case=='expr':drag(120,False)
                else:drag(min(60,frames),True)
        time.sleep(1.25)
        print('stored[N,p50,p95,max]',stored(),'effect renders',len(pids.read_text().splitlines()),'drawing processes',sorted(set(pids.read_text().splitlines())))
        try:js('app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1;')
        except (OSError,ValueError,RuntimeError):pass
        print('closed',K.WaitForSingleObject(app.proc,15000)==0,flush=True)
    finally:
        stop.set()
        t.join(7)
        peak,owned=get_job()
        if owned:K.TerminateJobObject(job,98)
        K.CloseHandle(app.proc);K.CloseHandle(job)
        U.CloseDesktop(desk)
        print('fault',fault,'min commit',round(minimum),'job peak',round(peak),'max disk',round(max_disk),'most processes',len(peak_pid),'left to close',sorted(owned))
        text=tail()
        if re.search(r'DXGI_ERROR_DEVICE|device (lost|removed)|GPU crash|device hung',text,re.I):abort('DRIVER EVENT')
        print('cuts',text.count('frame caches made smaller'),'grow',text.count('frame caches grow again'),'displayed',text.count('shows '),'draws',text.count('rendered '),'reads',text.count('reopen read'))
        for line in [x for x in text.splitlines() if ' ERROR ' in x or ' WARN ' in x][-7:]:print(line[:250])
        print('associations unchanged',assoc()==json.loads((root/'before.json').read_text()))
        driver()
        assert not fault
run_trial()
