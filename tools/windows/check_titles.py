from pathlib import Path
import os,re,sys,time,traceback
from bae_window import Bae, until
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
libs=sorted(exe.parent.rglob('*after_effects_sys*.rlib'),key=lambda f:f.stat().st_mtime,reverse=True)
print('sys paths',libs,flush=True)
prepared=False
try:
    lib=libs[0]
    for n in ('S_Glow','Aster Sample'):
        plug_in(n,(230,40,200),str(exe.parent/'Plug-ins'/(n+'.aex')),'--extern','after_effects_sys='+str(lib),'-L','dependency='+str(lib.parent))
    prepared=True
except Exception:
    traceback.print_exc()
own_folders.HERE=str(fixture.parent)
names=['Flow','Motion','Colors']
for name in names:
    plug_in(name,(230,40,200),str(exe.parent/'Plug-ins'/(name+'.aex')))
    put(str(exe.parent/'Scripts'/'ScriptUI Panels'/(name+'.jsx')),PANEL)
    root=home/'data'/'CEP'/'extensions'/('sample.'+name)
    put(str(root/'index.html'),'<p>Sample</p>')
    put(str(root/'CSXS'/'manifest.xml'),f"""<ExtensionManifest ExtensionBundleId="sample.{name}" ExtensionBundleVersion="1.0">
    <ExtensionList><Extension Id="sample.{name}.panel"/></ExtensionList>
    <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[18.0,99.9]"/></HostList></ExecutionEnvironment>
    <DispatchInfoList><Extension Id="sample.{name}.panel"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>{name}</Menu></UI></DispatchInfo></Extension></DispatchInfoList></ExtensionManifest>""")
b=Bae(str(exe),str(out),{'startup_repair.enable_home_screen':False,'memory_cpu.performance_level_asked':True,'previews.cache_frames_when_idle':False},home=str(home))
issues=[]
try:
    assert until(b.endpoint,90,'endpoint')
    b.front();b.prepared(180);b.front()
    d=Mouse(b,str(out/'unused.png'))
    print(d.script(SCENE),flush=True)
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
        assert until(lambda:d.rects('^'+n+'( ·|$)'),14,'tab')
        d.hand.go((900,480))
        shot(n)
    def submenu(menu,item):
        d.menu(menu,item)
        time.sleep(2)
        rows=[n[0].split('\t')[0] for w in d.menus() for n in d.inside(w)]
        print(item,rows,flush=True)
        shot(item)
        assert set(names)<=set(rows)
    def dictionaries():
        for name,caption in [('S_Glow','Glow Width'),('Aster Sample','Random Seed')]:
            code='var k=app.project.activeItem.layer(1); k.selected=true; var g=k.property("ADBE Effect Parade"); if(g.numProperties)g.property(1).remove(); var e=g.addProperty("'+name+'"); e.name;'
            print(name,d.script(code),flush=True)
            toggle='使用效果词库译文'
            time.sleep(2)
            if not d.rects(toggle): press('F3')
            assert until(lambda:d.rects(toggle),15,'language switch')
            d.hand.go((880,490))
            shot(name+'-chinese')
            print([n[0] for n in d.panels.read() if n[1]<450 and n[2]<710][:45],flush=True)
            d.hand.click(middle(d.rects(toggle)[0]))
            d.hand.go((880,490))
            shot(name+'-en')
            print([n[0] for n in d.panels.read() if n[1]<450 and n[2]<710][:45],flush=True)
            if not d.rects(caption): issues.append('source '+caption)
            d.hand.click(middle(d.rects(toggle)[0]))
            time.sleep(1.5)
    if prepared: check('dictionaries',dictionaries)
    else: issues.append('source')
    check('paint',paint)
    for n in names: check(n,lambda:panel(n))
    check('window',lambda:submenu('窗口','扩展'))
    check('effects',lambda:submenu('效果','BAE Test'))
    assert not issues,issues
finally:
    if b.process.poll() is None:
        b.process.kill();b.process.wait(timeout=20)
    b.log.close()
