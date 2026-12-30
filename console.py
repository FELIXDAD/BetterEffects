"""Hosted Windows only. Exercise a fresh project via real keyboard and mouse."""
from pathlib import Path
import sys,os,ctypes as C,time
assert os.environ.get('RUNNER_ENVIRONMENT')=='github-hosted'
sys.path.insert(0,str(Path('tools/windows').absolute()))
from bae_window import Bae,U,W,click,press,CTRL,ESC,until
from press_keys import Panels
from guard import snapshot
out=Path('results/console' if len(sys.argv)>3 else 'results/reopen').absolute()
out.mkdir(parents=True)
exe=str(Path(sys.argv[1]).absolute())
b=Bae(exe,str(out),{'startup_repair.enable_home_screen':False,'appearance.language':'zh-CN',
    'previews.cache_frames_when_idle':False,'previews.quick_search_by_bae':True})
window=b.window
U.FindWindowW.argtypes=[W.LPCWSTR,W.LPCWSTR]
U.FindWindowW.restype=W.HWND
def owned():
    p=W.DWORD()
    U.GetWindowThreadProcessId(window,C.byref(p))
    assert p.value==b.process.pid and U.GetForegroundWindow()==window
def shot(tag):
    r=W.RECT()
    U.GetWindowRect(window,C.byref(r))
    snapshot(window,out/(tag+'.bmp'),r.right-r.left,r.bottom-r.top)
def names():
    return [e[0] for e in panel.read()]
def opened():
    return next((e for e in panel.read() if e[0]=='截图到图库'),None)
def menu():
    h=U.FindWindowW('#32768',None)
    p=W.DWORD()
    if h: U.GetWindowThreadProcessId(h,C.byref(p))
    return h and p.value==b.process.pid
def move_to():
    owned()
    x,y=b.at((.52,.62))
    U.SetCursorPos(int(x),int(y))
    time.sleep(.5)
def open_console():
    if not opened():
        move_to()
        press(CTRL,0x20)
    camera=until(opened,25,None)
    if not camera:
        shot('missing')
        print(names()[-40:])
        raise RuntimeError('no search controls')
    _,x,y,x2,y2=camera
    center=((x+x2)/2,(y+y2)/2)
    print('camera',camera,'controls',[r for r in panel.read() if abs((r[2]+r[4])/2-center[1])<16],flush=True)
    return center
def close_console():
    if opened():
        owned()
        press(ESC)
    if not until(lambda:not opened(),20,None):raise RuntimeError('failed closing')
def frames():
    return len(list((Path(b.home)/'state/frames').rglob('*.png')))
def hit(x,y,dx):
    owned()
    click(x+dx*b.scale(),y)
    time.sleep(1.0)
def run():
    global panel
    until(b.endpoint,60,'endpoint')
    b.prepared(180)
    b.front()
    owned()
    print(b.tool('script_run',source="""if(app.project.numItems!==0) throw 'not empty';
var c=app.project.items.addComp('Test',640,360,1,3,30);
var l=c.layers.addSolid([.3,.4,.8],'Solid',640,360,1);c.openInViewer();l.selected=true;'ready'""")[:220])
    time.sleep(3)
    panel=Panels(window)
    checks=[]
    for i in range(int(sys.argv[2])):
        tag=str(i)
        x,y=open_console()
        shot(tag+'-start')
        hit(x,y,172)
        owned()
        click(x,y-100*b.scale())
        if not until(lambda:not opened(),20,None):raise RuntimeError('outside click failed to close')
        time.sleep(1)
        x,y=open_console()
        shot(tag+'-reopened')
        hit(x,y,172)
        shot(tag+'-reopened-mark')
        hit(x,y,-65)
        owned()
        press(ord('G'))
        time.sleep(1)
        shot(tag+'-search')
        print('after search', names()[-16:], flush=True)
        checks.append(('field',bool(opened()) and any(v=='CC Glass' for v in names())))
        owned()
        press(8)
        time.sleep(.6)
        for action,offset in [('camera',0),('save',89),('settings',129),('gallery',44)]:
            if not opened():x,y=open_console()
            hit(x,y,172)
            shot(tag+'-'+action+'-mark')
            checks.append(('mark',bool(opened())))
            count=frames()
            hit(x,y,offset)
            if action=='save':
                ok=bool(until(menu,5,None))
                if ok:
                    owned()
                    press(ESC)
                    time.sleep(.8)
            elif action=='camera':
                ok=bool(until(lambda:frames()>count,25,None))
            elif action=='settings':
                ok=bool(until(lambda: any(n.startswith(('数字键 1','重置设置')) for n in names()),8,None))
            else:
                ok=bool(until(lambda:any('Test_20' in n or n=='列表换到另一边' for n in names()),20,None))
            shot(tag+'-'+action)
            print('CHECK',i,action,ok,'frames',frames(),'visible',bool(opened()),'names',names()[-16:],flush=True)
            checks.append((action,ok))
            if action in ('settings','gallery') and not opened():
                owned()
                press(ESC)
                time.sleep(1.0)
        close_console()
        shot(tag+'-closed')
    print('RESULT',checks,flush=True)
    if len(sys.argv)>3: assert all(ok for _,ok in checks)
try:run()
finally:
    if b.process.poll() is None:b.process.kill()
    b.process.wait(timeout=10)
