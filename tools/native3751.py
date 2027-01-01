from pathlib import Path
import os, sys, time, subprocess as sp, json, traceback
exe,project,root,v=sys.argv[1:]
root=Path(root)
root.mkdir(exist_ok=True)
windows=sys.platform.startswith('win')
home=root/'home'
home.mkdir(exist_ok=True)
os.environ['BAE_HOME']=str(home)
if windows:
    sys.path.insert(0,str(Path.cwd()/'tools/windows'))
    from bae_window import Bae,U,press
else:
    def xd(*args):
        return sp.run(['xdotool',*map(str,args)],capture_output=True,text=True).stdout.strip()

def spawn(name,stall=False):
    folder=root/name
    folder.mkdir(exist_ok=True)
    env=os.environ.copy()
    if stall:env['BAE_DEBUG_STAND_STILL']='workspace and preview workers'
    begin=time.monotonic()
    log=open(folder/'bae.txt','wb')
    p=sp.Popen([exe,'--log','info',project],stdout=log,stderr=log,env=env)
    if windows:
        bae=Bae.__new__(Bae)
        bae.log=log
        bae.shots=0
        bae.out=str(folder)
        bae.process=p
        bae.home=str(home)
    else: bae=None
    def ready():
        for f in home.rglob('mcp-endpoint.json'):
            try:
                if json.loads(f.read_text(encoding='utf-8'))['pid']==p.pid:return True
            except Exception:pass
        return False
    while time.monotonic()-begin<115:
        assert p.poll() is None, (p.pid,p.poll(),name)
        if windows:
            window=bae.find()
        else:
            ids=xd('search','--onlyvisible','--pid',p.pid).split()
            window=next((x for x in ids if 'WIDTH=' in (g:=xd('getwindowgeometry','--shell',x)) and int(g.split('WIDTH=')[1].split()[0])>500),None)
        if window and ready():
            print(name,'window_ms',round((time.monotonic()-begin)*1000),p.pid,flush=True)
            if windows:
                bae.window=window
                bae.front()
            else:
                xd('windowactivate','--sync',window)
            time.sleep(4)
            if windows:bae.shot('ready')
            else:
                from PIL import ImageGrab
                ImageGrab.grab().save(folder/'ready.png')
            return p,window,log
        time.sleep(.04)
    p.kill()
    raise Exception('no visible GUI or endpoint')

def close(run,label):
    p,window,log=run
    assert p.poll() is None
    t=time.monotonic()
    if windows:
        assert U.PostMessageW(window,0x10,0,0)
    else:
        xd('key','alt+F4')
    return t

def ended(run,t,label):
    p,window,log=run
    try:
        rc=p.wait(timeout=26)
    except sp.TimeoutExpired:
        p.kill()
        raise
    secs=time.monotonic()-t
    log.close()
    print(label,'quit_ms',round(secs*1000),'rc',rc,flush=True)
    return secs,rc

a=spawn('first')
b=sp.run([exe,'--log','info'],capture_output=True,timeout=20)
print('forward_rc',b.returncode,flush=True)
assert b.returncode==0
time.sleep(1)
secs,rc=ended(a,close(a,'first'),'first')
b=spawn('reopen')
ended(b,close(b,'reopen'),'reopen')
if v=='after':
    assert secs<3 and rc==0
    if Path(project).stem!='small': sys.exit(0)
    a=spawn('stalled',True)
    t=close(a,'stall')
    time.sleep(.45)
    # Start while the first owner has stopped accepting paths but still holds its lock.
    log=open(root/'concurrent.txt','wb')
    p=sp.Popen([exe,'--log','info',project],stdout=log,stderr=log)
    secs,rc=ended(a,t,'stall')
    assert secs<3 and 'quitting stands still at workspace and preview workers' in (root/'stalled'/'bae.txt').read_text(encoding='utf-8',errors='replace')
    while time.monotonic()-t<40:
        assert p.poll() is None
        if windows:
            bae=Bae.__new__(Bae)
            bae.process=p
            window=bae.find()
        else:
            ids=xd('search','--onlyvisible','--pid',p.pid).split()
            window=next(iter(ids),None)
        if window:break
        time.sleep(.04)
    assert window
    print('handoff_ms',round((time.monotonic()-t)*1000),flush=True)
    time.sleep(3)
    if not windows:xd('windowactivate','--sync',window)
    run=p,window,log
    ended(run,close(run,'next'),'next')
