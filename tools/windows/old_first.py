"""Measure both wall time and the inactive native UI message loop, without rebuilding the app."""
import os, sys, time, threading, json, ctypes as C
from ctypes import wintypes as W
from pathlib import Path
from seal_ui import Desktop, wait
from bae_window import U
from time import perf_counter as clock
U.SendMessageTimeoutW.argtypes = [W.HWND,W.UINT,W.WPARAM,W.LPARAM,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
U.SendMessageTimeoutW.restype = C.c_ssize_t
exe, path, local = map(Path,sys.argv[1:])
ui=Desktop(exe,Path('out').resolve())
done=threading.Event()
samples=[]
def watch():
    value=C.c_size_t()
    while not done.is_set():
        begin=clock()
        ok=U.SendMessageTimeoutW(ui.app.window,0,0,0,1,120000,C.byref(value))
        samples.append((begin,clock()-begin,ok))
        time.sleep(.005)
def summary(label,start,end):
    values=[(t-start,dt,ok) for t,dt,ok in samples if start<=t<end]
    assert values
    pos,longest,ok=max(values,key=lambda v:v[1])
    print(label,'samples',len(values),'max_ms',round(longest*1000,3),'at_s',round(pos,3),'timeouts',sum(not r for _,_,r in values))
    assert all(r for _,_,r in values)
try:
    ui.open()
    probe=threading.Thread(target=watch,daemon=True)
    probe.start()
    start=clock()
    ui.key('Ctrl+O')
    ui.choose(path)
    for _ in range(120):
        try:
            if ui.js('app.project.file ? String(app.project.file.name) : "";')=='Film.bae':
                break
        except (OSError,ValueError,AssertionError):
            pass
        time.sleep(.75)
    else:
        raise RuntimeError('not opened')
    print('open_seconds_including_picker',clock()-start)
    wait(lambda:any(local.rglob('*.presence')),'shared session',180)
    time.sleep(35)
    idle=clock()
    time.sleep(5)
    begin=clock()
    answer=json.loads(ui.app.tool('prim_create',path='/Log',prim_type='Effect'))
    print('first_command_ms',(clock()-begin)*1000)
    assert answer['output']['path']=='/Log'
    time.sleep(15)
    done.set()
    probe.join(125)
    summary('idle',idle,begin)
    summary('first',begin,clock())
    logs=[p.stat().st_size for p in local.rglob('*.log')]
    print('shared_logs_bytes',logs)
    assert any(logs)
finally:
    done.set()
    ui.stop()
