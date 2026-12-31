"""Compare the queue and a concurrent CLI invocation to an idle CLI export."""
import ctypes as C, ctypes.wintypes as W, json, os, re, subprocess as sp, time, traceback
from pathlib import Path
from PIL import Image
from menu_trigger import launch_queue,Bae

root=Path.cwd()
assert os.environ['GITHUB_ACTIONS']=='true' and (root/'trial-016.marker').is_file()
scene="""
function probe(name,col) {
 var s=app.project.items.addComp("Source"+name,320,180,1,5,24);
 s.layers.addSolid(col,"ground",320,180,1,5);
 var l=s.layers.addSolid([1,1,1],"moving",26,52,1,5);
 var p=l.property("ADBE Transform Group").property("ADBE Position");
 p.setValueAtTime(0,[25,90]);p.setValueAtTime(5,[295,90]);
 var c=app.project.items.addComp(name,320,180,1,5,24);
 var a=c.layers.add(s);
 var fx=a.property("ADBE Effect Parade").addProperty("BAE Takes Memory");
 if(!fx)throw Error("plugin unavailable");
 return c;
}
var written=probe("Export",[1,0,0]);
var other=probe("Loop",[0,1,0]);
"""
# Avoid a partial name match in the program's playback test.
scene=scene.replace('"Source"+name','(name=="Export"?"SourceR":"SourceG")')
def wait(f,seconds,why):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        result=f()
        if result:return result
        time.sleep(.1)
    raise RuntimeError(why)
def move_window(b):
    h=W.HWND(b.find())
    u=C.WinDLL('user32')
    pid=W.DWORD()
    u.GetWindowThreadProcessId(h,C.byref(pid))
    assert pid.value==b.process.pid
    def where():
        r=W.RECT()
        assert u.GetWindowRect(h,C.byref(r))
        return r.left,r.top
    if u.IsZoomed(h):
        u.ShowWindow(h,9)
        time.sleep(.2)
    left,top=where()
    points=[]
    for i in range(16):
        # Preserve the client area and z-order. No time, playback or focus commands.
        assert u.SetWindowPos(h,None,left+8*(i%5),top+7*(i%3),0,0,0x15)
        time.sleep(.15)
        points.append(where())
    return points
def frames(folder):return sorted(folder.glob('*.png'))
def pixels(path):
    with Image.open(path) as im:
        assert im.size==(320,180)
        return im.convert('RGBA').tobytes()
def logs(d):
    return [(int(t),int(pid),json.loads(px)) for pid,t,px in (line.split(' ',2) for line in (d/'plugin.calls').read_text().splitlines())]
def case(v,name,n=0):
    suffix='-'+str(n) if n else ''
    d=root/f'{v}-{name}{suffix}'
    d.mkdir()
    out=d/'frames'
    out.mkdir()
    h=d/'home'
    (h/'config').mkdir(parents=True)
    opts={'startup_repair.enable_home_screen':False,'memory_cpu.performance_level_asked':True,'appearance.language':'en'}
    (h/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':opts}))
    folder=h/'data/Scripts'
    folder.mkdir(parents=True)
    (folder/'TrialRender016.jsx').write_text('app.project.renderQueue.render();')
    exe=root/f'app-{v}'/'bae.exe'
    log=d/'bae.log'
    calls=d/'plugin.calls'
    calls.touch()
    env=dict(os.environ,BAE_HOME=str(h),BAE_AEX_PLUGIN_PATH=str(root/'plugins'),BAE_AEX_ONLY_PLUGIN_PATH='1',
        BAE_AEX_RUNNER=str(exe.parent/'bae-aex-runner.exe'),BAE_TAKES_MEMORY_LOG=str(calls),BAE_AEX_TIMING='1',BAE_LANG='en')
    if name in ['play','separate']:env.update(BAE_PLAY_REPORT='620',BAE_PLAY_COMP='Loop')
    b=Bae.__new__(Bae)
    b.home=str(h); b.n=0; b.session=None
    def script(code):
        value=b.tool('script_run',source=code)
        try: result=json.loads(value)['output']
        except (ValueError, KeyError):raise RuntimeError('script_run: '+value[:220])
        if result.get('error'):raise RuntimeError(str(result['error'])[:200])
        return result['result']
    project=root/f'{v}-setup'/'test.bae'
    def cli(tag):
        dd=root/f'{v}-{tag}{suffix}'
        dd.mkdir()
        (dd/'plugin.calls').touch()
        env2=dict(env,BAE_HOME=str(dd/'home'),BAE_TAKES_MEMORY_LOG=str(dd/'plugin.calls'))
        for key in ['BAE_PLAY_REPORT','BAE_PLAY_COMP']:env2.pop(key,None)
        return sp.Popen([exe,'render',str(project),'--comp','Export','--frames','all','-o',str(out/'out_####.png')],env=env2,cwd=dd,stdout=(dd/'cli.log').open('wb'),stderr=sp.STDOUT,stdin=sp.DEVNULL)
    if name=='ref':
        p=cli('alone')
        try:assert p.wait(timeout=115)==0
        finally:
            if p.poll() is None:p.kill();p.wait()
        fs=frames(out)
        assert len(fs)==120 and len(logs(root/f'{v}-alone'))>=120
        assert all(pixels(a)!=pixels(b) for a,b in zip(fs,fs[1:]))
        print('CLI',v,len(fs),len(logs(root/f'{v}-alone')),pixels(fs[0])[:4])
        return
    proc=None
    b.process=sp.Popen([exe,'--log','info,bae_ui_motion::viewer=debug,bae_ui_motion::playback=debug'],env=env,cwd=d,stdout=log.open('wb'),stderr=sp.STDOUT,stdin=sp.DEVNULL)
    try:
        wait(lambda:b.endpoint() or b.process.poll()!=None,68,'No endpoint')
        assert b.process.poll()==None
        if name=='setup':
            print('create',script(scene+'written.openInViewer();app.project.save(new File('+json.dumps(project.as_posix())+')); "saved";'))
            wait(project.is_file,10,'missing project')
            wait(lambda:logs(d),20,'no plug-in draws')
            return
        viewer='written' if name in ['same','move'] else 'other'
        source=scene
        if name=='blank':source+='var blank=app.project.items.addComp("Blank",320,180,1,5,24);'
        if name!='separate':
            source+="""
var q=app.project.renderQueue.items.add(written);
var om=q.outputModule(1);
om.applyTemplate("_HIDDEN X-Factor 8");
om.file=new File("""+json.dumps((out/'out_[####].png').as_posix())+""");
"""
        fixed='other.time=2.5;' if name=='still' else ''
        print(v,name,n,script(source+viewer+'.openInViewer();'+fixed+' "ready";'))
        time.sleep(1.2)
        print('viewer before',script('app.project.activeItem.name+" "+app.project.activeItem.time'))
        if name=='blank':
            green=lambda r:r[2] in ([255,0,255,0],[0,255,0,255])
            wait(lambda:any(green(r) for r in logs(d)),40,'green viewer did not draw')
            wait(lambda:'shows 0.000 s' in log.read_text('utf8','replace'),40,'green viewer never shown')
            switched=time.time_ns()//1000000
            print('change viewer',script('''for(var i=1;i<=app.project.numItems;i++){
             var c=app.project.item(i);
             if(c.name=="Blank"){c.openInViewer();c.time=1.25;break;}
            } "switched";'''))
            wait(lambda:'shows 1.250 s' in log.read_text('utf8','replace'),35,'empty comp never shown')
            time.sleep(1.0)
            active=script('app.project.activeItem.name+" "+app.project.activeItem.time+" "+app.project.activeItem.numLayers')
            print('blank before queue',active)
            assert active=='Blank 1.25 0',active
        moves=[]
        shown=lambda:len(re.findall(r'shows [\d.]+ s',log.read_text('utf8','replace')))
        if name in ['play','separate']:wait(lambda:shown()>=3,50,'preview did not start')
        start=time.time_ns()//1000000
        before=shown()
        if name=='separate':proc=cli('parallel')
        else:launch_queue(b)
        wait(lambda:len(frames(out))>=2,90,'no first frames')
        first=shown()
        first_ms=time.time_ns()//1000000
        if name=='move':moves=move_window(b)
        try: wait(lambda:len(frames(out))>=120,475,'incomplete output')
        except RuntimeError:
            print('PARTIAL',len(frames(out)))
            if len(frames(out))<2: raise
        stop=time.time_ns()//1000000
        after=shown()
        if proc:assert proc.wait(timeout=35)==0
        time.sleep(.6)
        files=frames(out)
        reference=frames(root/f'{v}-ref'/'frames')
        assert 2<=len(files)<=len(reference)==120
        diff=[i for i,(a,bp) in enumerate(zip(files,reference)) if pixels(a)!=pixels(bp)]
        if diff:Image.open(files[diff[0]]).save(d/'bad.png')
        starts=[list(pixels(f)[:4]) for f in files]
        wrong=[i for i,p in enumerate(starts) if p[0]<230 or p[1]>20 or p[2]>20]
        try:print('viewer after',script('app.project.activeItem.name+" "+app.project.activeItem.time'))
        except Exception as e: print('after check', str(e)[:120])
        activity=[r for r in logs(d) if first_ms<=r[0]<=stop]
        draw=logs(root/f'{v}-parallel{suffix}') if proc else [r for r in logs(d) if start<=r[0]<=stop]
        data=dict(v=v,frames=len(files),mode=name,trial=n,moves=moves,wrong=wrong,diff=diff,shown=after-before,overlap=after-first,start=start,first=first_ms,end=stop,draws=len(draw),
            previewGreen=sum(r[2] in ([255,0,255,0],[0,255,0,255]) for r in activity),pids=sorted(set(r[1] for r in draw)))
        if name=='blank':
            data.update(switched=switched,active=active,greenDuring=sum(green(r) for r in draw),
                redDuring=sum(r[2]==[255,255,0,0] for r in draw),
                mixed=list(set(r[1] for r in draw if green(r)) & set(r[1] for r in draw if r[2]==[255,255,0,0])))
        print('MEASURE',data)
        (d/'comparison.json').write_text(json.dumps(data))
        assert len(files)==120 and len(draw)>=120
        if name=='move':assert len(set(moves))>2
        if name in ['play','separate']:assert after>first and data['previewGreen']>0
    finally:
        if proc and proc.poll() is None:proc.kill();proc.wait()
        if b.process.poll() is None:b.process.terminate()
        b.process.wait(timeout=10)
def test():
    ok=True
    for v in [14,15]:
        try:
            case(v,'setup')
            case(v,'ref')
        except Exception:
            traceback.print_exc()
            ok=False
            continue
        for n in [1,2]:
            for name in ['blank']:
                try:case(v,name,n)
                except Exception:
                    traceback.print_exc()
                    ok=False
                    break
    assert ok
