"""A self-made effect advertising an on-demand Window command, in a real BAE window."""
import os, shutil, sys, time
from pathlib import Path
from PIL import Image
root=Path.cwd()
sys.path.insert(0,str(root/'tools/windows'))
from bae_window import K, U, W, click, press, start, until
from plugin_menus import Mouse, COMMAND, SETTINGS, in_the_menus, windows_called, said_in
from plugin_windows import Names
out=root/'results'/'own-menu'
plugins=out/'plug-ins'
plugins.mkdir(parents=True)
plugin=plugins/'menus.aex'
shutil.copyfile(root/'target/debug/examples/stays.dll',plugin)
def text(s):
    data=bytes([len(s)])+s.encode()
    return data+bytes(-len(data)%4)
parts=[(b'kind',b'TKFe'),(b'name',text('Menu Effect')),(b'catg',text('Test')),
       (b'8664',b'EffectMain\0\0'),(b'eVER',(1<<19).to_bytes(4,'little')),(b'eMNA',text('Test Effect Menu'))]
resource=b'\1\0'+bytes(4)+len(parts).to_bytes(4,'little')
for key,data in parts:
    resource+=b'MIB8'+key[::-1]+bytes(4)+len(data).to_bytes(4,'little')+data
update=K.BeginUpdateResourceW(str(plugin),False)
assert update and K.UpdateResourceW(update,'PIPL',16000,1033,resource,len(resource))
assert K.EndUpdateResourceW(update,False)
kit=root/'measured'/'stack'
picture=out/'input.png'
Image.new('RGB',(100,80),(30,70,210)).save(picture)
log=out/'menu.log'
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(plugins),BAE_TEST_STAYS=str(log),
                   BAE_TEST_STAYS_COMMAND='1',BAE_AEX_RUNNER=str(kit/'bae-aex-runner.exe'))
bae=start(kit/'bae.exe',str(out),SETTINGS)
try:
    new=Names(bae.window).find('New project') or Names(bae.window).find('新建项目')
    if new: click(*new[1]); time.sleep(2)
    assert not in_the_menus(bae.window)
    reply=bae.tool('script_run',source="""var c = app.project.items.addComp("Own", 640, 360, 1, 2, 30);
var l = c.layers.addSolid([0.3,0.2,0.7],"A",640,360,1);
l.property("ADBE Effect Parade").addProperty("Test Effect Menu");
c.openInViewer(); "effect added";""")
    print(reply[:260],flush=True)
    assert 'effect added' in reply
    assert until(lambda: in_the_menus(bae.window),75,None)==('Window',False,True)
    assert not windows_called('BaeTestStays')
    mouse=Mouse(bae,str(picture))
    bae.shot('effect')
    import psutil
    time.sleep(2)
    before_threads={t.id for t in psutil.Process(bae.process.pid).threads()}
    print('parent threads before first menu command',len(before_threads),flush=True)
    seen=None
    for attempt in (1,2):
        bae.front()
        mouse.menu('Window',COMMAND)
        until(lambda:said_in(log).count('command')==attempt,45,'effect command')
        found=until(lambda:windows_called('BaeTestStays'),30,'own window')
        assert len(found)==1 and (seen is None or found[0]==seen)
        seen=found[0]
        until(lambda:U.GetForegroundWindow()==seen,10,'window in front')
        bae.shot('attempt-'+str(attempt))
        print(attempt,said_in(log),flush=True)
    # This runs inside the existing Windows menu test, after both menu clicks.
    import ctypes as C
    import psutil
    K.OpenThread.argtypes=[W.DWORD,W.BOOL,W.DWORD]
    K.OpenThread.restype=W.HANDLE
    K.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD]
    K.OpenProcess.restype=W.HANDLE
    K.GetThreadDescription.argtypes=[W.HANDLE,C.POINTER(W.LPWSTR)]
    K.GetThreadDescription.restype=C.c_long
    K.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD]
    K.WaitForSingleObject.restype=W.DWORD
    K.CloseHandle.argtypes=[W.HANDLE]
    K.LocalFree.argtypes=[C.c_void_p]
    U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
    U.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
    pid=W.DWORD()
    assert U.GetWindowThreadProcessId(seen,C.byref(pid))
    proc=K.OpenProcess(0x100000,False,pid.value)
    assert proc
    watched={}
    try:
        for t in psutil.Process(bae.process.pid).threads():
            if t.id in before_threads:continue
            handle=K.OpenThread(0x100000|0x0800|0x40,False,t.id)
            if not handle: continue
            description=W.LPWSTR()
            try:
                code=K.GetThreadDescription(handle,C.byref(description))
                name=description.value or ""
                print('recorded',code,repr(name),t.id,'menu process',pid.value,flush=True)
                watched[(name,t.id)]=handle
                handle=None
            finally:
                if description: K.LocalFree(C.cast(description,C.c_void_p))
                if handle: K.CloseHandle(handle)
        assert len(watched)>=2,watched
        named={k for k in watched if k[0].startswith('bae-aex-stays')}
        print('named threads',named,'total new',len(watched),flush=True)
        gone=bae.tool('script_run',source='var comp=app.project.activeItem; comp.layer("A").remove(); "count="+comp.numLayers;')
        print(gone[:260],flush=True)
        assert "count=0" in gone
        time.sleep(37)
        assert U.IsWindowVisible(seen) and K.WaitForSingleObject(proc,0)==258
        still={k for k,h in watched.items() if K.WaitForSingleObject(h,0)==258}
        print('threads and process still active with open window',still,flush=True)
        assert len(still)>=2 and named<=still
        start_close=time.monotonic()
        assert U.PostMessageW(seen,0x102,13,0)
        until(lambda:'closed' in said_in(log),10,'closed by Return')
        assert K.WaitForSingleObject(proc,54000)==0, 'resident process did not exit'
        passed=time.monotonic()-start_close
        assert passed>=29,passed
        print('process exited',pid.value,round(passed,2),'seconds after close',flush=True)
        time.sleep(3)
        left=set()
        for name in still:
            if K.WaitForSingleObject(watched[name],0)==0:
                print('thread exited',name,flush=True)
            else:left.add(name)
        print('remaining',left,flush=True)
        assert not left or (len(named)==2 and not (left & named)),left
        again=bae.tool('script_run',source='"still active "+app.project.activeItem.numLayers;')
        assert "still active 0" in again,again
        print('BAE still answering',flush=True)
    finally:
        for handle in watched.values():K.CloseHandle(handle)
        K.CloseHandle(proc)

    assert bae.process.poll() is None
finally:
    print('effect commands',said_in(log))
    print([s[-190:] for s in Path(bae.log.name).read_text(encoding="utf-8",errors="replace").splitlines() if 'menu process' in s or 'unused for' in s or 'Test Effect Menu' in s][-18:])
    if bae.process.poll() is None: bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
