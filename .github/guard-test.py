"""Synthetic tests for the Windows guard. No installed product or GPU required."""
import ctypes as C
import ctypes.wintypes as W
from pathlib import Path
import tempfile
import datetime
import os, sys, json, time, subprocess, types, shutil, threading
sys.path.insert(0,str(Path(__file__).resolve().parent))
import native018 as n
if 'PERF_HIDDEN_NAME' in os.environ:
    n.require_hidden()
    assert n.desktop_name(n.H(n.U.GetThreadDesktop(n.K.GetCurrentThreadId()))) != 'Default'
    p=subprocess.run([sys.executable,'-I','-c',
        'import sys;sys.path.insert(0,".");import native018 as n;print(n.desktop_name(n.H(n.U.GetThreadDesktop(n.K.GetCurrentThreadId()))))'],
        capture_output=True,text=True,timeout=4)
    if p.stdout.strip()!=os.environ['PERF_HIDDEN_NAME']:
        raise RuntimeError('Desktop was not inherited by a child process '+p.stderr)
    Path('private.ok').write_text('yes')
    if Path('hold').exists():
        time.sleep(20)
    sys.exit(0)

assert C.sizeof(n.ProcessEntry)==568
assert C.sizeof(n.Startup)==104
assert n.available_commit()>0
n.last_input()
n.apps(None)
class SimulatedCard(n.Driver):
    def __init__(self):
        self.label='5090 simulated'
        self.event=n.H(n.ok(n.K.CreateEventW(None,False,False,None)))
        query=("*[System[(Provider[@Name='nvlddmkm'] or Provider[@Name='Display'] or "
               "Provider[@Name='Microsoft-Windows-DxgKrnl']) and "
               "(Level=1 or Level=2 or Level=3 or EventID=4101)]]")
        self.sub=n.H(n.ok(n.EV.EvtSubscribe(None,self.event,'System',query,None,None,None,1)))
        self.card=n.H(1)
        self.nv=self
    def nvmlDeviceGetMemoryInfo(self,card,data):
        n.C.cast(data,n.C.POINTER(n.C.c_ulonglong))[2]=1024**3
        return 0
    def check(self,v): assert not v
    def nvmlShutdown(self): pass

n.Driver=SimulatedCard
n.available_commit=lambda:40*n.GIB
n.last_input=lambda:0
class TestTime(datetime.datetime):
    @classmethod
    def now(cls,tz=None):
        return cls(2027,1,2,0,45,tzinfo=tz)
n.datetime.datetime=TestTime
for case in ['finish','stop','commit','vram','activity','end']:
    root=n.ROOT=Path(tempfile.mkdtemp()).resolve()
    for f in [Path(__file__),Path(n.__file__)]:
        shutil.copyfile(f,root/f.name)
    os.chdir(root)
    os.environ.update(APPDATA=str(root/'profile1'),LOCALAPPDATA=str(root/'profile2'))
    args=types.SimpleNamespace(old=root/'a'/'bae.exe',new=root/'b'/'bae.exe',out=root/'measurements',plugin=[])
    if case!='finish':
        (root/'hold').touch()
    def trigger(base,case):
        for _ in range(120):
            if (base/'private.ok').exists():
                break
            time.sleep(.05)
        if case=='stop':
            (base/'STOP').touch()
        if case=='commit':
            n.available_commit=lambda:29*n.GIB
        if case=='vram':
            n.MAX_GPU=1024
        if case=='activity':
            n.last_input=lambda:1
        if case=='end':
            (base/'measurements/gui.live').write_text(str(n.clock()-850))
    n.available_commit=lambda:40*n.GIB
    n.MAX_GPU=6_000_000_000
    n.last_input=lambda:0
    if case!='finish':
        watcher=threading.Thread(target=trigger,args=(root,case),daemon=True)
        watcher.start()
    start=n.clock()
    code=n.supervise(args,root/Path(__file__).name,start)
    saved=json.loads(next(args.out.glob('guard-*/guard.json')).read_text())
    print(case,code,saved['outcome'])
    if not (root/'private.ok').exists():
        print(next(args.out.glob('guard-*/worker.log')).read_text())
        raise RuntimeError('The hidden worker did not reach the test point')
    assert saved['unchanged'] and saved['gpu_peak']==1024**3 and n.clock()-start<15
    assert code==(0 if case=='finish' else 3)
    if case!='finish':
        watcher.join()
