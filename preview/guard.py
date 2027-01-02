"""Protect a single isolated offscreen benchmark on a dedicated Windows desktop."""
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

clock=time.perf_counter

def read_after(path,position):
    try:
        with path.open('rb') as f:
            f.seek(position)
            return f.read()
    except (PermissionError,FileNotFoundError):
        return b''

# Windows only. The supervisor never loads a plug-in or changes the input desktop.
# The hidden desktop and suspended worker pattern follows the train's desk016.py.
if os.name=='nt':
    from ctypes import wintypes as W
    import datetime
    import hashlib
    import msvcrt
    import uuid
    C=ctypes
    K=C.WinDLL('kernel32',use_last_error=True)
    U=C.WinDLL('user32',use_last_error=True)
    EV=C.WinDLL('wevtapi',use_last_error=True)
    H=W.HANDLE
    P=C.c_void_p
    for fn in (U.CreateDesktopW,U.GetThreadDesktop,U.OpenInputDesktop,K.CreateJobObjectW,
               K.CreateEventW,K.CreateToolhelp32Snapshot,K.GetCurrentProcess,EV.EvtSubscribe):
        fn.restype=H
    K.WaitForSingleObject.restype=W.DWORD
    K.ResumeThread.restype=W.DWORD
    ROOT=Path(r'D:\AITEMP\bae-heavy-019')
    GIB=1024**3
    MAX_ADDED=6_000_000_000
    MAX_BOARD=20_000_000_000
    class Startup(C.Structure):
        _fields_=[('size',W.DWORD),('reserved',W.LPWSTR),('desktop',W.LPWSTR),('title',W.LPWSTR),
                  ('n',W.DWORD*8),('show',W.WORD),('r2',W.WORD),('r3',P),('i',P),('o',P),('e',P)]
    class Process(C.Structure):
        _fields_=[('p',H),('t',H),('pid',W.DWORD),('tid',W.DWORD)]
    class Performance(C.Structure):
        _fields_=[('cb',W.DWORD)]+[(s,C.c_size_t) for s in
                'used limit peak physical available cache kernel paged nonpaged page'.split()]+[('extra',W.DWORD*3)]
    class ProcessEntry(C.Structure):
        _fields_=[('size',W.DWORD),('usage',W.DWORD),('pid',W.DWORD),('heap',C.c_size_t),
                  ('fields',W.DWORD*5),('image',W.WCHAR*260)]

    def ok(value):
        if not value:
            raise C.WinError(C.get_last_error())
        return value

    def desktop_name(desktop):
        name=C.create_unicode_buffer(256)
        need=W.DWORD()
        ok(U.GetUserObjectInformationW(desktop,2,name,C.sizeof(name),C.byref(need)))
        return name.value

    def require_hidden():
        thread=H(ok(U.GetThreadDesktop(K.GetCurrentThreadId())))
        assigned=W.BOOL()
        ok(K.IsProcessInJob(H(K.GetCurrentProcess()),None,C.byref(assigned)))
        if not assigned.value or desktop_name(thread)!=os.environ['PERF_HIDDEN_NAME']:
            raise RuntimeError('Test worker is not on its private desktop in a job')
        if os.getpid()!=int((ROOT/'active-worker.txt').read_text(encoding='ascii')):
            raise RuntimeError('Unexpected test worker')

    def last_input():
        m=(W.DWORD*2)(8,0)
        ok(U.GetLastInputInfo(C.byref(m)))
        return m[1]

    def available_commit():
        x=Performance()
        x.cb=C.sizeof(x)
        ok(C.windll.psapi.GetPerformanceInfo(C.byref(x),x.cb))
        return (x.limit-x.used)*x.page

    def snapshot():
        # No file contents. A digest covers each relative name, type and timestamp.
        result=[]
        for key in ('APPDATA','LOCALAPPDATA'):
            root=Path(os.environ[key])/'BAE'
            def failed(e):
                raise e
            entries=[]
            if root.exists():
                for here,dirs,files in os.walk(root,onerror=failed,followlinks=False):
                    here=Path(here)
                    for name in ['']+files:
                        p=here/name
                        entries.append((str(p.relative_to(root)),bool(name),p.lstat().st_mtime_ns))
                    for name in dirs[:]:
                        p=here/name
                        st=p.lstat()
                        if st.st_file_attributes&0x400:
                            entries.append((str(p.relative_to(root)),False,st.st_mtime_ns))
                            dirs.remove(name)
            digest=hashlib.sha256(json.dumps(sorted(entries),ensure_ascii=True).encode()).hexdigest()
            result.append(dict(root=key,files=sum(v[1] for v in entries),entries=len(entries),
                               max_mtime_ns=max([v[2] for v in entries] or [0]),digest=digest))
        return result

    def apps(job):
        foreign,mains=app_sample(job)
        if not foreign and mains<=1:
            return
        time.sleep(.05)
        again,count=app_sample(job)
        if foreign & again:
            raise RuntimeError('Another BAE process is running')
        if mains>1 and count>1:
            raise RuntimeError('Overlapping BAE processes')

    def app_sample(job):
        ids=set()
        if job:
            b=C.create_string_buffer(8+256*8)
            ok(K.QueryInformationJobObject(job,3,b,C.sizeof(b),None))
            count=W.DWORD.from_buffer(b,4).value
            ids={C.c_size_t.from_buffer(b,8+8*i).value for i in range(count)}
        h=H(K.CreateToolhelp32Snapshot(2,0))
        if not h.value or h.value==C.c_void_p(-1).value:
            raise RuntimeError('Cannot enumerate processes')
        try:
            item=ProcessEntry()
            item.size=C.sizeof(item)
            ok(K.Process32FirstW(h,C.byref(item)))
            main=0
            foreign=set()
            while True:
                name=item.image.lower()
                if name in ('bae.exe','bae-aex-runner.exe'):
                    if item.pid not in ids:
                        foreign.add(item.pid)
                    main+=int(name=='bae.exe')
                if not K.Process32NextW(h,C.byref(item)):
                    if C.get_last_error()!=18:
                        raise C.WinError(C.get_last_error())
                    break
            return foreign,main
        finally:
            K.CloseHandle(h)

    def has_dialog(desk):
        blocked=[]
        @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
        def window(hwnd,_):
            if U.IsWindowVisible(H(hwnd)):
                title=C.create_unicode_buffer(200)
                klass=C.create_unicode_buffer(128)
                U.GetWindowTextW(H(hwnd),title,len(title))
                U.GetClassNameW(H(hwnd),klass,len(klass))
                if klass.value=='#32770' or re.search('licen[cs]e|sign in|login|activation|authoriz|crash|授权|激活|登录',title.value,re.I):
                    blocked.append(True)
            return True
        C.set_last_error(0)
        if not U.EnumDesktopWindows(desk,window,0) and C.get_last_error():
            raise C.WinError(C.get_last_error())
        return bool(blocked)

    class Driver:
        def __init__(self):
            base=Path(os.environ['SystemRoot'])/'System32/nvml.dll'
            if not base.is_file():
                base=Path(os.environ['ProgramFiles'])/'NVIDIA Corporation/NVSMI/nvml.dll'
            self.nv=C.WinDLL(str(base))
            def success(code):
                if code:
                    raise RuntimeError('NVIDIA driver error '+str(code))
            self.check=success
            success(self.nv.nvmlInit_v2())
            self.card=H()
            count=C.c_uint()
            success(self.nv.nvmlDeviceGetCount_v2(C.byref(count)))
            for i in range(count.value):
                name=C.create_string_buffer(128)
                success(self.nv.nvmlDeviceGetHandleByIndex_v2(i,C.byref(self.card)))
                success(self.nv.nvmlDeviceGetName(self.card,name,len(name)))
                if b'5090' in name.value:
                    self.label=name.value.decode('ascii','replace')
                    break
            else:
                raise RuntimeError('5090 not found')
            self.event=H(ok(K.CreateEventW(None,False,False,None)))
            query=("*[System[(Provider[@Name='nvlddmkm'] or Provider[@Name='Display'] or "
                   "Provider[@Name='Microsoft-Windows-DxgKrnl']) and "
                   "(Level=1 or Level=2 or Level=3 or EventID=4101)]]")
            self.sub=H(ok(EV.EvtSubscribe(None,self.event,'System',query,None,None,None,1)))

        def sample(self):
            code=K.WaitForSingleObject(self.event,0)
            if code==0:
                item=H()
                count=W.DWORD()
                if EV.EvtNext(self.sub,1,C.byref(item),0,0,C.byref(count)):
                    EV.EvtClose(item)
                    raise RuntimeError('Graphics driver event')
                if C.get_last_error() not in (259,1460):
                    raise RuntimeError('Driver event read failed')
            elif code!=258:
                raise RuntimeError('Driver event monitor failed')
            data=(C.c_ulonglong*3)()
            self.check(self.nv.nvmlDeviceGetMemoryInfo(self.card,C.byref(data)))
            rates=(C.c_uint*2)()
            self.check(self.nv.nvmlDeviceGetUtilizationRates(self.card,C.byref(rates)))
            if not (0<=data[2]<=data[0] and data[0] and max(rates)<=100):
                raise RuntimeError('Invalid GPU sample')
            return data[2],data[0],rates[0],rates[1]

        def close(self):
            EV.EvtClose(self.sub)
            K.CloseHandle(self.event)
            self.nv.nvmlShutdown()

    def supervise(entry, started):
        if C.sizeof(P)!=8 or C.sizeof(Startup)!=104 or C.sizeof(ProcessEntry)!=568:
            raise RuntimeError('Use 64-bit Windows Python')
        if Path.cwd().resolve()!=ROOT or entry.resolve().parent!=ROOT or ROOT.resolve()!=ROOT:
            raise RuntimeError('Use the dedicated work directory')
        if sys.version_info<(3,10):
            raise RuntimeError('Use Python 3.10 or later')
        stop=ROOT/'STOP'
        if stop.exists():
            raise RuntimeError('STOP requested')
        jst=datetime.timezone(datetime.timedelta(hours=9))
        instant=datetime.datetime.now(jst)
        begin=datetime.datetime(2027,1,2,20,0,tzinfo=jst)
        until=begin+datetime.timedelta(minutes=20)
        if not begin<=instant<until:
            raise RuntimeError('Outside the approved acceptance window')
        end=min(started+19*60,clock()+(until-instant).total_seconds())-10
        out=ROOT/'measurements'
        out.mkdir()
        record=out/('guard-'+uuid.uuid4().hex[:8])
        record.mkdir()
        state={'started':instant.isoformat(),'gpu_added_limit':MAX_ADDED,'board_limit':MAX_BOARD,'low_commit_bytes':30*GIB,
               'gpu_peak':0,'available_min':2**64-1,'outcome':'incomplete'}
        before=snapshot()
        state['before']=before
        desktop=job=driver=None
        pi=Process()
        marker=ROOT/'active-worker.txt'
        errors={}
        assigned=False
        wrote=False
        result=1
        try:
            if marker.exists():
                raise RuntimeError('Another worker marker exists')
            baseline=last_input()
            apps(None)
            driver=Driver()
            state['driver']=driver.label
            def watch(preflight=False):
                if clock()>=end or stop.exists():
                    raise RuntimeError('Time limit or STOP')
                if baseline!=last_input():
                    raise RuntimeError('User input')
                left=available_commit()
                state['available_min']=min(left,state['available_min'])
                if left<(33 if preflight else 30)*GIB:
                    raise RuntimeError('Available commit below limit')
                used,total,gpu_busy,memory_busy=driver.sample()
                if 'gpu_cap_bytes' not in state:
                    state.update(gpu_start=used,gpu_total=total,gpu_start_used_pct=100*used/total,
                                 gpu_start_busy_pct=gpu_busy,gpu_start_memory_busy_pct=memory_busy,
                                 gpu_cap_bytes=min(MAX_BOARD,used+MAX_ADDED))
                    print('Adapter baseline (bytes, GPU %, memory %, cap):',
                          used,gpu_busy,memory_busy,state['gpu_cap_bytes'],flush=True)
                state['gpu_peak']=max(used,state['gpu_peak'])
                with (record/'adapter.tsv').open('a', encoding='ascii') as usage:
                    print(clock(), used, left, gpu_busy, memory_busy, sep='\t', file=usage)
                if used>state['gpu_cap_bytes']:
                    raise RuntimeError('Dedicated memory above limit')
                apps(job if assigned else None)
                if desktop:
                    current=H(ok(U.OpenInputDesktop(0,False,1)))
                    try:
                        if desktop_name(current)==name:
                            raise RuntimeError('Private desktop is visible')
                    finally:
                        U.CloseDesktop(current)
                    if has_dialog(desktop):
                        raise RuntimeError('Unexpected dialog')
                # No shared "active" file. Inspect each new tail once even
                # if the child has switched to the next project.
                for file in out.glob('*/stderr.log'):
                    offset=errors.get(file,0)
                    if file.stat().st_size>offset:
                        data=read_after(file,max(0,offset-100))
                        if re.search(rb'device (was )?lost|DXGI_ERROR_DEVICE|GPU hang|device removed',data,re.I):
                            raise RuntimeError('Graphics driver failure in application log')
                        if data:
                            errors[file]=max(0,offset-100)+len(data)
                if (out/'gpu.stop').exists():
                    raise RuntimeError('GPU error reported by BAE')
            watch(True)
            name='BaePreview-'+uuid.uuid4().hex
            desktop=H(ok(U.CreateDesktopW(name,None,None,0,0x1ff,None)))
            job=H(ok(K.CreateJobObjectW(None,None)))
            limits=C.create_string_buffer(144)
            W.DWORD.from_buffer(limits,16).value=0x2000
            ok(K.SetInformationJobObject(job,9,limits,C.sizeof(limits)))
            cmd=C.create_unicode_buffer(sp.list2cmdline([sys.executable,'-I','-B','-X','utf8','-u',str(entry),*sys.argv[1:]]))
            # The worker is launched directly from the trusted script directory.
            si=Startup(desktop='WinSta0\\'+name)
            si.size=C.sizeof(si)
            si.n[7]=0x100
            env=dict(os.environ,PERF_HIDDEN_NAME=name,PERF_CLOCK_END=str(end-4),PERF_GPU_LABEL=driver.label)
            block=C.create_unicode_buffer('\0'.join(f'{k}={env[k]}' for k in sorted(env,key=str.upper))+'\0\0')
            report_at=clock()+60
            with (record/'worker.log').open('xb') as log, open(os.devnull,'rb') as null:
                si.i=msvcrt.get_osfhandle(null.fileno())
                si.o=si.e=msvcrt.get_osfhandle(log.fileno())
                for h in (si.i,si.o):
                    os.set_handle_inheritable(h,True)
                try:
                    ok(K.CreateProcessW(sys.executable,cmd,None,None,True,0x08000404,block,str(ROOT),C.byref(si),C.byref(pi)))
                finally:
                    for h in (si.i,si.o):
                        os.set_handle_inheritable(h,False)
                ok(K.AssignProcessToJobObject(job,H(pi.p)))
                assigned=True
                with marker.open('x') as f:
                    f.write(str(pi.pid))
                wrote=True
                watch(True)
                if K.ResumeThread(H(pi.t))==0xffffffff:
                    raise C.WinError(C.get_last_error())
                while True:
                    watch()
                    if clock()>=report_at:
                        print('elapsed',round(clock()-started),'seconds, completed',len(list(out.glob('*/metrics.json'))),flush=True)
                        report_at=clock()+60
                    code=K.WaitForSingleObject(H(pi.p),120)
                    if code==0:
                        break
                    if code!=258:
                        raise RuntimeError('Could not monitor test worker')
                status=W.DWORD()
                ok(K.GetExitCodeProcess(H(pi.p),C.byref(status)))
                result=status.value
                state['outcome']='finished' if result==0 else 'inspect worker output'
        except BaseException as e:
            state['outcome']='STOP '+str(e)[:160]
            result=3
        finally:
            if assigned:
                K.TerminateJobObject(job,90)
            elif pi.p:
                K.TerminateProcess(H(pi.p),91)
            if job:
                K.CloseHandle(job)
            if pi.p:
                K.WaitForSingleObject(H(pi.p),2500)
                K.CloseHandle(H(pi.p))
            if pi.t:
                K.CloseHandle(H(pi.t))
            if desktop:
                U.CloseDesktop(desktop)
            if driver:
                driver.close()
            if wrote:
                marker.unlink(missing_ok=True)
            after=snapshot()
            state.update(after=after,unchanged=(before==after),elapsed_s=round(clock()-started,3))
            if before!=after:
                result=4
                state['outcome']='STOP user data metadata changed'
            (record/'guard.json').write_text(json.dumps(state,indent=2),encoding='utf8')
            print(json.dumps(state,ensure_ascii=True),flush=True)
        return result
