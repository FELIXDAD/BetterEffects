"""Checked foreground controls for a fresh test project. Never capture the desktop."""
import os, sys, json, time, ctypes as C, threading, re, statistics, subprocess, argparse
from pathlib import Path
from types import SimpleNamespace
from guard import K,U,H,W,D,V,Z,ok,api,run,windows,processes,snapshot,getpid,visible,owner
sys.path.insert(0,str(Path('tools/windows').absolute()))
from bae_window import Bae, Key, Input
MARKER=int.from_bytes(os.urandom(4),"little") or 1
front=api(U,'GetForegroundWindow',H)
post=api(U,'PostMessageW',W.BOOL,H,D,W.WPARAM,W.LPARAM)
class Last(C.Structure):
    _fields_=[('size',D),('tick',D)]
def idle():
    data=Last(C.sizeof(Last),0)
    ok(U.GetLastInputInfo(C.byref(data)))
    return ((K.GetTickCount()-data.tick)&0xffffffff)/1000
def pid(h):
    p=D()
    if h: getpid(h,C.byref(p))
    return p.value
def later(root):
    (root/'resume-after.txt').write_text(str(time.time()+600))
class Activity:
    """Only records that input arrived, never the input itself."""
    def __init__(self, base):
        self.base=base
        self.halt=threading.Event()
        self.waiting=None
        self.done=threading.Event()
        self.ready=threading.Event()
        self.thread=threading.Thread(target=self.worker,daemon=True)
        self.thread.start()
        if not self.ready.wait(5): raise RuntimeError('no idle monitor')
    def worker(self):
        func=C.WINFUNCTYPE(C.c_ssize_t,C.c_int,W.WPARAM,W.LPARAM)
        forward=api(U,'CallNextHookEx',C.c_ssize_t,H,C.c_int,W.WPARAM,W.LPARAM)
        def one(keyboard):
            @func
            def activity(code,w,l):
                if code==0 and not (keyboard and D.from_address(l+8).value & 16 and Z.from_address(l+16).value==MARKER):
                    self.halt.set()
                return forward(None,code,w,l)
            return activity
        hooks=[]
        callbacks=[one(True),one(False)]
        try:
            for n,fn in zip((13,14),callbacks):
                hooks.append(ok(api(U,'SetWindowsHookExW',H,C.c_int,func,H,D)(n,fn,api(K,'GetModuleHandleW',H,W.LPCWSTR)(None),0)))
            self.ready.set()
            msg=W.MSG()
            while not self.done.wait(.01):
                while U.PeekMessageW(C.byref(msg),None,0,0,1):
                    U.TranslateMessage(C.byref(msg))
                    U.DispatchMessageW(C.byref(msg))
        finally:
            self.halt.set()
            for h in hooks: api(U,'UnhookWindowsHookEx',W.BOOL,H)(h)
    def check(self):
        if self.halt.is_set():
            later(self.base)
            raise RuntimeError('operator activity; wait ten minutes')
        if self.waiting and time.monotonic()-self.waiting>30: raise RuntimeError('no response from our window for 30 seconds')
        if (self.base/'STOP').exists(): raise RuntimeError('stop requested')
        if os.getenv('GITHUB_ACTIONS')!='true' and time.time()>=1798657500: raise RuntimeError('end of agreed slot')
    def close(self):
        self.done.set()
        self.thread.join(2)
def until(test,timeout,check):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        check()
        result=test()
        if result: return result
        time.sleep(.08)
    raise RuntimeError('timeout waiting for '+test.__name__)
def key_event(vk,release):
    event=Input(1,Key(vk,U.MapVirtualKeyW(vk,0),2 if release else 0,0,MARKER))
    ok(U.SendInput(1,C.byref(event),C.sizeof(event)))
def input_to(main,expected,check,keys,hold=.11):
    held=[]
    try:
        for key in keys:
            check()
            if pid(main)!=expected or front()!=main: raise RuntimeError('not our BAE; no input')
            key_event(key,False)
            held.append(key)
        until_time=time.monotonic()+hold
        while time.monotonic()<until_time:
            check()
            time.sleep(.01)
    finally:
        for key in reversed(held):
            # A modifier already held by us must be released even after operator takeover.
            if pid(main)!=expected or front()!=main:
                print("focus changed, releasing our held keys only",flush=True)
            key_event(key,True)
def children(hwnd):
    names=[]
    from guard import callback,title,kind
    @callback
    def child(h,_):
        buf=C.create_unicode_buffer(256)
        kind(h,buf,256)
        if buf.value in ('Static','Button') and visible(h):
            size=api(U,'SendMessageTimeoutW',W.LPARAM,H,D,W.WPARAM,V,D,D,V)
            if size(h,13,256,buf,2,100,None): names.append(buf.value[:180])
        return 1
    api(U,'EnumChildWindows',W.BOOL,H,callback,W.LPARAM)(hwnd,child,0)
    return ' '.join(names)[:512]
def exercise(pi,job,root,errors,monitor,mode,match,click,ci):
    bae=Bae.__new__(Bae)
    bae.process=SimpleNamespace(pid=pi.pid)
    bae.home=str(root/'home')
    bae.session=None
    bae.n=0
    def check():
        monitor.check()
        if errors: raise RuntimeError(str(errors))
        if pi.pid not in processes(job): raise RuntimeError('BAE exited')
    main=until(bae.find,90,check)
    bae.window=main
    if pid(main)!=pi.pid: raise RuntimeError('window identity')
    until(bae.endpoint,60,check)
    started=time.perf_counter()
    reports=[]
    def record(label):
        check()
        all_windows=windows(None,processes(job))
        print(label,'hwnd,pid,thread,class,title,owner,visible,x,y,w,h',flush=True)
        popup=[]
        for row in all_windows:
            h,p,tid,cls,name,ow,seen,x,y,w,ht=row
            if w<=0 or ht<=0 or cls in ('IME','MSCTFIME UI','tooltips_class32'): continue
            if p==pi.pid and cls=='Winit Thread Event Target' and name=='' and w==16 and ht==16: continue
            print(row,flush=True)
            if not seen: continue
            if p not in processes(job) or pid(h)!=p: raise RuntimeError('stale handle')
            monitor.waiting=time.monotonic()
            snapshot(h,root/f'{label}-{p}-{h}.bmp',w,ht)
            monitor.waiting=None
            if h==main: continue
            body=children(h)
            if body: print('dialog text',body,flush=True)
            bad=r'licen[cs]e|activat|regist|serial|sign.in|log.in|trial|purchase|buy|授权|激活|注册|登录|试用|购买'
            expected={'fixture':r'BAE test editor|BaeTestStays','fx':r'FX ?Console','element':r'(Element (3D )?[-: ]*)?Scene Setup','looks':r'Magic Bullet Looks','flares':r'Optical Flares( Options)?'}
            if re.search(bad,name+' '+body,re.I) or not re.fullmatch(expected.get(mode,r'(?!)'),name,re.I):
                raise RuntimeError('unknown dialog; no input sent')
            popup.append(h)
        return popup
    def script(source):
        owned()
        monitor.waiting=time.monotonic()
        result=bae.tool('script_run',source=source)
        monitor.waiting=None
        if json.loads(result).get('error'): raise RuntimeError(result[:250])
        return result
    def owned():
        check()
        if pid(main)!=pi.pid or front()!=main: raise RuntimeError('BAE lost foreground, stopped')
    def shortcut(*keys):
        input_to(main,pi.pid,check,keys)
    def delay(t):
        stop=time.monotonic()+t
        while time.monotonic()<stop:
            watched()
            time.sleep(.05)
    def prepared():
        return 'warm-up done' in (root/'runner.log').read_text(encoding='utf-8',errors='replace')
    last_shot=[0]
    def watched():
        check()
        if time.monotonic()-last_shot[0]>=1:
            last_shot[0]=time.monotonic()
            record('run-%04d'%int((time.monotonic()-started)*10))
    if ci:
        try:
            until(prepared,100,watched)
        except RuntimeError as err:
            if str(err)!='timeout waiting for prepared': raise
            print('warm-up continuing, testing the ready project endpoint',flush=True)
    else:
        until(prepared,240,watched)
    record('start')
    # Only the main window created in this process may be brought forward.
    check()
    if pid(main)!=pi.pid: raise RuntimeError('stale BAE window')
    api(U,'SetForegroundWindow',W.BOOL,H)(main)
    delay(.3)
    owned()
    if ci and mode=='baseline':
        from PIL import Image
    project=(root/'Test.bae').as_posix()
    made=script("""if(app.project.numItems!==0) throw 'not a fresh project';
var c=app.project.items.addComp('Test',1920,1080,1,5,30);
var l=c.layers.addSolid([0.22,0.5,0.85],'Target',1920,1080,1);
c.openInViewer(); l.selected=true; app.project.save(new File(%s)); 'fresh-project'""" % json.dumps(project))
    print('fresh response',made[:270],flush=True)
    if 'fresh-project' not in made or not (root/'Test.bae').exists(): raise RuntimeError(made[:300])
    delay(1)
    startup=record('fresh')
    if startup and mode!='fx': raise RuntimeError('unexpected startup window')
    if mode in ('fixture','fx'):
        owned()
        shortcut(0x11,0x20)
        delay(1)
        opened=record('shortcut')
        print('visible popup count',len(opened),flush=True)
        if len(opened)!=1 and mode!='fx': raise RuntimeError('expected one popup')
        if front() not in opened: raise RuntimeError('no active known popup, stop')
        h=front()
        check()
        if pid(h) not in processes(job) or h!=front(): raise RuntimeError('popup identity changed')
        ok(post(h,0x10,0,0))
        delay(.7)
        if record('closed'): raise RuntimeError('popup left visible')
        if len(opened)!=1 or startup: raise RuntimeError('duplicate popup or visible at startup')
        print('one popup then none',flush=True)
        return True
    if mode=='baseline' and ci:
        def color_until(tag,red,start):
            deadline=start+25
            prev=0
            idx=0
            while time.perf_counter()<deadline:
                owned()
                label=f'{tag}-{idx:03d}'
                begin=time.perf_counter()-start
                if record(label): raise RuntimeError('unexpected dialog')
                stop=time.perf_counter()-start
                with Image.open(root/f'{label}-{pi.pid}-{main}.bmp') as f:
                    c=f.getpixel((f.width//2, f.height//3))
                print('sample',tag,round(begin,3),round(stop,3),c,round(time.time(),3),flush=True)
                if (red and c[0]>215 and c[2]<30) or (not red and c[2]>175 and c[0]<90):
                    print('latency',tag,round(prev,3),round(stop,3),flush=True)
                    return
                prev=begin
                idx+=1
                time.sleep(.14)
            raise RuntimeError('no target color '+tag)
        color_until('initial',False,time.perf_counter())
        for test in ('B','C','D'):
            owned()
            start=time.perf_counter()
            added=script("""var c=app.project.activeItem;var l=c.layer(1); l.selected=true;
var f=l.property('ADBE Effect Parade').addProperty('ADBE Fill');'added '+f.matchName;""")
            if 'added ' not in added: raise RuntimeError(added[:280])
            print('add command return',test,round(time.perf_counter()-start,3),flush=True)
            color_until('A-for-'+test,True,start)
            if test=='C':
                delay(4)
            if test=='D':
                shortcut(0x20)
                delay(4)
                shortcut(0x20)
                print('playback stopped',round(time.time(),3),flush=True)
            owned()
            shortcut(0x11,0x5a)
            color_until(test,False,time.perf_counter())
            removed=script("'count '+app.project.activeItem.layer(1).property('ADBE Effect Parade').numProperties")
            print('after',test,removed[:150],flush=True)
            if 'count 0' not in removed: raise RuntimeError('undo did not remove the effect')
            delay(.5)
        return True
    if mode=='baseline': match='ADBE Fill'
    check()
    added=script("""var c=app.project.activeItem;var l=c.layer(1); l.selected=true;
var f=l.property('ADBE Effect Parade').addProperty(%s);'added '+f.matchName;""" % json.dumps(match))
    if 'added ' not in added: raise RuntimeError(added[:280])
    delay(1)
    if record('applied'): raise RuntimeError('window on add')
    if mode in ('baseline','bokeh'):
        log_file=root/'runner.log'
        print('before playback',script("String(app.project.activeItem.time)")[:150],flush=True)
        offset=log_file.stat().st_size
        shortcut(0x20)
        deadline=time.perf_counter()+4
        while time.perf_counter()<deadline:
            owned()
            t=time.perf_counter()
            answer=Z()
            if not api(U,'SendMessageTimeoutW',W.LPARAM,H,D,W.WPARAM,W.LPARAM,D,D,V)(main,0,0,0,2,30000,C.byref(answer)): raise RuntimeError('no response')
            reports.append((time.perf_counter()-t)*1000)
            delay(.05)
        shortcut(0x20)
        with log_file.open('rb') as log:
            log.seek(offset)
            (root/'playback.log').write_bytes(log.read())
        print('after playback',script("String(app.project.activeItem.time)")[:150],flush=True)
        record('played')
        print('WM_NULL max ms',round(max(reports),2),'samples',len(reports),flush=True)
    elif click:
        x,y=click
        r=W.RECT()
        ok(api(U,'GetClientRect',W.BOOL,H,V)(main,C.byref(r)))
        if not (0<=x<r.right and 0<=y<r.bottom): raise RuntimeError('point outside client')
        for message,wp in [(0x200,0),(0x201,1),(0x202,0)]:
            owned()
            ok(post(main,message,wp,x+(y<<16)))
            delay(.35 if message==0x200 else .06)
            if message==0x200 and record('hover'): raise RuntimeError('unexpected window on hover')
            if message==0x202: released=time.perf_counter()
        popups=until(lambda: record('editor') if front()!=main else None,24,watched)
        print('editor detected seconds',round(time.perf_counter()-released,2),flush=True)
        if len(popups)!=1: raise RuntimeError('editor not identified')
        h=popups[0]
        check()
        if pid(h) not in processes(job) or h!=front(): raise RuntimeError('editor identity changed')
        ok(post(h,0x10,0,0))
        delay(1)
        if record('dismissed'): raise RuntimeError('window left after close')
    else:
        print('control not confirmed, inspect own window first',flush=True)
        return False
    owned()
    shortcut(0x11,0x5a)
    delay(.6)
    record('undo')
    undone=script("'count '+app.project.activeItem.layer(1).property('ADBE Effect Parade').numProperties")
    print('after undo',undone[:160])
    if 'count 0' not in undone: raise RuntimeError('undo did not remove the effect')
    return True

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('exe',type=Path)
    parser.add_argument('mode',choices=['fixture','baseline','fx','element','bokeh','looks','flares'])
    parser.add_argument('--plugin',type=Path)
    parser.add_argument('--match',default='')
    parser.add_argument('--click',type=int,nargs=2)
    a=parser.parse_args()
    ci=os.getenv('GITHUB_ACTIONS')=='true' and os.getenv('RUNNER_ENVIRONMENT')=='github-hosted'
    exe=a.exe.resolve(strict=True)
    base=Path('results').absolute() if ci else Path(r'D:\AITEMP\bae-plug-1231')
    root=base/(a.mode+'-'+str(int(time.time())))
    if not ci and (exe.name!='bae.exe' or not exe.is_relative_to(base) or Path.cwd()!=base):
        raise RuntimeError('unexpected executable or working directory')
    if a.mode not in ('baseline','fixture','fx') and not a.match: raise RuntimeError('no effect identity')
    root.mkdir(parents=True)
    home=root/'home'
    (home/'config').mkdir(parents=True)
    settings={'startup_repair.enable_home_screen':False,'previews.cache_frames_when_idle':False,'previews.quick_search_by_bae':False,
        'project.auto_save_every_enabled':False,'project.auto_save_on_render_queue':False,'project.auto_snapshots':False,'project.auto_save_location_mode':'custom_location','project.auto_save_folder':str(root/'autosave')}
    (home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':settings}),encoding='utf-8')
    isolated=root/'plugins'
    isolated.mkdir()
    if a.mode=='fixture':
        assert ci
        import plugin_menus, shutil
        dll=isolated/'stays.aex'
        shutil.copy(a.plugin,dll)
        plugin_menus.says_what_it_is(str(dll))
        os.environ['BAE_TEST_STAYS']=str(root/'test.txt')
    elif a.mode!='baseline':
        chosen=a.plugin.resolve(strict=True)
        if chosen.suffix.lower()!='.aex' or chosen.drive.upper() not in ('C:','D:','E:'): raise RuntimeError('not a local plug-in')
        isolated=chosen.parent
        for parent,folders,files in os.walk(isolated):
            if any((Path(parent)/folder).stat(follow_symlinks=False).st_file_attributes & 1024 for folder in folders):
                raise RuntimeError('unexpected folder link in scan path')
            for other in files:
                path=Path(parent)/other
                if path.suffix.lower()=='.aex' and path!=chosen:
                    raise RuntimeError('additional plug-ins in the selected folder; review first')
    os.environ.update(BAE_AEX_PLUGIN_PATH=str(isolated),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_MEMORY='3500',BAE_AEX_RUNNERS='1')
    cooldown=base/'resume-after.txt'
    after=float(cooldown.read_text()) if cooldown.exists() else 0
    if not ci:
        while idle()<(600 if after else 180) or time.time()<after:
            if time.time()>=1798657500: raise RuntimeError('end of agreed slot')
            if (base/'STOP').exists(): raise RuntimeError('stopped')
            time.sleep(1)
    watch=Activity(base)
    try:
        if not ci and idle()<(600 if after else 180): raise RuntimeError('recent operator activity')
        watch.check()
        cmd=[exe,'--log','info,bae_frame=debug,bae_aex::timing=debug']
        success=run(cmd,root,a.mode,ci,380,activity=watch,ui=lambda *args:exercise(*args,watch,a.mode,a.match,a.click,ci))
    finally:
        watch.close()
        if (root/'runner.log').exists():
            path=root/('playback.log' if (root/'playback.log').exists() else 'runner.log')
            data=path.read_text(encoding='utf-8',errors='replace')
            data=re.sub(r'\x1b\[[0-9;]*m','',data)
            for name,pattern in [('ahead wait',r'waiting for it ([\d.]+) ms'),('ui',r'bae_frame: ms=([\d.]+)'),('render',r'reading its output [\d.]+ ms, all ([\d.]+) ms')]:
                values=[float(v) for v in re.findall(pattern,data)]
                if values:
                    print(name,len(values),'frames median/max ms',statistics.median(values),max(values),flush=True)
                    if name!='ui': print(name,'each ms',values[:180],flush=True)
    if not success: raise SystemExit(2)
if __name__=='__main__': main()
