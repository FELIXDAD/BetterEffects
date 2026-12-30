import ctypes as C, ctypes.wintypes as W, datetime as dt, os, re, subprocess as sp, sys, time, threading
from pathlib import Path
import msvcrt

root=Path(__file__).resolve().parent
os.chdir(root)
ci=sys.argv[1].startswith('exercise') and os.environ.get('GITHUB_ACTIONS')=='true'
task=sys.argv[1].removeprefix('exercise-') if ci else sys.argv[1]
turn=root/'turn.txt' if ci else Path(os.environ['CHECK_TURN'])
if ci: turn.write_bytes(b'free\r\n')
marker=('small-check '+task+' '+str(os.getpid())+'\r\n').encode()
stop=threading.Event()
M=2**20
D=W.DWORD
S=C.c_size_t
H=W.HANDLE
ref=C.byref
k=C.WinDLL('kernel32',use_last_error=True)
k.CreateJobObjectW.restype=H
k.CreateFileW.restype=H
k.CreateFileW.argtypes=[W.LPCWSTR,D,D,H,D,D,H]
no=sp.CREATE_NO_WINDOW
class Perf(C.Structure):
    _fields_=[('size',D)]+[(s,S) for s in 'used limit peak ram free cache kernel paged nonpaged page'.split()]+[(s,D) for s in 'handles procs threads'.split()]
def available():
    p=Perf()
    if not C.windll.psapi.GetPerformanceInfo(ref(p),C.sizeof(p)): raise OSError('commit counter')
    return (p.limit-p.used)*p.page/M
class Limits(C.Structure):
    _fields_=[('user',C.c_int64),('job',C.c_int64),('flags',D),('small',S),('large',S),('active',D),('mask',S),('priority',D),('sched',D),('io',C.c_uint64*6),('single',S),('cap',S),('one_peak',S),('peak',S)]
job=H(k.CreateJobObjectW(None,None))
cap=Limits()
cap.flags=0x2000|0x200
cap.cap=4000*M
if not job.value or not k.SetInformationJobObject(job,9,ref(cap),C.sizeof(cap)): raise C.WinError(C.get_last_error())
def measure_job():
    info=Limits()
    items=(S*130)()
    if not k.QueryInformationJobObject(job,9,ref(info),C.sizeof(info),None): raise C.WinError(C.get_last_error())
    if not k.QueryInformationJobObject(job,3,ref(items),C.sizeof(items),None): raise C.WinError(C.get_last_error())
    return info.peak/M, set(items[1:1+(items[0]>>32)])
pdh=C.WinDLL('pdh')
class Value(C.Structure): _fields_=[('status',D),('pad',D),('number',C.c_longlong)]
class Item(C.Structure): _fields_=[('name',W.LPWSTR),('value',Value)]
class Counter:
    def __init__(self):
        self.q,self.c=H(),H()
        if pdh.PdhOpenQueryW(None,0,ref(self.q)) or pdh.PdhAddEnglishCounterW(self.q,r'\GPU Process Memory(*)\Dedicated Usage',0,ref(self.c)): raise OSError('cannot open dedicated GPU memory counter')
    def mem(self,pids):
        if pdh.PdhCollectQueryData(self.q): raise OSError('PDH sample')
        for _ in range(3):
            size,n=D(),D()
            pdh.PdhGetFormattedCounterArrayW(self.c,0x400,ref(size),ref(n),None)
            if not size.value: continue
            b=C.create_string_buffer(size.value)
            if pdh.PdhGetFormattedCounterArrayW(self.c,0x400,ref(size),ref(n),b): continue
            a=C.cast(b,C.POINTER(Item)); total=0
            for i in range(n.value):
                match=re.match(r'pid_(\d+)_',a[i].name)
                if match and int(match[1]) in pids and a[i].value.status<=1: total+=a[i].value.number
            return total/M
        raise OSError('GPU usage not readable')
def command(*args):
    p=sp.run(args,creationflags=no,capture_output=True,timeout=2)
    if p.returncode: raise OSError(args[0]+' unavailable')
    return p.stdout.strip()
def card():
    if ci: return (0,0,0,0)
    return tuple(map(int,command('nvidia-smi','--query-gpu=memory.used,memory.total,utilization.gpu,utilization.encoder','--format=csv,noheader,nounits').decode().split(',')))
def driver():
    since=dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%S.000Z') if ci else os.environ['CHECK_START']
    q="*[System[TimeCreated[@SystemTime>='"+since+"'] and ((Provider[@Name='nvlddmkm' or @Name='Display' or @Name='Microsoft-Windows-DxgKrnl'] and (Level=1 or Level=2 or Level=3)) or (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001))]]"
    if command('wevtutil','qe','System','/q:'+q,'/c:1','/rd:true','/f:xml'): raise RuntimeError('DRIVER EVENT - stop all checks')
def edit(add):
    h=k.CreateFileW(str(turn),0xc0000000,0,None,3,0,None)
    if h==H(-1).value: raise C.WinError(C.get_last_error())
    with os.fdopen(msvcrt.open_osfhandle(h,os.O_BINARY|os.O_RDWR),'r+b') as f:
        data=f.read()
        if add:
            if data.startswith((b'\xff\xfe',b'\xfe\xff')): raise ValueError('unsupported turn encoding')
            text=data.decode('utf-8-sig').strip()
            if re.search(r'暂停|停下|先停|勿用|禁止|别跑|请停|stop|small-check',text,re.I): raise RuntimeError('turn on hold')
            global entry
            entry=(b'\r\n' if data and not data.endswith(b'\n') else b'')+marker
            f.write(entry)
            return data+entry
        if data.endswith(entry):
            f.truncate(len(data)-len(entry))
        elif marker in data.splitlines(keepends=True):
            loc=data.index(marker)
            f.seek(loc); f.write(data[loc+len(marker):]); f.truncate()
        elif marker.strip() in data: raise RuntimeError('turn line edited externally')
def show(label):
    used,total,busy,enc=card()
    av=available()
    print(f'{label} commit_free_MiB={av:.1f} vram_used_MiB={used}/{total} gpu_pct={busy} enc_pct={enc}',flush=True)
    return av,used,total,busy
peak_gpu=0
low=float('inf')
fault=[]
def watch():
    global peak_gpu,low
    last=0
    try:
        while not stop.is_set():
            now=time.monotonic()
            av=available()
            low=min(low,av)
            peak,pids=measure_job()
            used=counter.mem(pids) if not ci else 0
            peak_gpu=max(peak_gpu,used)
            if av<5120 or peak>3900 or used>4500: raise RuntimeError('resource threshold')
            if now-begin>(195 if ci else 105) or (root/'STOP').exists() or turn.read_bytes()!=expected: raise RuntimeError('timeout or request to stop')
            if not ci and time.time()>=float(os.environ['CHECK_END']): raise RuntimeError('window ended')
            if now-last>=0.35:
                last=now
                driver()
                card_used,_,util,enc=card()
                print(f't={now-begin:.2f} pids={sorted(pids)} own_vram_MiB={used:.1f} commit_free_MiB={av:.0f} job_peak_MiB={peak:.1f} gpu_pct={util} enc_pct={enc}',flush=True)
                if card_used-base>4500: raise RuntimeError('card delta')
            stop.wait(0.08)
    except BaseException as e:
        fault.append(str(e)); k.TerminateJobObject(job,97); stop.set()
def run():
    global begin,counter,base,expected
    driver()
    av,base,total,busy=show('before')
    if not ci and (av<=10240 or total-base<6144 or busy>=50): raise RuntimeError('preflight headroom or GPU busy')
    if not ci:
        counter=Counter(); counter.mem(set())
    begin=time.monotonic()
    expected=edit(True)
    try:
        env=dict(os.environ,HOME=str(root/'home'),BAE_HOME=str(root/'home'),TEMP=str(root),TMP=str(root),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(root/'empty'),BAE_PLUGIN_PATH=str(root/'empty'),PHOTO_DIR=str(root),PYTHONDONTWRITEBYTECODE='1')
        for folder in ('home','empty'): (root/folder).mkdir(exist_ok=True)
        if not ci and available()<=10240: raise RuntimeError('commit changed')
        with sp.Popen([sys.executable,'-B','child.py',task],env=env,stdin=sp.PIPE,creationflags=no) as p:
            try:
                if not k.AssignProcessToJobObject(job,H(int(p._handle))): raise C.WinError(C.get_last_error())
                if p.pid not in measure_job()[1]: raise RuntimeError('job assignment')
                thread=threading.Thread(target=watch,daemon=True); thread.start()
                p.stdin.write(b'1'); p.stdin.close()
                code=p.wait(timeout=210 if ci else 115)
            finally:
                if p.poll() is None: p.kill()
                stop.set()
                if 'thread' in locals(): thread.join(6)
                k.TerminateJobObject(job,98)
        peak,_=measure_job()
        print(f'exit={code} job_peak_MiB={peak:.2f} sampled_peak_vram_MiB={peak_gpu:.1f} min_commit_MiB={low:.1f} faults={fault}')
        if fault: raise RuntimeError(fault)
        return code
    finally:
        k.CloseHandle(job)
        edit(False)
        time.sleep(1)
        show('after')
        driver()
        print('driver_events=0 turn_released=True',flush=True)
sys.exit(run())
