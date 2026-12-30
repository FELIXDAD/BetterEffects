"""A self-made effect advertising an on-demand Window command, in a real BAE window."""
import os, shutil, sys, time
from pathlib import Path
from PIL import Image
root=Path.cwd()
sys.path.insert(0,str(root/'tools/windows'))
from bae_window import K, U, W, click, press, start, until
from plugin_menus import Mouse, COMMAND, SETTINGS, in_the_menus, windows_called, said_in
from plugin_windows import Names
out=root/'results'/'own-menu'
plugins=out/'plug-ins'
plugins.mkdir(parents=True)
plugin=plugins/'menus.aex'
shutil.copyfile(root/'target/debug/examples/stays.dll',plugin)
def text(s):
    data=bytes([len(s)])+s.encode()
    return data+bytes(-len(data)%4)
parts=[(b'kind',b'TKFe'),(b'name',text('Menu Effect')),(b'catg',text('Test')),
       (b'8664',b'EffectMain\0\0'),(b'eVER',(1<<19).to_bytes(4,'little')),(b'eMNA',text('Test Effect Menu'))]
resource=b'\1\0'+bytes(4)+len(parts).to_bytes(4,'little')
for key,data in parts:
    resource+=b'MIB8'+key[::-1]+bytes(4)+len(data).to_bytes(4,'little')+data
update=K.BeginUpdateResourceW(str(plugin),False)
assert update and K.UpdateResourceW(update,'PIPL',16000,1033,resource,len(resource))
assert K.EndUpdateResourceW(update,False)
kit=root/'measured'/'menus'
picture=out/'input.png'
Image.new('RGB',(100,80),(30,70,210)).save(picture)
log=out/'menu.log'
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(plugins),BAE_TEST_STAYS=str(log),
                   BAE_TEST_STAYS_COMMAND='1',BAE_AEX_RUNNER=str(kit/'bae-aex-runner.exe'))
bae=start(kit/'bae.exe',str(out),SETTINGS)
try:
    new=Names(bae.window).find('New project') or Names(bae.window).find('新建项目')
    if new: click(*new[1]); time.sleep(2)
    assert not in_the_menus(bae.window)
    reply=bae.tool('script_run',source="""var c = app.project.items.addComp("Own", 640, 360, 1, 2, 30);
var l = c.layers.addSolid([0.3,0.2,0.7],"A",640,360,1);
l.property("ADBE Effect Parade").addProperty("Test Effect Menu");
c.openInViewer(); "effect added";""")
    print(reply[:260],flush=True)
    assert 'effect added' in reply
    assert until(lambda: in_the_menus(bae.window),75,None)==('Window',False,True)
    assert not windows_called('BaeTestStays')
    mouse=Mouse(bae,str(picture))
    bae.shot('effect')
    seen=None
    for attempt in (1,2):
        bae.front()
        mouse.menu('Window',COMMAND)
        until(lambda:said_in(log).count('command')==attempt,45,'effect command')
        found=until(lambda:windows_called('BaeTestStays'),30,'own window')
        assert len(found)==1 and (seen is None or found[0]==seen)
        seen=found[0]
        until(lambda:U.GetForegroundWindow()==seen,10,'window in front')
        bae.shot('attempt-'+str(attempt))
        print(attempt,said_in(log),flush=True)
    assert bae.process.poll() is None
finally:
    print('effect commands',said_in(log))
    if bae.process.poll() is None: bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
