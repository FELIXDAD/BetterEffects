import os, sys, time, subprocess, ctypes
from pathlib import Path
from bae_window import Bae, until, write, U
from press_keys import press
from shape_cases import cases, base, exe, sha
out=base/'gui'
out.mkdir(exist_ok=True)
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_LANG='zh-CN')
b=Bae(exe,str(out),{'startup_repair.enable_home_screen':False,'previews.cache_frames_when_idle':False})
errors=[]
baseline='--baseline' in sys.argv
def opened(k):
    title=ctypes.create_unicode_buffer(1024)
    U.GetWindowTextW(b.window,title,len(title))
    if k.lower()+'.bae' in title.value.lower():return True
    if not b.comps() or not b.layers():return False
    report=b.tool('script_run',source='app.project.file.fsName;')
    return k.lower()+'.bae' in report.lower()

def wait(test, seconds):
    end=time.time()+seconds
    while time.time()<end:
        if test():return True
        time.sleep(0.25)
    return False
def choose(keys,path,label,allow=False):
    b.front()
    press(keys)
    assert wait(b.dialog,25), 'No dialog for '+keys
    time.sleep(1.0)
    press('Ctrl+A')
    write(str(path))
    time.sleep(.25)
    if label in ('rectangle','low1','same','readonly','special'):b.shot(label+'_dialog')
    press('Enter')
    time.sleep(1)
    if label=='same' and b.dialog():
        press('Left Enter')
    if allow:return
    assert wait(lambda:not b.dialog(),14), 'Dialog still open'
def save(k,dst):
    choose('Ctrl+Shift+S',dst,k)
    if not wait(lambda:dst.exists() and dst.stat().st_size>0,15):
        b.shot(k+'_failed')
        raise RuntimeError('No AEP file')
    time.sleep(.65)
    if k in ('rectangle','low1','many','onepoint','standard14','special'):b.shot(k+'_saved')
    assert dst.read_bytes()[:4]==b'RIFX'
    print('RESULT OK',k,dst.stat().st_size,flush=True)
def source(k):
    src=base/(k+'.bae')
    snap={p:sha(p) for p in [src,*src.rglob('*')] if p.is_file()}
    choose('Ctrl+O',src if src.is_file() else src/'project.json','open_'+k)
    assert wait(lambda:opened(k),45),'open failed'
    time.sleep(1)
    if baseline:
        dst=out/(k+'.aep')
        choose('Ctrl+Shift+S',dst,k,True)
        time.sleep(6)
        b.shot('old_result')
        print('Old Save As blocked',not dst.exists(),flush=True)
        assert not dst.exists()
    else:
        save(k,out/(k+'.aep'))
    assert all(sha(p)==v for p,v in snap.items()), 'source changed'
try:
    assert until(b.endpoint,90,'MCP')
    b.prepared(100)
    b.front()
    for k in (['low1'] if baseline else ['low1','low2','low3','low4','low5',*cases]):
        try:
            source(k)
        except Exception as e:
            errors.append(k)
            print('RESULT BAD',k,e,flush=True)
            b.shot(k+'_error')
            press('Esc Esc')
            time.sleep(.7)
            if len(errors)>=3:break
    if not errors and not baseline:
        old=out/'Zigzag.aep'
        initial=sha(old)
        save('special',out/"空 白 #&'() %.aep")
        assert sha(old)==initial
        old=out/"空 白 #&'() %.aep"
        before=old.stat().st_mtime_ns
        b.tool('script_run',source='for(var i=1;i<=app.project.numItems;i++) if (app.project.item(i) instanceof CompItem) app.project.item(i).layer(1).name="Changed";')
        choose('Ctrl+Shift+S',old,'same',True)
        time.sleep(3)
        b.shot('same_result')
        print('same',old.stat().st_mtime_ns!=before,old.stat().st_size,flush=True)
        assert old.read_bytes()[:4]==b'RIFX' and old.stat().st_mtime_ns!=before
        press('Esc Esc')
        old_hash=sha(old)
        deny=out/'readonly'
        deny.mkdir()
        me=os.environ['USERNAME']
        subprocess.run(['icacls',str(deny),'/deny',me+':(WD,AD)'],check=True)
        try:
            dest=deny/'cannot.aep'
            cli=subprocess.run([exe,'export-aep',str(old),'--out',str(dest)],capture_output=True,encoding='utf-8',errors='replace',env={**os.environ,'BAE_HOME':str(base/'cli-home')})
            print('readonly CLI',cli.returncode,cli.stderr[-320:],flush=True)
            assert cli.returncode!=0 and not dest.exists()
            choose('Ctrl+Shift+S',dest,'readonly',True)
            time.sleep(4)
            b.shot('readonly_result')
            print('readonly',not dest.exists(),old_hash==sha(old),flush=True)
            assert not dest.exists() and old_hash==sha(old)
        finally:subprocess.run(['icacls',str(deny),'/remove:d',me],check=True)
finally:
    b.process.terminate()
    b.process.wait(timeout=20)
    b.log.close()
assert not errors,errors
