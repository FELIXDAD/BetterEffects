"""Use only on a disposable Actions desktop. Never modify a source capture."""
import json, os, sys, time, subprocess, traceback
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS') == 'true'
from seal_ui import Desktop, MAC, wait, mid
from seal_dialogs import click_menu
out = Path('result').resolve()
out.mkdir(exist_ok=True)
if MAC:
    from seal_ui import apple
    helper = out / 'seal-ax'
    subprocess.run(['swiftc','tools/windows/seal_mac.swift','-o',helper],check=True)
    subprocess.run([helper,'resolution','normal'],check=True)
    os.environ['SEAL_AX'] = str(helper)
else:
    from seal_014 import resolution
    from change_scale import scale
    resolution(2560,1440)
    if scale()!=100: scale(100)
    time.sleep(2)
desk=Desktop(Path(sys.argv[1]).resolve(),out)
def send(chord):
    if MAC:
        apple.ours()
        apple.osa(apple.EVENTS + 'key(%d,0);'%{'E':14,'F3':99,'/':44}[chord])
        time.sleep(.65)
    else: desk.key(chord)
def scene():
    desk.open()
    if MAC:
        print('Work and screen',subprocess.check_output([os.environ['SEAL_AX'],'screen',str(desk.app.process.pid)]))
    else:
        assert desk.app.scale()==1
    # Alternating single-pixel bars from solid layers beside the selected layer.
    print(desk.js("""
    var c=app.project.items.addComp("Interface",320,180,1,6,25);
    c.openInViewer();
    var base=c.layers.addSolid([0.04,0.12,0.23],"Backdrop",320,180,1);
    var mark=c.layers.addSolid([0.04,0.6,0.7],"Band",224,52,1);
    for (var i=0;i<8;i++){
        var tick=c.layers.addSolid([1,1,1],"Pixel "+i,1,40,1);
        tick.position.setValue([30.5+i*2,90]);
    }
    var l=c.layers.addSolid([1,0.6,0.1],"Accent",72,72,1);
    var fx=l.property("ADBE Effect Parade");
    fx.addProperty("ADBE Fill");
    fx.addProperty("ADBE Gaussian Blur 2");
    fx.addProperty("ADBE Tint");
    fx.addProperty("ADBE Drop Shadow");
    for(var j=1;j<=c.numLayers;j++) c.layer(j).selected=(j==1);
    fx.numProperties;"""),flush=True)
    time.sleep(2)
    tabs=desk.find('^Timeline .*Panel Menu')
    if tabs:
        x,y=mid(tabs[0])
        desk.click((tabs[0][0]-12,y))
    send('E')
    send('F3')
    time.sleep(2)
    print('UI', [row for row in desk.rows() if any(n in row[0] for n in ('Panel Menu','Tint','Shadow','Fill','Blur','100%'))][:32],flush=True)

def choice(level):
    if MAC:
        click_menu(desk,'BAE/Settings/Appearance...')
    else:
        desk.key('Ctrl+Alt+;')
        desk.tap('^Appearance$')
    label=desk.box('^Interface Size$')
    before=desk.box('^OK$')
    height=before[3]-before[1]
    y=mid(label)[1]
    field=[r for r in desk.find('^(Automatic|Interface Size|[0-9]+%)') if r[0]>=label[2]-2 and abs(mid(r)[1]-y)<8]
    desk.click(mid(field[0]) if field else (label[2]+round(height*1.25),y))
    desk.box('^175%$')
    desk.shot('menu-'+str(level))
    opts=desk.find('^'+str(level)+'%$')
    desk.click(mid(min(opts,key=lambda r:abs(mid(r)[0]-label[2]))))
    time.sleep(1.7)
    rect=desk.box('^OK$')
    print('UI SIZE',level,'before',before,'after',rect,flush=True)
    desk.shot('preferences-'+str(level))
    desk.click(mid(rect))
    wait(lambda:not desk.find('^Interface Size$'),'accepted')
    time.sleep(1.2)
    return rect[3]-rect[1]
try:
    scene()
    desk.shot("desktop-auto")
    sizes=[]
    for level in [100,125,150]:
        sizes.append(choice(level))
        desk.shot('desktop-'+str(level))
    print('OK heights',sizes,flush=True)
    assert all(abs(h-sizes[0]*z)<=2 for h,z in zip(sizes,[1,1.25,1.5]))
except Exception:
    traceback.print_exc()
    desk.shot('failure')
    if desk.app:
        (out/'controls.json').write_text(json.dumps(desk.rows(),ensure_ascii=False))
    raise
finally:
    desk.stop()
