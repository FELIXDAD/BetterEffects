"""Issue a render-queue export while the window previews a different picture."""
from compare import *
from bae_window import Bae
import threading
def render(v,name,match,search,overlap):
    d=newdir(f'plug-{v}-{name}-{int(overlap)}')
    h=d/'home';(h/'config').mkdir(parents=True)
    opts={'startup_repair.enable_home_screen':False,'memory_cpu.performance_level_asked':True,
          'previews.cache_frames_when_idle':False,'memory_cpu.preview_cache_mib':96,
          'disk.enable_disk_cache':False,'appearance.language':'en'}
    (h/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':opts}))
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
            play=lambda:sum('shows ' in l for l in log.read_text('utf8','replace').splitlines())
            if overlap:
                end=time.monotonic()+80
                while play()<3:
                    assert b.process.poll() is None and time.monotonic()<end,'Preview did not play'
                    time.sleep(.15)
            before=play()
            t0=time.time()
            reply=script('app.project.renderQueue.render(); "render finished";')
            assert reply=='render finished',reply
            end=time.monotonic()+60
            while len(list(out.glob('*.png')))<60 and time.monotonic()<end:time.sleep(.15)
            t1=time.time()
            paths=sorted(out.glob('*.png'))
            shown=play()-before
            print('EXPORTED',name,v,overlap,len(paths),'shown',shown,flush=True)
            assert len(paths)==60,len(paths)
            raw=[digest(p) for p in paths]
            decoded=[]
            for p in paths:
                with Image.open(p) as im:decoded.append(hashlib.sha256(im.convert('RGBA').tobytes()).hexdigest())
            assert len(set(decoded))>1,'no moving pixels'
            lines=log.read_text('utf8','replace').splitlines()
            faults=[l[-130:] for l in lines if re.search(r'device (lost|removed)|AE plug-in not loaded:|render failed|missing effect|missing plug-in|plugin unavailable',l,re.I)]
            assert not faults, faults[:2]
            record(d,{'name':name,'version':v,'overlap':overlap,'shownDuringRender':shown,
                'elapsed':t1-t0,'hashes':raw,'rgba':decoded})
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
    return result
