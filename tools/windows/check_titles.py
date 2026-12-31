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
names=['Flow','Motion','Colors','Saber','Deep Glow','Optical Flares']
for idx,name in enumerate(names):
    plug_in(name,(42,84,118),str(exe.parent/'Plug-ins'/(name+'.aex')))
    put(str(exe.parent/'Scripts'/'ScriptUI Panels'/(name+'.jsx')),PANEL)
    root=home/'data'/'CEP'/'extensions'/('sample.'+str(idx))
    put(str(root/'index.html'),'<p>Sample</p>')
    put(str(root/'CSXS'/'manifest.xml'),f"""<ExtensionManifest ExtensionBundleId="sample.{idx}" ExtensionBundleVersion="1.0">
    <ExtensionList><Extension Id="sample.{idx}.panel"/></ExtensionList>
    <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[18.0,99.9]"/></HostList></ExecutionEnvironment>
    <DispatchInfoList><Extension Id="sample.{idx}.panel"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>{name}</Menu></UI></DispatchInfo></Extension></DispatchInfoList></ExtensionManifest>""")
helper=next(json.loads(line)['executable'] for line in Path('fixture-cep.jsonl').read_text(encoding='utf-8').splitlines() if json.loads(line).get('target',{}).get('name')=='fixture' and json.loads(line).get('executable'))
subprocess.run([helper,*[str(home/'data'/'CEP'/'extensions'/('sample.'+str(i))) for i in range(len(names))]],check=True)
assert not (home/'config'/'preferences.json').exists()
b=Bae(str(exe),str(out),home=str(home))
issues=[]
try:
    assert until(b.endpoint,90,'endpoint')
    b.front()
    d=Mouse(b,str(out/'unused.png'))
    time.sleep(6)
    def accept_defaults():
        if d.rects('^开始使用$'):
            d.hand.click(d.middle('^开始使用$'))
            time.sleep(2)
    accept_defaults()
    d.hand.click(b.at_points(HOME_NEW_PROJECT))
    time.sleep(3)
    accept_defaults()
    b.prepared(140);b.front()
    accept_defaults()
    print(d.script(SCENE.replace('"OWN"', '"Preview"')),flush=True)
    time.sleep(4)
    def close():
        for _ in range(3):
            if not d.menus(): break
            press('Esc'); time.sleep(.6)
    def shot(name):
        time.sleep(1.7)
        b.shot(name)
    def check(name,work):
        try: work()
        except Exception:
            traceback.print_exc()
            issues.append(name)
            b.shot('fail-'+name)
            print([n[0] for n in d.panels.read() if re.search('绘画|流量|Flow|Motion|Colors|窗口|效果|画笔',n[0])][:35],flush=True)
        finally: close()
    def paint():
        if not d.rects('^流量'): d.menu('窗口','绘画')
        time.sleep(2)
        brush=d.rects('^画笔工具')
        if brush: d.hand.click(middle(brush[0]))
        d.hand.go((880,485))
        shot('paint')
    def panel(n):
        d.menu('窗口',n+'.jsx')
        time.sleep(2)
        assert until(lambda:d.rects('^The panel is open$') or d.rects('^'+n+'( ·|$)'),14,'tab')
        d.hand.go((900,480))
        shot(n)
    def submenu(menu,item):
        d.menu(menu,item)
        time.sleep(2)
        rows=[n[0].split('\t')[0] for w in d.menus() for n in d.inside(w)]
        print(item,rows,flush=True)
        shot(item)
        assert set(names)<=set(rows)
    def dictionary(name,expected,original=False):
            code='var k=app.project.activeItem.layer(1); k.selected=true; var g=k.property("ADBE Effect Parade"); if(g.numProperties)g.property(1).remove(); var e=g.addProperty("'+name+'"); e.name;'
            print(name,d.script(code),flush=True)
            toggle='使用效果词库译文'
            time.sleep(2)
            for _ in range(2):
                if d.rects(toggle): break
                press('F3')
                if until(lambda:d.rects(toggle),8,None): break
            assert d.rects(toggle),'language switch'
            d.hand.go((880,490))
            shot(name+('-before-toggle' if original else '-default'))
            for title in expected:
                if not d.rects(title): issues.append('caption '+title)
            print([n[0] for n in d.panels.read() if n[1]<450 and n[2]<710][:45],flush=True)
            if not original: return
            d.hand.click(middle(d.rects(toggle)[0]))
            d.hand.go((880,490))
            shot(name+'-en')
            print([n[0] for n in d.panels.read() if n[1]<450 and n[2]<710][:45],flush=True)
            if not d.rects('Glow Width'): issues.append('source Glow Width')
            d.hand.click(middle(d.rects(toggle)[0]))
            time.sleep(1.5)
    if prepared:
        check('glow',lambda:dictionary('S_Glow',['亮度','发光宽度','保存预设']))
        check('vendor',lambda:(d.menu('效果','Boris FX'),shot('vendor')))
        check('effects',lambda:submenu('效果','BAE Test'))
        check('other',lambda:dictionary('Aster Sample',['不透明度','Flow','Screen','随机植入']))
    else: issues.append('source')
    check('cc',lambda:dictionary('CC Light Sweep',['Width']))
    if prepared: check('toggle',lambda:dictionary('S_Glow',['发光宽度'],True))
    check('paint',paint)
    check('window-only',lambda:(d.menu('窗口'), shot('window')))
    for n in names[:3]: check(n,lambda:panel(n))
    check('window',lambda:submenu('窗口','扩展'))
except Exception:
    b.shot('first-run')
    traceback.print_exc()
    issues.append('first-run')
finally:
    if b.process.poll() is None:
        b.process.kill();b.process.wait(timeout=20)
    b.log.close()

os.environ["BAE_LANG"]="en"
out=Path("result/en").resolve()
out.mkdir(parents=True,exist_ok=True)
b=Bae(str(exe),str(out))
try:
    assert until(b.endpoint,90,"endpoint")
    b.front()
    d=Mouse(b,str(out/"unused.png"))
    time.sleep(6)
    d.hand.click(b.at_points(HOME_NEW_PROJECT))
    time.sleep(3)
    b.prepared(140)
    b.front()
    print(d.script(SCENE.replace('"OWN"', '"Preview"')),flush=True)
    time.sleep(4)
    print(d.script('var k=app.project.activeItem.layer(1); k.selected=true; var g=k.property("ADBE Effect Parade"); g.addProperty("S_Glow").name;'),flush=True)
    time.sleep(3)
    for _ in range(2):
        if d.rects("Glow Width"): break
        press("F3")
        if until(lambda:d.rects("Glow Width"),8,None): break
    d.hand.go((880,490))
    time.sleep(2)
    b.shot("S_Glow")
    print([n[0] for n in d.panels.read() if n[1]<450 and n[2]<710][:45],flush=True)
    if not d.rects("Glow Width"): issues.append("English Glow Width")
    if d.rects("Use effect translations"): issues.append("English translation switch")
    d.menu('Effect','Boris FX')
    time.sleep(2)
    b.shot("vendor")
finally:
    if b.process.poll() is None: b.process.kill();b.process.wait(timeout=20)
    b.log.close()
assert not issues,issues
