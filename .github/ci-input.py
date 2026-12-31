"""A handle owned by the layer in the corner, painted over the layer beneath it."""
import os, shutil, sys, time
from pathlib import Path
from PIL import Image, ImageGrab, ImageChops
root=Path.cwd()
sys.path.insert(0,str(root/'tools/windows'))
from bae_window import click, start, until
from plugin_windows import Names
from press_keys import press
from use_mouse import Mouse, picked
case=sys.argv[1]
assert case in ['keys','handled']
out=root/'results'/('ui-'+case)
plugins=out/'plug-ins'
plugins.mkdir(parents=True)
shutil.copyfile(root/'target/debug/examples/input_probe.dll',plugins/'input_probe.aex')
kit=root/'measured'/'stack'
picture=out/'input.png'
Image.new('RGB',(100,80),(30,70,210)).save(picture)
log=out/'requests.txt'
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(plugins),BAE_INPUT_LOG=str(log),
                   BAE_AEX_RUNNER=str(kit/'bae-aex-runner.exe'))
def marker():
    r,g,b=ImageGrab.grab().convert('RGB').split()
    mask=ImageChops.multiply(r.point(lambda x:255 if x>240 else 0),g.point(lambda x:255 if x<35 else 0))
    mask=ImageChops.multiply(mask,b.point(lambda x:255 if x>200 else 0))
    rect=mask.getbbox()
    if not rect: return None
    a,b,c,d=rect
    return ((a+c)//2,(b+d)//2) if 9<c-a<150 and 9<d-b<150 else None
def records():
    return log.read_text().splitlines() if log.exists() else []
bae=start(kit/'bae.exe',str(out),{'previews.cache_frames_when_idle':False})
try:
    new=Names(bae.window).find('New project') or Names(bae.window).find('新建项目')
    if new: click(*new[1]); time.sleep(2)
    d=Mouse(bae,str(picture))
    reply=bae.tool('script_run',source="""var c = app.project.items.addComp("MOUSE", 720, 480, 1, 4, 25);
c.layers.addSolid([0.1,0.5,0.25],"Target",720,480,1);
var l = c.layers.addSolid([0.2,0.1,0.9],"Owner",120,80,1);
l.property("Transform").property("Position").setValue([110,90]);
l.property("ADBE Effect Parade").addProperty("BAE Touch Input");
c.openInViewer(); "effect added";""")
    print(reply[:260],flush=True)
    assert 'effect added' in reply
    d.ready(picked("Owner")+'; c.layer("Owner").property("Effects").property(1).selected=true')
    bae.shot('before-focus')
    print('comp tabs',[n for n in d.panels.read() if 'MOUSE' in n[0]],flush=True)
    d.hand.click(d.middle("^Composition MOUSE$"))
    d.settle()
    pos=until(marker,25,None)
    bae.shot('handle')
    assert pos,'the handle was not visible'
    print('handle',pos,flush=True)
    def selected():
        return d.script('var c=app.project.activeItem; c.selectedLayers.length?c.selectedLayers[0].name:"none";')
    print('before',selected(),flush=True)
    if case=='handled':
        for take,what,layer in [(True,'took click','Owner'),(False,'did not take click','Target')]:
            control=log.with_suffix('.take')
            if take: control.touch()
            else: control.unlink()
            d.hand.go(pos)
            d.hand.press()
            try:
                until(lambda:what in records(),10,what)
                time.sleep(.45)
            finally: d.hand.release()
            d.settle()
            bae.shot('click-'+layer)
            after=selected()
            print(what,after,flush=True)
            assert layer in after
    else:
        # Ctrl+Alt+Shift+Y creates a null layer. Shift+Y has no default binding.
        press('Shift+Y')
        expected='key '+str(0x80000000+ord('Y'))
        until(lambda:expected in records(),12,'unbound key')
        press('Space')
        time.sleep(1.0)
        bae.shot('playback')
        press('Space')
        d.settle()
        assert 'key 1' not in records(),records()
        assert records().count(expected)==1
    assert bae.process.poll() is None
finally:
    print('input',records())
    if bae.process.poll() is None: bae.shot('last')
    print([s[-185:] for s in Path(bae.log.name).read_text(encoding="utf-8",errors="replace").splitlines() if 'Touch Input' in s or 'plugin error' in s or 'aex-runner:' in s][-18:])
    if bae.process.poll() is None: bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
