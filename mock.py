"""Private desktop. Only PostMessage to the AE menu owner, no global input."""
import ctypes as C,os,sys,msvcrt,time,datetime as dt,json,re,subprocess as sp,threading,hashlib,shutil,winreg,struct,statistics,urllib.request,zipfile,secrets
from ctypes import wintypes as W
from pathlib import Path
mode='test'
CI=True
root=Path.cwd()/'run'
UTC=dt.timezone.utc
U,K=C.WinDLL('user32',use_last_error=True),C.WinDLL('kernel32',use_last_error=True)
U.SetProcessDpiAwarenessContext(Hdpi:=C.c_void_p(-4))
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
def driver():
    if CI:return
def space():
    n=0
    if root.exists():
        for path,dirs,files in os.walk(root,followlinks=False):
            for name in dirs+files:
                try:
                    st=(Path(path)/name).lstat()
                    if st.st_file_attributes&1024:raise RuntimeError('unexpected link')
                    n+=st.st_size
                except FileNotFoundError:pass
    return n/M,shutil.disk_usage(root.parent).free/M
def abort(reason):
    if root.exists() and not CI:(root/'STOP').write_text(reason)
    raise RuntimeError(reason)

import zlib
root.mkdir()
home=report=root
log=root/'child.txt'
def check():return 0
stamp=0
def put(f,x):f.write_text(json.dumps(x,indent=2))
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
deskname='menus'+secrets.token_hex(8)
desk=H(U.CreateDesktopW(deskname,None,None,0,0x10000000,None))
assert desk.value,C.get_last_error()
U.SetThreadDesktop.argtypes=[H]
assert U.SetThreadDesktop(desk)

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
            if (root/'STOP').exists() or now-launched>220:abort('operator stop or timeout')
            if not CI:
                if input_time()[0]!=stamp:abort('user active')
                if mb<10240 or time.time()>=deadline:abort('commit or time limit')
                if set(active())-owned:abort('external BAE or render')
            for h,p,title,w,b in windows():
                if re.search(r'licen[cs]|sign[ -]?in|log[ -]?in|authoriz|activation|登录|登入|授权|激活|认证|登錄|登入|ライセンス|更新|アップデート|updat|復元|恢复|崩溃|crash|recover|repair|復旧|sign into|ログイン|adobe account',title,re.I):abort('licensing window')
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
def proto(d,n,r,*a):
    f=getattr(d,n);f.argtypes=list(a);f.restype=r
    return f
class MI(C.Structure):
    _fields_=[('size',D),('mask',D),('kind',D),('state',D),('id',D),('sub',H),('checked',H),('unchecked',H),('data',S),('text',W.LPWSTR),('length',D),('bmp',H)]
getmenu=proto(U,'GetMenu',H,H)
count=proto(U,'GetMenuItemCount',C.c_int,H)
submenu=proto(U,'GetSubMenu',H,H,C.c_int)
read=proto(U,'GetMenuItemInfoW',W.BOOL,H,D,W.BOOL,C.POINTER(MI))
rect=proto(U,'GetMenuItemRect',W.BOOL,H,H,D,C.POINTER(W.RECT))
winrect=proto(U,'GetWindowRect',W.BOOL,H,C.POINTER(W.RECT))
cname=proto(U,'GetClassNameW',C.c_int,H,W.LPWSTR,C.c_int)
timeout=proto(U,'SendMessageTimeoutW',S,H,D,S,W.LPARAM,D,D,C.POINTER(S))
def klass(h):
    a=C.create_unicode_buffer(256)
    cname(h,a,256)
    return a.value
def rows(m,top=False):
    a=[]
    for i in range(count(m)):
        buf=C.create_unicode_buffer(2048)
        f=MI(size=C.sizeof(MI),mask=0x100|0x40|4|1|2,text=C.cast(buf,W.LPWSTR),length=len(buf)-1)
        if not read(m,i,1,ref(f)):raise C.WinError()
        r=W.RECT()
        area=[r.left,r.top,r.right,r.bottom] if rect(hwnd if top else None,m,i,ref(r)) else None
        a.append(dict(index=i,label=buf.value,kind=f.kind,state=f.state,split=f.kind&96,sub=bool(f.sub),rect=area))
    return a
def popups():
    result=[]
    for h,p,title,w,b in windows():
        if p!=app.pid or klass(h)!='#32768':continue
        value=S()
        if timeout(h,0x1e1,0,0,2,400,ref(value)) and value.value:result.append((h,value.value))
    return result
def send(msg,w,l=0):
    alive()
    p=D()
    if not U.GetWindowThreadProcessId(hwnd,ref(p)) or p.value!=app.pid:raise RuntimeError('invalid owner')
    if not U.PostMessageW(hwnd,msg,w,l):raise C.WinError()
def key(k):
    if not popups():return
    scan=U.MapVirtualKeyW(k,0)
    send(0x100,k,(scan<<16)|1)
    time.sleep(.025)
    send(0x101,k,(scan<<16)|0xc0000001)
    time.sleep(.045)
def dismiss():
    for _ in range(4):
        if not popups():break
        key(27)
    if popups():
        send(0x1f,0);time.sleep(.12)
    if popups():raise RuntimeError('popup still active')
def popup(m):
    return next((h for h,a in popups() if a==m),None)
def open_at(i):
    dismiss()
    r=W.RECT()
    if not rect(hwnd,bar,i,ref(r)):return None
    pos=(((r.top+r.bottom)//2&65535)<<16)|((r.left+r.right)//2&65535)
    match=re.search(r'(?<!&)&([a-zA-Z])',rows(bar,True)[i]['label'])
    for how in range(2):
        if how==0:
            send(0xa1,5,pos);time.sleep(.08);send(0xa2,5,pos)
        elif match:
            send(0x112,0xf100,ord(match[1].lower()))
        else:break
        for _ in range(10):
            time.sleep(.06)
            if popup(submenu(bar,i)):return popup(submenu(bar,i))
        dismiss()
    return None
def screenshot(h,name):
    if not h or klass(h)!='#32768' or h not in dict(popups()):return None
    r=W.RECT()
    assert winrect(h,ref(r))
    w,b=r.right-r.left,r.bottom-r.top
    if not (8<w<=8192 and 8<b<=4500):return
    G=C.WinDLL('gdi32')
    dc=proto(U,'GetDC',H,H)(h)
    mem=proto(G,'CreateCompatibleDC',H,H)(dc)
    bm=proto(G,'CreateCompatibleBitmap',H,H,C.c_int,C.c_int)(dc,w,b)
    sel=proto(G,'SelectObject',H,H,H)
    last=sel(mem,bm)
    try:
        # Only the private popup. Never capture the desktop or application window.
        success=proto(U,'PrintWindow',W.BOOL,H,H,D)(h,mem,2)
        sel(mem,last)
        if not success:return
        head=C.create_string_buffer(struct.pack('<IiiHHIIiiII',40,w,-b,1,32,0,0,0,0,0,0))
        data=C.create_string_buffer(4*w*b)
        if not proto(G,'GetDIBits',C.c_int,H,H,D,D,H,H,D)(mem,bm,0,b,data,head,0):return
        raw=data.raw
        def chunk(kind,d):
            return struct.pack('>I',len(d))+kind+d+struct.pack('>I',zlib.crc32(kind+d))
        rgb=bytearray(3*w*b)
        rgb[0::3],rgb[1::3],rgb[2::3]=raw[2::4],raw[1::4],raw[::4]
        scan=b''.join(b'\0'+rgb[j:j+w*3] for j in range(0,len(rgb),3*w))
        png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,b,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(scan))+chunk(b'IEND',b'')
        (report/name).write_bytes(png)
        return w,b,len(set(rgb))
    finally:
        proto(G,'DeleteObject',W.BOOL,H)(bm)
        proto(G,'DeleteDC',W.BOOL,H)(mem)
        proto(U,'ReleaseDC',C.c_int,H,H)(h,dc)
def owner():
    return next((h for h,p,title,w,b in windows() if p==app.pid and w>=500 and b>=300 and getmenu(h) and count(getmenu(h))>=6),None)
def lit(m):
    return next((r['index'] for r in rows(m) if r['state']&128),None)
def expand(m,k):
    child=submenu(m,k)
    if not child or not popup(m):return None
    for _ in range(count(m)+2):
        j=lit(m)
        if j==k:break
        key(40)
        if lit(m)==j or not popup(m):return None
    if lit(m)!=k:return None
    key(39)
    time.sleep(.25)
    return popup(child)
def run():
    global hwnd,bar
    hwnd=wait_for(owner,100)
    time.sleep(3)
    alive()
    assert hwnd==owner()
    bar=getmenu(hwnd)
    work=W.RECT()
    U.SystemParametersInfoW(48,0,ref(work),0)
    top=rows(bar,True)
    result={'work':[work.left,work.top,work.right,work.bottom],'dpi':proto(U,'GetDpiForWindow',D,H)(hwnd),'top':top,'menus':{}}
    def store():put(report/'menus.json',result)
    store()
    print('main',app.pid,len(top),result['work'],result['dpi'],flush=True)
    for i,entry in enumerate(top):
        item=entry['label'].replace('&','')
        m=submenu(bar,i)
        if not m:continue
        result['menus'][i]={'label':entry['label'],'lines':rows(m)}
    store()
    for i,entry in enumerate(top):
        if i not in result['menus']:continue
        group=result['menus'][i]
        h=open_at(i)
        time.sleep(.24)
        m=submenu(bar,i)
        h=popup(m)
        lines=rows(m)
        group.update(lines=lines,opened=bool(h))
        children={}
        for j,r in enumerate(lines):
            if r['sub'] and re.search(r'Sapphire|Red Giant|^RG |脚本|腳本|スクリプト|Scripts|BCC',r['label'].replace('&',''),re.I):
                children[j]=rows(submenu(m,j))
        group['children']=children
        item=entry['label'].replace('&','')
        fx=bool(re.match('effect|效果|エフェクト|特效',item,re.I) or any('Sapphire' in x['label'] for x in lines))
        if h and (fx or len(lines)>=30 or re.match('Window|窗口|ウィンドウ|視窗',item,re.I)):
            group['image']=screenshot(h,f'popup{i}.png')
        breaks=[j for j,x in enumerate(lines) if x['split']]
        print('menu',i,'opened',bool(h),'n',len(lines),'split',breaks,'image',group.get('image'),flush=True)
        store()
        if h and fx:
            def sample():
                return [lit(m),len(popups())]
            moves=[sample()]
            for k in (36,40,39,37):
                if not popup(m):break
                key(k);moves.append(sample())
            group['keys']=moves
            store()
        dismiss()
        targets=[]
        for pattern in (r'^Sapphire',r'^(RG |Red Giant)',r'脚本|腳本|スクリプト|Scripts'):
            ix=[j for j in children if re.search(pattern,lines[j]['label'].replace('&',''),re.I) and not lines[j]['state']&3]
            if ix:targets.append(max(ix,key=lambda j:len(children[j])))
        for j in targets:
            if not open_at(i):continue
            m=submenu(bar,i)
            child=expand(m,j)
            if child:
                children[j]=rows(submenu(m,j))
                group.setdefault('shown',{})[j]=screenshot(child,f'popup{i}-{j}.png')
            dismiss();store()
    store()
    print('menu entries saved')
def close_owned():
    if K.WaitForSingleObject(app.proc,0)==0:return
    if not fault and (h:=owner()):
        if popups():U.PostMessageW(h,0x1f,0,0);time.sleep(.2)
        U.PostMessageW(h,0x10,0,0)
        K.WaitForSingleObject(app.proc,12000)
    if K.WaitForSingleObject(app.proc,0)!=0:
        print('stopping only own job',sorted(get_job()[1]))
        K.TerminateJobObject(job,98)
        K.WaitForSingleObject(app.proc,5000)
assert check()==stamp
launched=time.monotonic()
app=start_child([sys.executable,str(Path('fake.py').resolve())],log)
watch=threading.Thread(target=guard,daemon=True)
watch.start()
try:
    run()
finally:
    try:close_owned()
    finally:
        stop.set();watch.join(timeout=8)
        print('job remains',sorted(get_job()[1]),'fault',fault,'min commit',int(minimum))
        K.CloseHandle(job);K.CloseHandle(app.proc)
        proto(U,'CloseDesktop',W.BOOL,H)(desk)
        time.sleep(2)
        print('elapsed',time.monotonic()-launched)

data=json.loads((root/'menus.json').read_text())
print(data['menus']['4'].get('keys'))
print(data['menus']['4'].get('shown'))
assert data['menus']['4']['image'][2]>2
