from pathlib import Path
import os,sys,time
from bae_window import Bae,until,HOME_NEW_PROJECT
from use_mouse import Mouse,press
from change_scale import scale
from own_folders import plug_in,SCENE
exe=Path(sys.argv[1]).resolve()
samples=Path('samples').resolve()
samples.mkdir(exist_ok=True)
os.environ.update(BAE_AEX_PLUGIN_PATH=str(samples), BAE_AEX_ONLY_PLUGIN_PATH="1")
def page(lang,installed,many=False):
    os.environ['BAE_LANG']=lang
    out=Path('result').resolve()/('many' if many else lang if installed else 'alone')
    out.mkdir(parents=True,exist_ok=True)
    b=Bae(str(exe),str(out))
    try:
        assert abs(b.scale()-1.25)<.01
        b.front()
        assert until(b.endpoint,90,'endpoint')
        time.sleep(6)
        d=Mouse(b,str(out/'unused.png'))
        d.hand.click(b.at_points(HOME_NEW_PROJECT))
        time.sleep(3)
        b.prepared(140)
        b.front()
        if installed and lang=='zh' and not many:
            print(d.script(SCENE),flush=True)
            print(d.script('var k=app.project.activeItem.layer(1); k.selected=true; k.property("ADBE Effect Parade").addProperty("CC Light Sweep").name;'),flush=True)
            time.sleep(3)
            if not d.rects('使用效果词库译文'): press('F3')
            time.sleep(2)
        press('Ctrl+Alt+;')
        title='插件翻译' if lang=='zh' else 'Appearance'
        assert until(lambda:d.rects('^'+title+'$'),30,'Preferences')
        def click(text):
            d.hand.click(d.middle('^'+text+'$'))
            time.sleep(.8)
        click(title)
        if lang=='zh':
            assert until(lambda:d.rects('^CC$'),15,'CC')
            if installed:
                if not until(lambda:d.rects('^Boris FX · Sapphire$'),5,None):
                    click("外观")
                    time.sleep(4)
                    click(title)
                assert until(lambda:d.rects('^Boris FX · Sapphire$'),15,'Boris FX')
            else: assert not d.rects('^Boris FX · Sapphire$')
        else: assert not d.rects('^(Plugin Translation|插件翻译)$')
        d.hand.go((155,735));time.sleep(2)
        b.shot('settings')
        if many:
            d.hand.wheel((950,524),-28)
            time.sleep(2.6)
            d.hand.go((155,735))
            time.sleep(.8)
            b.shot('scrolled')
            assert len(d.rects('^其他插件$'))==1
            assert not d.rects('^(Aster|Fern|Juniper)$')
        elif installed and lang=='zh':
            for state,stem in [('全部中文','all-chinese'),('全部原文','all-original')]:
                click(state)
                d.hand.go((155,735));time.sleep(2)
                b.shot(stem)
                click('确定')
                time.sleep(3)
                d.hand.go((850,740));time.sleep(1)
                b.shot(stem+'-controls')
                print(stem,[r[0] for r in d.panels.read() if r[1]<460 and r[2]<710][:45],flush=True)
                press('Ctrl+Alt+;')
                assert until(lambda:d.rects('^插件翻译$'),30,'reopen')
                click('插件翻译')
            click('全部中文')
            click('CC')
            click('确定')
            time.sleep(2)
            press('Ctrl+Alt+;')
            assert until(lambda:d.rects('^插件翻译$'),30,'Reopen')
            click('插件翻译')
            d.hand.go((155,735));time.sleep(2)
            b.shot('reopened')
    except Exception:
        b.shot('failure')
        if 'd' in locals(): print([n[0] for n in d.panels.read() if 180<n[2]<900 and n[1]>300][:110],flush=True)
        raise
    finally:
        if b.process.poll() is None: b.process.kill();b.process.wait(timeout=20)
        b.log.close()
import traceback
errors=[]
def capture(*args):
    try: page(*args)
    except Exception:
        traceback.print_exc()
        errors.append(args)
original=scale()
try:
    scale(125); time.sleep(3)
    capture('zh',False)
    for name in ['S_Glow','BCC Titles','Trapcode Form','Deep Glow','Twixtor','Optical Flares']:
        plug_in(name,(230,40,200),str(samples/(name+'.aex')))
    capture('zh',True)
    capture('en',True)
    import own_folders
    folder=Path('samples-src').resolve()
    folder.mkdir(exist_ok=True)
    src=Path(own_folders.HERE)/'test_plug_in.rs'
    code=src.read_text(encoding="utf-8")
    own_folders.HERE=str(folder)
    for name,group in [('Aster','Distort'),('Fern','Blur & Sharpen'),('Juniper','Distort')]+[(f'Sample {i}',f'Studio {i:02}') for i in range(1,28)]:
        (folder/src.name).write_text(code.replace('BAE Test',group),encoding='utf-8')
        plug_in(name,(230,40,200),str(samples/(name+'.aex')))
    capture('zh',True,True)
finally: scale(original)
assert not errors,errors
