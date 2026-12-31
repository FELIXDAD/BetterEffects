from pathlib import Path
import os,re,sys,time,traceback,subprocess
from bae_window import Bae, until, HOME_NEW_PROJECT
from use_mouse import Mouse,press,middle
from own_folders import plug_in,put,PANEL,SCENE
exe=Path(sys.argv[1]).resolve()
os.environ['BAE_LANG']='zh'
out=Path('result/zh').resolve()
home=out/'home'
(home/'config').mkdir(parents=True,exist_ok=True)
import own_folders
fixture=Path(own_folders.HERE)/'test_plug_in.rs'
copy=out/'source'
copy.mkdir(parents=True,exist_ok=True)
(copy/fixture.name).write_text(fixture.read_text(encoding="utf-8").replace("PARAMS => unsafe { (*answer).params = 1 },",Path("labels.rs").read_text()),encoding="utf-8")
own_folders.HERE=str(copy)
import json
libs=[Path(f) for line in Path('fixture-build.jsonl').read_text(encoding='utf-8').splitlines() for f in json.loads(line).get('filenames',[]) if f.endswith('.rlib') and 'after_effects_sys' in f]
print('sys paths',libs,flush=True)
prepared=False
try:
    lib=libs[0].resolve()
    src=(copy/fixture.name).read_text(encoding="utf-8")
    for n,cat in [('S_Glow','Boris FX'),('Aster Sample','Aster')]:
        (copy/fixture.name).write_text(src.replace('BAE Test',cat),encoding='utf-8')
        plug_in(n,(42,84,118),str(exe.parent/'Plug-ins'/(n+'.aex')),'--extern','after_effects_sys='+str(lib),'-L','dependency='+str(lib.parent),'-L','dependency='+str(lib.parent/'deps'),'-C','target-feature=+crt-static','-C','link-arg=/NODEFAULTLIB:libucrt.lib','-C','link-arg=/DEFAULTLIB:ucrt.lib')
    prepared=True
except Exception:
    traceback.print_exc()
own_folders.HERE=str(fixture.parent)
assert prepared
assert not (home/'config'/'preferences.json').exists()
b=Bae(str(exe),str(out),home=str(home))
try:
    assert until(b.endpoint,90,'endpoint')
    b.front()
    d=Mouse(b,str(out/'unused.png'))
    time.sleep(6)
    d.hand.click(b.at_points(HOME_NEW_PROJECT))
    time.sleep(3)
    b.prepared(140); b.front()
    print(d.script(SCENE.replace('"OWN"', '"Preview"')),flush=True)
    time.sleep(4)
    for name in ['S_Glow','Aster Sample']:
        code='var k=app.project.activeItem.layer(1); k.selected=true; var g=k.property("ADBE Effect Parade"); if(g.numProperties)g.property(1).remove(); var e=g.addProperty("'+name+'"); e.name;'
        print(d.script(code),flush=True)
        time.sleep(2)
        for _ in range(2):
            if d.rects("使用效果词库译文"): break
            press("F3")
            if until(lambda:d.rects("使用效果词库译文"),8,None): break
        d.hand.go((880,490))
        time.sleep(10)
        b.shot(name)
        if name=='S_Glow':
            d.menu(r"效果(?:[(]T[)])?","Boris FX")
            assert until(lambda:any(n[0].split(chr(9))[0]=="S_Glow" for w in d.menus() for n in d.inside(w)),10,"S_Glow")
            time.sleep(1.5)
            b.shot("vendor")
            for _ in range(3):
                if not d.menus(): break
                press('Esc'); time.sleep(.65)
finally:
    if b.process.poll() is None: b.process.kill();b.process.wait(timeout=20)
    b.log.close()
