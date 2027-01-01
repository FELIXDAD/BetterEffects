"""Run one script and all its children on our own hidden desktop with a commit cap."""
from checks import info,report
import ctypes as C, ctypes.wintypes as W, os, sys, msvcrt, subprocess, time, threading
K=C.WinDLL('kernel32',use_last_error=True)
U=C.WinDLL('user32',use_last_error=True)
P=C.c_void_p
K.CreateJobObjectW.restype=U.CreateDesktopW.restype=W.HANDLE
K.OpenProcess.restype=W.HANDLE
K.ResumeThread.restype=W.DWORD
K.WaitForSingleObject.restype=W.DWORD
class SI(C.Structure):
    _fields_=[('size',W.DWORD),('reserved',W.LPWSTR),('desktop',W.LPWSTR),('title',W.LPWSTR),
              ('n',W.DWORD*8),('show',W.WORD),('r2',W.WORD),('r3',P),('i',P),('o',P),('e',P)]
class PI(C.Structure):
    _fields_=[('p',W.HANDLE),('t',W.HANDLE),('pid',W.DWORD),('tid',W.DWORD)]
def check(ok):
    if not ok: raise C.WinError(C.get_last_error())
def prompts(desk,job):
    found=[]
    @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    def visit(hwnd,_):
        h=W.HWND(hwnd)
        if not U.IsWindowVisible(h): return True
        title=C.create_unicode_buffer(512); name=C.create_unicode_buffer(160)
        U.GetWindowTextW(h,title,len(title));U.GetClassNameW(h,name,len(name))
        text=title.value.lower()
        if (name.value=='#32770' and not any(w in text for w in ('新建摄像机','camera settings','纯色设置','solid settings','新建空对象','新建形状图层','新建纯色'))) or any(t in text for t in ('license','licence','authoriz','sign in','log in','registration','activate','login','授权','登录','许可','激活','注册','error','crash','error report','recovery','recover','restore','subscription','payment','billing','activation','购买','付款','收费','订阅','崩溃','恢复','登录','サインイン','復元','認証')):
            pid=W.DWORD(); U.GetWindowThreadProcessId(h,C.byref(pid))
            found.append(pid.value)
        return True
    C.set_last_error(0)
    # A new desktop may have no top-level windows yet.
    if not U.EnumDesktopWindows(desk,visit,0) and C.get_last_error():
        raise C.WinError(C.get_last_error())
    return found
def live(job):
    buf=C.create_string_buffer(8+512*C.sizeof(P))
    check(K.QueryInformationJobObject(job,3,buf,C.sizeof(buf),None))
    count=W.DWORD.from_buffer(buf,4).value
    assert count<=512
    return list((C.c_size_t*count).from_buffer(buf,8))
def execute(script,work,log,limit,monitor):
    known=set()
    assert C.sizeof(P)==8 and C.sizeof(SI)==104
    name='BAE-Trial-'+os.urandom(16).hex()
    desk=W.HANDLE(U.CreateDesktopW(name,None,None,0,0x1ff,None))
    check(desk.value)
    job=W.HANDLE(K.CreateJobObjectW(None,None))
    proc=PI(); start=time.monotonic(); launched=False
    try:
        check(job.value)
        cfg=C.create_string_buffer(144)
        W.DWORD.from_buffer(cfg,16).value=0x2000|0x200
        # Reserve room for the monitor and transport. All app descendants share this cap.
        C.c_size_t.from_buffer(cfg,120).value=min(13_500_000_000,max(1,int((info()[2]-4.9)*2**30)))
        check(K.SetInformationJobObject(job,9,cfg,C.sizeof(cfg)))
        si=SI(desktop=name);si.size=C.sizeof(si);si.n[7]=0x100
        cmd=C.create_unicode_buffer(subprocess.list2cmdline([sys.executable,'-X','utf8','-B','-u','-c','import sys;exec(sys.stdin.buffer.read().decode("utf8"))']))
        rd,wr=os.pipe()
        with os.fdopen(rd,'rb',buffering=0) as source,os.fdopen(wr,'wb',buffering=0) as sink,log.open('xb') as f:
            si.i=msvcrt.get_osfhandle(source.fileno());si.o=si.e=msvcrt.get_osfhandle(f.fileno())
            for h in (si.i,si.o):os.set_handle_inheritable(h,True)
            try:
                check(K.CreateProcessW(sys.executable,cmd,None,None,True,0x08000004,None,str(work),C.byref(si),C.byref(proc)))
            finally:
                for h in (si.i,si.o):os.set_handle_inheritable(h,False)
            source.close()
            try:
                check(K.AssignProcessToJobObject(job,W.HANDLE(proc.p)))
                monitor(job)
                check(K.ResumeThread(W.HANDLE(proc.t))!=0xffffffff)
                launched=True
            finally:
                K.CloseHandle(W.HANDLE(proc.t))
                if not launched: K.TerminateProcess(W.HANDLE(proc.p),125)
            def feed():
                try:
                    data=memoryview(script.encode('utf8'))
                    while data:data=data[sink.write(data):]
                except BrokenPipeError:pass
                finally:sink.close()
            writer=threading.Thread(target=feed,daemon=True);writer.start()
            while True:
                known.update(live(job))
                monitor(job)
                if time.monotonic()-start>=limit:raise RuntimeError('STOP time limit')
                if prompts(desk,job):raise RuntimeError('SKIP dialog on trial desktop')
                ret=K.WaitForSingleObject(W.HANDLE(proc.p),150)
                if not ret:break
                check(ret==258)
            writer.join(2)
            result=W.DWORD()
            check(K.GetExitCodeProcess(W.HANDLE(proc.p),C.byref(result)))
            return result.value
    finally:
        if job.value:
            try:
                # The last SIZE_T in JOBOBJECT_EXTENDED_LIMIT_INFORMATION on Win64
                # is the high-water mark of committed memory across the entire job.
                usage=C.create_string_buffer(144)
                if K.QueryInformationJobObject(job,9,usage,C.sizeof(usage),None):
                    peak=C.c_size_t.from_buffer(usage,136).value
                    print('USAGE jobPeakBytes',peak,flush=True)
                else:
                    print('USAGE jobPeakUnavailable',C.get_last_error(),flush=True)
            finally:
                # Enumerate this job only, recheck each process handle before stopping it.
                owned=live(job)
                for pid in owned:
                    h=W.HANDLE(K.OpenProcess(0x101001,0,pid))
                    if not h:continue
                    try:
                        mine=W.BOOL()
                        if K.IsProcessInJob(h,job,C.byref(mine)) and mine.value and K.WaitForSingleObject(h,0)==258:
                            K.TerminateProcess(h,74)
                            K.WaitForSingleObject(h,1500)
                    finally: K.CloseHandle(h)
                report(owned=sorted(known|set(owned)),active=live(job))
                K.CloseHandle(job)
        if proc.p:
            K.WaitForSingleObject(W.HANDLE(proc.p),3000)
            K.CloseHandle(W.HANDLE(proc.p))
        U.CloseDesktop(desk)
