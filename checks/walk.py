"""GitHub-hosted Windows only. All projects are made here with local examples."""
import os,sys,time,json,shutil,psutil,ctypes as C,traceback
from pathlib import Path
from bae_window import Bae,U,W,until
from use_mouse import Hand
from press_keys import press
assert os.environ.get('GITHUB_ACTIONS')=='true' and os.environ.get('RUNNER_ENVIRONMENT')=='github-hosted'
exe=Path(sys.argv[1]).resolve()
label=sys.argv[2]
out=Path('results',label).resolve()
out.mkdir()
plugins=out/'fx';plugins.mkdir(exist_ok=True)
for plugin in ['probe%02d'%j for j in range(25)]:
    shutil.copy(exe.parent/'examples'/(plugin+'.dll'),plugins/(plugin+'.aex'))
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_TAKES_MEMORY_IDLE='0',BAE_GPU_MEMORY='8192',BAE_LEVEL='medium',BAE_AEX_RUNNERS='1')
find='var c; for(var i=1;i<=app.project.numItems;i++) if(app.project.item(i).name=="MOUSE") c=app.project.item(i); '
verify=find+'''c.openInViewer(); c.layer(1).selected=true; var k=0;
for(var i=1;i<=c.numLayers;i++){var e=c.layer(i).property("ADBE Effect Parade"); if(e)k+=e.numProperties;}
"count "+c.numLayers+" "+k;'''
def run(source):
    raw=bae.tool('script_run',source=source)
    print('script',raw[:450],flush=True)
    return json.loads(raw)['output']['result']
def prepare(n,save):
    run('var c=app.project.items.addComp("MOUSE",160,96,1,1,8); c.openInViewer(); "start";')
    for j in range(0,n,10):
        run(find+'''for(var j=%d;j<%d;j++){
var l=c.layers.addSolid([0.24,0.5,0.3],"test"+j,8,8,1,1);
l.property("Transform").property("Position").setValue([4+(j%%20)*8,4+Math.floor(j/20)*8]);
var e=l.property("ADBE Effect Parade");
e.addProperty("BAE Load "+("0"+(j%%25)).slice(-2));
l.property("ADBE Effect Parade").addProperty("BAE Load "+("0"+((j+1)%%25)).slice(-2));
} "made "+c.numLayers;'''%(j,j+10))
    assert run(verify)=='count %d %d'%(n,n*2)
    run('app.project.save(new File('+json.dumps(save.as_posix())+')); "saved";')
    assert until(lambda:save.exists() and save.stat().st_size>500,80,'saved')
    time.sleep(2)
def frames():
    if not log.exists():return []
    result=[]
    for l in log.read_text().splitlines()[-500:]:
        try: q=json.loads(l)
        except Exception:continue
        if q[4][27]==n and q[4][32]>60:result.append(q)
    return result
def cpu():
    p=psutil.Process(bae.process.pid)
    tid=U.GetWindowThreadProcessId(bae.window,None)
    t=next(t for t in p.threads() if t.id==tid)
    r={'main':t.user_time+t.system_time}
    for child in p.children(recursive=True):
        try:
            if 'aex' in child.name().lower():
                v=child.cpu_times()
                r[str(child.pid)]=v.user+v.system
        except psutil.NoSuchProcess:pass
    return r
def mark(label):
    t=time.time_ns()//1000
    with open(folder/'marks.txt','a') as f:print(t,step,label,file=f)
    live=sorted(k for k in cpu() if k!='main')
    print('COUNT',label,len(live),flush=True)
    if len(live)!=25:failed.append([label,len(live)])
    print(t,step,label,flush=True)
    return t
def phase():
    bae.front()
    h=Hand()
    if step=='open':
        marker.touch();h.go(bae.at((.45,.6)))
        assert until(lambda:frames() and frames()[-1][4][26]>n,45,'expanded')
    r=until(lambda:frames(),60,'ruler')[-1][4]
    print('timeline',r[26:34], 'ctrl',r[10:16]);bae.shot(step)
    pos=W.POINT(0,0);U.ClientToScreen(bae.window,C.byref(pos))
    x0,w,y=r[31:34]; y+=pos.y;x0+=pos.x
    assert U.GetForegroundWindow()==bae.window
    h.go((x0+w*.02,y));mark('drag');h.press()
    try:
        for i in list(range(1,17))+list(range(15,0,-1)):
            t=time.time_ns()//1000
            h.put(x0+w*i/17,y)
            deadline=time.monotonic()+.5
            while time.monotonic()<deadline:
                time.sleep(.08)
                if frames()[-1][0]>t+60_000:break
    finally:h.release()
    mark('drag_end')
    time.sleep(2)
    press('Space');t=mark('warm')
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        time.sleep(1)
        a=[r for r in frames() if r[0]>t and r[4][28]]
        if len({r[4][35] for r in a if r[4][34]})>=6:break
        if time.time_ns()//1000>t+15_000_000 and not a:break
    print('warm',len(a),len({r[4][35] for r in a if r[4][34]}))
    t=mark('play');bae.shot(step+'_play')
    deadline=time.monotonic()+22
    while time.monotonic()<deadline:
        time.sleep(1)
        a=[r for r in frames() if r[0]>t and r[4][28] and r[4][34]]
        if len(a)>=128:break
    mark('play_end')
    if frames()[-1][4][28]:press('Space')
    time.sleep(4)
    m=cpu();t=mark('idle');time.sleep(6);f=cpu();d=(mark('idle_end')-t)*1e-6
    idle={k:round((v-m[k])/d*100,3) for k,v in f.items() if k in m}
    with open(folder/'idle.txt','a') as fp:print(step,json.dumps(idle),file=fp)
    print('idle',idle)
    drag=[r for r in frames() if r[4][29]]
    print('RESULT',n,mode,step,len(drag),len(a))
    if not a:print('no hits or no play',flush=True)
failed=[]
for n in [200]:
    save=out.parent/'same.bae'
    for mode in (['make','normal'] if label=='old' else ['normal']):
        folder=out/(str(n)+'-'+mode);folder.mkdir()
        log=folder/'times.txt';marker=folder/'open'
        args=[] if mode=='make' else (['--safe-mode'] if mode=='safe' else [])+[str(save)]
        os.environ.update(METRIC3491=str(log),OPEN3491=str(marker),EXTRA3491=json.dumps(args))
        if mode=='normal':
            os.environ['PROBE3491_LIST']=str(folder/'runners')
        print('BEGIN',n,mode,flush=True)
        bae=None
        try:
            bae=Bae(str(exe),str(folder),{'previews.cache_frames_when_idle':False},'info')
            assert until(bae.endpoint,60,'endpoint')
            bae.prepared(35);bae.front()
            if mode=='make':prepare(n,save);continue
            assert run(verify)=='count %d %d'%(n,n*2)
            press('F3');time.sleep(2)
            if not any(r[4][10] for r in frames()[-8:]):
                Hand().click(bae.at_points((135,16)));time.sleep(2)
            def pids():return sorted(k for k in cpu() if k!='main')
            live=until(lambda: (v if len(v:=pids())==25 else None),120,'live processes')
            print('runners',live,pids(),flush=True)
            assert live and len(live)==25
            (folder/'tmp').write_text(' '.join(live))
            (folder/'tmp').rename(folder/'runners')
            print('APPLY',time.time_ns()//1000,flush=True)
            time.sleep(11)
            step='open';phase()
            print('after',pids(),flush=True)
            assert live==pids()
        except Exception:
            failed.append([n,mode]);traceback.print_exc()
            if bae:bae.shot('fault')
            if mode=='make':break
        finally:
            if bae:
                bae.process.kill();bae.process.wait(timeout=20);bae.log.close()
                time.sleep(1)
print('failures',failed)
sys.exit(int(bool(failed)))
