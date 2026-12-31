"""Check the real notice, cancellation, disposal and a subsequent render."""
import os, shutil, sys, time
from pathlib import Path
root = Path.cwd()
sys.path.insert(0,str(root/'tools/windows'))
from bae_window import click, start, until
from plugin_windows import Names
out=root/'results/ui-progress'
plugins=out/'plug-ins'
plugins.mkdir(parents=True)
shutil.copyfile(root/'measured/progress.dll',plugins/'window_answers.aex')
from plugin_menus import K
plugin=plugins/'window_answers.aex'
def text(s):
    data=bytes([len(s)])+s.encode()
    return data+bytes(-len(data)%4)
parts=[(b'kind',b'TKFe'),(b'name',text('Window Answers')),(b'catg',text('Test')),
       (b'8664',b'EffectMain\0\0'),(b'eVER',(1<<19).to_bytes(4,'little')),(b'eMNA',text('BAE Window Answers'))]
resource=b'\1\0'+bytes(4)+len(parts).to_bytes(4,'little')
for key,data in parts:
    resource+=b'MIB8'+key[::-1]+bytes(4)+len(data).to_bytes(4,'little')+data
update=K.BeginUpdateResourceW(str(plugin),False)
assert update and K.UpdateResourceW(update,'PIPL',16000,1033,resource,len(resource))
assert K.EndUpdateResourceW(update,False)
kit=root/'measured/stack'
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(plugins),BAE_TEST_PROGRESS='1',BAE_AEX_TIMING='1',BAE_AEX_RUNNER=str(kit/'bae-aex-runner.exe'),HOME=str(out/'account'))
(out/'account').mkdir()
bae=start(kit/'bae.exe',str(out),{'previews.cache_frames_when_idle':False})
def log():
    return Path(bae.log.name).read_text(encoding="utf-8",errors="replace")
def draws(): return log().count('timing: RENDER ')
try:
    labels=Names(bae.window)
    new=labels.find('New project') or labels.find('新建项目')
    if new: click(*new[1]); time.sleep(2)
    reply=bae.tool('script_run',source="""var c = app.project.items.addComp("Analysis sample", 320, 180, 1, 4, 25);
var l = c.layers.addSolid([0.85,0.2,0.1],"Input",320,180,1);
l.property("Rotation").setValueAtTime(0,0);
l.property("Rotation").setValueAtTime(1,90);
l.property("ADBE Effect Parade").addProperty("BAE Window Answers");
c.openInViewer(); "scene ready";""")
    print(reply[:260],flush=True)
    assert 'scene ready' in reply
    shown=until(lambda: labels.find('Analysis  50%') or labels.find('Analysis 50%'),25,"analysis halfway")
    print('progress visible',shown,flush=True)
    cancel=until(lambda:labels.find('Cancel',True) or labels.find('取消',True),5,'cancel link')
    bae.shot('halfway')
    click(*cancel[1])
    until(lambda:'analysis cancelled, disposed, restarted' in log() and draws()>0,12,'cancelled and disposed')
    until(lambda: not labels.find('50%') or not any('Analysis' in s and '%' in s for s in labels.all()),4,'notice gone')
    count=draws()
    reply=bae.tool('script_run',source='app.project.activeItem.time=0.32; "new frame";')
    assert 'new frame' in reply
    until(lambda:draws()>count,15,'next render')
    time.sleep(.5)
    assert not any('Analysis' in s and '%' in s for s in labels.all())
    bae.shot('recovered')
    assert bae.process.poll() is None
    print('cancelled, disposed, restarted and drew again',draws(),flush=True)
except Exception:
    bae.shot('error')
    print([s for s in labels.all() if 'Analysis' in s or 'Cancel' in s or '取消' in s or '%' in s])
    print([s for s in log().splitlines() if 'analysis' in s or 'RENDER' in s or 'callback not' in s][-18:])
    raise
finally:
    if bae.process.poll() is None: bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
