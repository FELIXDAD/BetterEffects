"""Issue a render-queue export while the window previews a different picture."""
from compare import *
from bae_window import Bae
def launch_queue(b):
    import ctypes as C, ctypes.wintypes as W
    U=C.WinDLL('user32',use_last_error=True)
    U.GetMenu.restype=U.GetSubMenu.restype=W.HMENU
    U.GetMenu.argtypes=[W.HWND]
    U.GetSubMenu.argtypes=U.GetMenuItemID.argtypes=[W.HMENU,C.c_int]
    U.GetMenuItemCount.argtypes=[W.HMENU]
    U.GetMenuStringW.argtypes=[W.HMENU,W.UINT,W.LPWSTR,C.c_int,W.UINT]
    U.GetMenuState.argtypes=[W.HMENU,W.UINT,W.UINT]
    U.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
    U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
    def walk(menu,depth):
        assert menu and depth<14
        for i in range(U.GetMenuItemCount(menu)):
            a=C.create_unicode_buffer(256)
            U.GetMenuStringW(menu,i,a,256,0x400)
            label=a.value.partition('\t')[0].replace('&','')
            sub=U.GetSubMenu(menu,i)
            if sub:yield from walk(sub,depth+1)
            elif label in ('TrialRender016.jsx','TrialRender016'):
                assert not U.GetMenuState(menu,i,0x400)&3
                yield U.GetMenuItemID(menu,i)
    end=time.monotonic()+12
    while True:
        h=b.find()
        if h and U.GetMenu(h):break
        assert time.monotonic()<end,'No owned main window and menu'
        time.sleep(.15)
    menu=U.GetMenu(h);assert menu,'No application menu'
    ids=list(walk(menu,0))
    assert len(ids)==1 and 0<ids[0]<65536,ids
    pid=W.DWORD()
    U.GetWindowThreadProcessId(h,C.byref(pid))
    assert pid.value==b.process.pid and b.process.poll() is None
    assert U.PostMessageW(h,0x111,ids[0],0)

def render(v,name,match,search,overlap):
    d=newdir(f'plug-{v}-{name}-{int(overlap)}')
    h=d/'home';(h/'config').mkdir(parents=True)
    opts={'startup_repair.enable_home_screen':False,'memory_cpu.performance_level_asked':True,
          'previews.cache_frames_when_idle':False,'memory_cpu.preview_cache_mib':96,
          'disk.enable_disk_cache':False,'appearance.language':'en'}
    (h/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':opts}))
    folder=h/'data/Scripts'; folder.mkdir(parents=True)
    (folder/'TrialRender016.jsx').write_text('app.project.renderQueue.render();')
    out=d/'frames';out.mkdir()
    log=d/'bae.log'
    env=dict(os.environ,BAE_HOME=str(h),BAE_AEX_PLUGIN_PATH=str(search),BAE_AEX_ONLY_PLUGIN_PATH='1',
             BAE_AEX_RUNNER=str(exe(v).parent/'bae-aex-runner.exe'),BAE_AEX_TIMING='1')
    if overlap:env.update(BAE_PLAY_REPORT='220',BAE_PLAY_COMP='Loop')
    b=Bae.__new__(Bae)
    b.home=str(h);b.n=0;b.session=None
    def script(code):
        value=b.tool('script_run',source=code)
        try:
            result=json.loads(value)['output']
        except (ValueError, KeyError):raise RuntimeError('script_run: '+value[:220])
        if result.get('error'):raise RuntimeError(str(result['error'])[:200])
        return result['result']
    with log.open('wb') as f:
        b.process=sp.Popen([exe(v),'--log','info,bae_ui_motion::viewer=debug'],env=env,cwd=d,stdout=f,stderr=f,stdin=sp.DEVNULL)
        try:
            start=time.monotonic()
            while not b.endpoint():
                assert b.process.poll() is None and time.monotonic()-start<70,'No private endpoint'
                time.sleep(.2)
            effect=json.dumps(match)
            # Both compositions have a moving contrasting card and a black background.
            source='''function probe(name,colors,offset) {
 var c=app.project.items.addComp(name,320,180,1,2.5,24);
 var bg=c.layers.addSolid([0,0,0],"black",320,180,1,2.5);
 var l=c.layers.addSolid(colors,"card",96,96,1,2.5);
 var p=l.property("ADBE Transform Group").property("ADBE Position");
 p.setValueAtTime(0,[50,offset]); p.setValueAtTime(2.5,[265,offset]);
 var fx=l.property("ADBE Effect Parade").addProperty('''+effect+''');
 if(!fx)throw Error("plugin unavailable");
 return c;
}
var written=probe("Export",[1,0.12,0.06],116);
var other=probe("Loop",[0.01,0.2,1],64);
var queue=app.project.renderQueue;
var item=queue.items.add(written);
var om=item.outputModule(1);
om.applyTemplate("_HIDDEN X-Factor 8");
om.file=new File('''+json.dumps((out/'out_[####].png').as_posix())+''');
other.openInViewer();om.file.fsName;'''
            actual=script(source)
            print('QUEUE',v,name,overlap,Path(str(actual)).name,flush=True)
            assert Path(str(actual)).parent.resolve()==out and str(actual).endswith('.png')
            play=lambda:len(re.findall(r'shows ([\d.]+) s',log.read_text('utf8','replace')))
            if overlap:
                end=time.monotonic()+80
                while play()<3:
                    assert b.process.poll() is None and time.monotonic()<end,'Preview did not play'
                    time.sleep(.15)
            before=play()
            t0=time.time()
            launch_queue(b)
            print('Triggered private script',flush=True)
            end=time.monotonic()+95
            first=None
            while time.monotonic()<end:
                completed=sum(1 for path in out.glob('*.png') if path.stat().st_size>0)
                if first is None and completed:first=play()
                if completed>=60:break
                assert b.process.poll() is None,'Application exited while rendering'
                time.sleep(.025)
            t1=time.time()
            paths=sorted(out.glob('*.png'))
            shown=play()-before
            print('EXPORTED',name,v,overlap,len(paths),'shown',shown,flush=True)
            assert len(paths)==60,len(paths)
            after=play()
            print('played at start, first file, last file',before,first,after,flush=True)
            time.sleep(.8)
            raw=[digest(p) for p in paths]
            decoded=[]
            for p in paths:
                with Image.open(p) as im:decoded.append(hashlib.sha256(im.convert('RGBA').tobytes()).hexdigest())
            assert len(set(decoded))>1,'no moving pixels'
            lines=log.read_text('utf8','replace').splitlines()
            faults=[l[-130:] for l in lines if re.search(r'device (lost|removed)|AE plug-in not loaded:|render failed|missing effect|missing plug-in|plugin unavailable',l,re.I)]
            assert not faults, faults[:2]
            record(d,{'name':name,'version':v,'overlap':overlap,'shownDuringRender':shown,
                'shownAtFirstFile':first,'shownAtLastFile':after,'elapsed':t1-t0,'hashes':raw,'rgba':decoded})
            return raw,decoded,shown
        finally:
            if b.process.poll() is None:b.process.terminate()
            b.process.wait(timeout=10)
def pair(v,name,match,search):
    a=render(v,name,match,search,False)
    b=render(v,name,match,search,True)
    result={'version':v,'plugin':name,'shownDuringRender':b[2]}
    for j,key in enumerate(('bytes','rgba')):
        result[key]=[i for i in range(60) if a[j][i]!=b[j][i]]
    record(newdir(f'comparison-{name}-{v}'),result)
    assert b[2]>0,'No preview frame during render'
    return result
