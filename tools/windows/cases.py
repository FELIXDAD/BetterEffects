"""GitHub-hosted Windows VM only. Uses the repository's real mouse and menus."""
from plugin_asks import NAME,EFFECT,SEEN,button,bar,windows_called,Mouse,picked,Bae,U,Results,until,press
from use_mouse import EMPTY
from press_keys import write
from pathlib import Path
from PIL import ImageGrab
import os,sys,time,json,shutil

assert os.environ.get('GITHUB_ACTIONS')=='true'
exe,project,plugin,mode=sys.argv[1:]
out=Path('results',mode).resolve()
out.mkdir(parents=True)
log=out/'probe.txt'
os.environ['BAE_PROBE_LOG']=str(out/'segments.txt')
def mark(label):print("MARK",time.time_ns()//1000,label,flush=True)
log.with_suffix('.editor').write_text('opens')
plugins=out/'fx'
plugins.mkdir()
shutil.copy(plugin,plugins/'asks_first.aex')
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_TEST_ASKS=str(log),BAE_PROBE_CASE=mode)
results=Results()
def check(good,s):results.add(bool(good),mode+' '+s)
def lines():return log.read_text(errors='replace').splitlines() if log.exists() else []
def run(name,file):
    global bae,d
    folder=out/name
    folder.mkdir()
    bae=Bae(os.path.abspath(exe),str(folder),{'previews.cache_frames_when_idle':False},'info')
    until(bae.endpoint,60,'endpoint')
    bae.prepared(40)
    bae.front()
    d=Mouse(bae,str(out/'dummy.png'))
    if name=='reopen':
        press('Ctrl+O')
        assert until(bae.dialog,30,'open project')
        time.sleep(1)
        write(os.path.abspath(file))
        time.sleep(.5)
        mark('enter')
        press('Enter')
        return
    print(d.open(os.path.abspath(file)),flush=True)
    bae.front()
def layers():
    return d.script(SEEN).partition('"result":"')[2].partition('"')[0]
def color():
    global sample
    image=ImageGrab.grab().convert('RGB')
    w,h=image.size
    area=image.crop((w//5,h//9,4*w//5,2*h//3))
    sample=image
    colors=area.getcolors(area.width*area.height)
    return (sum(n for n,(r,g,b) in colors if r<30 and b>222 and g<32),sum(n for n,(r,g,b) in colors if r>222 and b>222 and g<32))
def expect(label,v,wait=10):
    start=time.monotonic()
    empty=0
    photos=[]
    last=None
    while True:
        counts=color()
        if label=="commit" and len(photos)<30:
            region=sample.crop((sample.width//3,sample.height//5,4*sample.width//5,3*sample.height//4))
            if region.tobytes()!=last:
                last=region.tobytes()
                photos.append((round((time.monotonic()-start)*1000),sample))
        if sum(counts)<1000:empty+=1
        good=counts[v]>1500 and counts[1-v]<500
        if good or time.monotonic()-start>wait:break
        time.sleep(.012)
    mark(label+" pixels "+str(counts)+" empty "+str(empty))
    check(good,f'{label} blue/magenta {counts} in {time.monotonic()-start:.3f}s')
    bae.shot(label)
    for t,im in photos: im.save(out/"edit"/f"stage_{t:06}.png")
    print(label,layers(),lines()[-7:],flush=True)
    return good
def end():
    bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
    time.sleep(1)
def answer(name):
    d.ready(picked("Blue"))
    rect=until(bar,25,None)
    assert rect,'bar not drawn'
    where=((rect[0]+rect[2])/2,(rect[1]+rect[3])/2)
    d.hand.click(where)
    box=until(lambda:windows_called(NAME),30,None)
    assert box,'no editor'
    time.sleep(.5)
    bae.shot(name)
    check(len(box)==1 and box[0]==U.GetForegroundWindow(),name+' editor in front')
    t=time.monotonic()
    d.hand.go(button(box[0],name))
    d.hand.press()
    mark(name)
    d.hand.release()
    if name=='OK':return
    until(lambda:not windows_called(NAME),30,'closed')
    until(lambda:U.GetForegroundWindow()==bae.window,30,'BAE in front')
    print(name,'back in',time.monotonic()-t,flush=True)
def main():
    run('edit',project)
    print(d.script(EMPTY+"""var c=app.project.items.addComp("MOUSE",400,300,1,4,25);
    var b=c.layers.addSolid([0,0,1],"Blue",200,160,1,4); c.openInViewer(); c.time=0.6; "made";""")[:300])
    until(lambda:d.rects("“Blue” · Duration Bar$"),40,"Blue")
    d.ready(picked("Blue"))
    d.menu("Effect","BAE",EFFECT)
    until(lambda:EFFECT in layers(),30,'added')
    d.settle()
    check(not windows_called(NAME),'no editor on add')
    expect('before',0)
    answer('Cancel')
    time.sleep(2)
    expect('cancel',0)
    check(not windows_called(NAME) and EFFECT in layers(),'cancelled and stays closed')
    answer('OK')
    changed=expect('commit',1,100)
    time.sleep(2)
    check(not windows_called(NAME),'closed after OK')
    if mode=='idle':check(any('idle committed' in x for x in lines()),'ran delayed idle hook')
    if changed:
        mark('undo-press')
        press('Ctrl+Z')
        expect('undo',0,30)
        check(EFFECT in layers(),'undo kept the effect')
        mark('redo-press')
        press('Ctrl+Shift+Z')
        expect('redo',1,30)
    else:
        check(False,'commit did not reach viewer, cannot verify undo')
    save=out/'test.bae'
    mark('save')
    print('save',d.script('app.project.save(new File('+json.dumps(save.as_posix())+')); 1')[:300])
    until(lambda:save.exists() and save.stat().st_size>500,80,'saved')
    mark('saved')
    time.sleep(2)
    print('saved bytes',save.stat().st_size,flush=True)
    check(not windows_called(NAME),'closed after save')
    end()
    run('reopen',save)
    expect('reopened',1,90)
    check(EFFECT in layers(),'effect on reopened layer')
    time.sleep(2)
    check(not windows_called(NAME),'closed on reopen')
    allsaid=lines()
    def pids(end):return {s.split()[0] for s in allsaid if s.endswith(' '+end)}
    check(pids('OK') and pids('render 1')-pids('OK'),'renderer in another process')
    if mode=='40':check(pids('restored 1 bytes 41943040')-pids('OK'),'40 MiB path and tail read in another process')
    check(len([s for s in allsaid if s.endswith(' OK')])==len([s for s in allsaid if s.endswith(' Cancel')])==1,'one answer of each')
    print('RESULT failed:',results.failed,flush=True)
    return 1 if results.failed else 0
try:sys.exit(main())
finally:
    if 'bae' in globals() and bae.process.poll() is None:
        bae.shot('end')
        end()
