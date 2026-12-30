"""One private Windows desktop, one child job. Never switch desktops or send global input."""
import ctypes as C
from ctypes import wintypes as W
import os, re, subprocess as sp, sys, threading, time, uuid
from pathlib import Path
K, U, P = [C.WinDLL(n, use_last_error=True) for n in ('kernel32','user32','psapi')]
H, D, Z, V = W.HANDLE, W.DWORD, C.c_size_t, C.c_void_p
MIB = 1024**2
def api(lib, name, result, *args):
    f = getattr(lib, name)
    f.restype, f.argtypes = result, args
    return f
def ok(x):
    if not x: raise C.WinError(C.get_last_error())
    return x
class Startup(C.Structure):
    _fields_ = [('size',D),('reserved',W.LPWSTR),('desktop',W.LPWSTR),('title',W.LPWSTR)] + [(n,D) for n in 'x y w h cx cy fill flags'.split()] + [('show',W.WORD),('count',W.WORD),('pad',V),('stdin',H),('stdout',H),('stderr',H)]
class Process(C.Structure):
    _fields_=[('process',H),('thread',H),('pid',D),('tid',D)]
class Limits(C.Structure):
    _fields_=[('user',C.c_int64),('job',C.c_int64),('flags',D),('min',Z),('max',Z),('n',D),('mask',Z),('priority',D),('schedule',D)]
class Extended(C.Structure):
    _fields_=[('basic',Limits),('io',C.c_uint64*6),('single',Z),('total',Z),('ppeak',Z),('jpeak',Z)]
class Perf(C.Structure):
    _fields_=[('cb',D)]+[(s,Z) for s in 'used limit high phys avail cache kernel paged nonpaged page'.split()]+[('counts',D*3)]
class Pids(C.Structure):
    _fields_=[('total',D),('count',D),('ids',Z*256)]
close=api(K,'CloseHandle',W.BOOL,H)
query=api(K,'QueryInformationJobObject',W.BOOL,H,D,V,D,V)
getpid=api(U,'GetWindowThreadProcessId',D,H,V)
visible=api(U,'IsWindowVisible',W.BOOL,H)
owner=api(U,'GetWindow',H,H,D)
rect=api(U,'GetWindowRect',W.BOOL,H,V)
title=api(U,'GetWindowTextW',C.c_int,H,W.LPWSTR,C.c_int)
kind=api(U,'GetClassNameW',C.c_int,H,W.LPWSTR,C.c_int)
callback=C.WINFUNCTYPE(W.BOOL,H,W.LPARAM)
enum=api(U,'EnumDesktopWindows',W.BOOL,H,callback,W.LPARAM)
end=api(K,'TerminateJobObject',W.BOOL,H,D)
def usage(ci):
    mem=Perf()
    ok(P.GetPerformanceInfo(C.byref(mem),C.sizeof(mem)))
    room=(mem.limit-mem.used)*mem.page//MIB
    if not ci and mem.avail*mem.page//MIB<10240: raise RuntimeError('physical headroom below 10 GiB')
    if ci: return room,0
    data=sp.check_output(['nvidia-smi','--query-gpu=memory.used','--format=csv,noheader,nounits'],timeout=3,text=True,creationflags=sp.CREATE_NO_WINDOW)
    return room,sum(int(x) for x in data.splitlines())
def fault(start):
    age=int((time.monotonic()-start)*1000)+1000
    query=f"*[System[(Provider[@Name='Display'] or Provider[@Name='nvlddmkm']) and TimeCreated[timediff(@SystemTime)<={age}]]]"
    return bool(sp.check_output(['wevtutil','qe','System','/c:1','/rd:true','/q:'+query],timeout=4,creationflags=sp.CREATE_NO_WINDOW).strip())
def windows(desktop, ids):
    result=[]
    @callback
    def each(h,_):
        p=D()
        thread=getpid(h,C.byref(p))
        if p.value in ids:
            t=C.create_unicode_buffer(256)
            k=C.create_unicode_buffer(128)
            r=W.RECT()
            kind(h,k,128)
            title(h,t,256)
            rect(h,C.byref(r))
            result.append((h,p.value,thread,k.value,t.value,owner(h,4),bool(visible(h)),r.left,r.top,r.right-r.left,r.bottom-r.top))
        return 1
    ok(enum(desktop,each,0))
    return sorted(result)
def snapshot(hwnd, filename, w, h):
    """Capture only the reported test window, never the active desktop."""
    import struct
    if w<1 or h<1 or w*h>16000000: return
    G=C.WinDLL('gdi32')
    source=ok(api(U,'GetWindowDC',H,H)(hwnd))
    dc=ok(api(G,'CreateCompatibleDC',H,H)(source))
    bmp=ok(api(G,'CreateCompatibleBitmap',H,H,D,D)(source,w,h))
    select=api(G,'SelectObject',H,H,H)
    previous=select(dc,bmp)
    try:
        shown=api(U,'PrintWindow',W.BOOL,H,H,D)(hwnd,dc,2)
        select(dc,previous)
        pixels=C.create_string_buffer(w*h*4)
        head=struct.pack('<IiiHHIIiiII',40,w,h,1,32,0,len(pixels),0,0,0,0)
        info=C.create_string_buffer(head)
        got=api(G,'GetDIBits',C.c_int,H,H,D,D,V,V,D)(dc,bmp,0,h,pixels,info,0)
        if shown and got==h:
            filename.write_bytes(struct.pack('<2sIHHI',b'BM',54+len(pixels),0,0,54)+head+pixels.raw)
            print('captured',filename.name,w,h,flush=True)
    finally:
        api(G,'DeleteObject',W.BOOL,H)(bmp)
        api(G,'DeleteDC',W.BOOL,H)(dc)
        api(U,'ReleaseDC',C.c_int,H,H)(hwnd,source)
def processes(job):
    ps=Pids()
    ok(query(job,3,C.byref(ps),C.sizeof(ps),None))
    return set(ps.ids[:ps.count])
def run(argv, folder, mode, ci=False, seconds=60, ui=None, activity=None):
    import msvcrt
    root=Path(folder).resolve()
    if not ci and not root.is_relative_to(Path(r'D:\AITEMP\bae-plug-1231').resolve()): raise RuntimeError('invalid test directory')
    root.mkdir(exist_ok=True,parents=True)
    name='bae-check-'+uuid.uuid4().hex
    start=time.monotonic()
    before=usage(ci)
    print(mode,'before: commit free, GPU used (MiB)',before,flush=True)
    if not ci and (time.time()>=1798657500 or before[0]<25600 or fault(start)): raise RuntimeError('insufficient commit or driver event')
    si=Startup()
    si.size=C.sizeof(si)
    si.desktop=None if ui else name
    pi=Process()
    job=ok(api(K,'CreateJobObjectW',H,V,W.LPCWSTR)(None,None))
    desk=None if ui else ok(api(U,'CreateDesktopW',H,W.LPCWSTR,V,V,D,D,V)(name,None,None,0,0x10000000,None))
    limits=Extended()
    limits.basic.flags=0x2200
    limits.total=5_000_000_000
    ok(api(K,'SetInformationJobObject',W.BOOL,H,D,V,D)(job,9,C.byref(limits),C.sizeof(limits)))
    finished=threading.Event()
    errors=[]
    def guard():
        while not finished.wait(1):
            try:
                if activity: activity.check()
                free,gpu=usage(ci)
                if not ci and (time.time()>=1798657500 or free<10240 or gpu-before[1]>=5700 or fault(start)): raise RuntimeError(f'safety stop {free} MiB commit free, GPU {gpu} MiB')
                if (root.parent/'STOP').exists() or time.monotonic()-start>seconds: raise RuntimeError('stop or timeout')
            except Exception as e:
                errors.append(str(e))
                end(job,1)
                return
    watcher=threading.Thread(target=guard,daemon=True)
    try:
        log=root/'runner.log'
        with log.open('wb') as out, open(os.devnull,'rb') as inp:
            si.flags=0x100
            si.stdin=msvcrt.get_osfhandle(inp.fileno())
            si.stdout=si.stderr=msvcrt.get_osfhandle(out.fileno())
            for handle in (si.stdin,si.stdout): os.set_handle_inheritable(handle,True)
            env=dict(os.environ,BAE_HOME=str(root/'home'),TEMP=str(root),TMP=str(root),BAE_AEX_TIMING='1',BAE_AEX_TRACE='0' if ui else '1',PYTHONDONTWRITEBYTECODE='1')
            envblock=C.create_unicode_buffer(chr(0).join(f'{k}={v}' for k,v in sorted(env.items()))+chr(0))
            cmd=C.create_unicode_buffer(sp.list2cmdline([str(x) for x in argv]))
            create=api(K,'CreateProcessW',W.BOOL,W.LPCWSTR,W.LPWSTR,V,V,W.BOOL,D,V,W.LPCWSTR,V,V)
            ok(create(str(argv[0]),cmd,None,None,True,0x08000404,envblock,str(root),C.byref(si),C.byref(pi)))
            if not api(K,'AssignProcessToJobObject',W.BOOL,H,H)(job,pi.process):
                api(K,'TerminateProcess',W.BOOL,H,D)(pi.process,1)
                raise C.WinError(C.get_last_error())
            watcher.start()
            if api(K,'ResumeThread',D,H)(pi.thread)==0xffffffff: raise C.WinError(C.get_last_error())
            if ui: return ui(pi,job,root,errors)
            previous=[]
            print('pid',pi.pid,flush=True)
            wait=api(K,'WaitForSingleObject',D,H,D)
            while wait(pi.process,100)==258:
                now=windows(desk,processes(job))
                if now!=previous:
                    print('seconds',round(time.monotonic()-start,2),'windows (hwnd,pid,tid,class,title,owner,visible,x,y,w,h)',now,flush=True)
                    previous=now
                for h,p,tid,cls,label,ow,seen,x,y,w,ht in now:
                    if not seen or not w or not ht: continue
                    license=re.search(r'licen[cs]e|activat|regist|serial|sign.in|log.in|trial|purchase|buy|授权|激活|注册|登录|试用|购买',label,re.I)
                    expected={'element':r'(Element (3D )?[-: ]*)?Scene Setup','looks':r'Magic Bullet Looks','flares':r'Optical Flares( Options)?','fixture':r'BAE test editor'}
                    if license or not re.fullmatch(expected.get(mode,r'(?!)'),label,re.I):
                        snapshot(h,root/'unknown.bmp',w,ht)
                        errors.append('unrecognized window; no input sent')
                        return False
                    print('editor appeared',mode,round(time.monotonic()-start,2),flush=True)
                    time.sleep(1)
                    snapshot(h,root/'editor.bmp',w,ht)
                    return True
            code=D()
            ok(api(K,'GetExitCodeProcess',W.BOOL,H,V)(pi.process,C.byref(code)))
            print('exit',code.value,flush=True)
            return not errors and code.value==0 and mode in ('try','clean')
    finally:
        end(job,1)
        if pi.process: api(K,'WaitForSingleObject',D,H,D)(pi.process,3000)
        finished.set()
        if watcher.is_alive(): watcher.join(8)
        ok(query(job,9,C.byref(limits),C.sizeof(limits),None))
        for h in [pi.thread,pi.process,job]:
            if h: close(h)
        if desk: api(U,'CloseDesktop',W.BOOL,H)(desk)
        print(mode,'after: commit free, GPU used (MiB)',usage(ci),'peak job MiB',limits.jpeak//MIB,'stop',errors,flush=True)
        if not ci and fault(start): raise RuntimeError('driver event, stop all')
