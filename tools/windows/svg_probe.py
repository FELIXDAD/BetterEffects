"""Use Import File and the existing viewer for each SVG."""
import os,sys,time
from pathlib import Path
from bae_window import Bae, CTRL, ENTER, HOME_NEW_PROJECT, click, press, until, write

os.environ["BAE_LANG"]="zh"
folder=Path("evidence/svg").resolve()
folder.mkdir(exist_ok=True,parents=True)
bae=Bae(os.path.abspath(sys.argv[1]),str(folder))
try:
    assert until(bae.endpoint,60,"endpoint")
    time.sleep(6)
    bae.front()
    click(*bae.at_points(HOME_NEW_PROJECT))
    time.sleep(6)
    for index,name in enumerate(["inkscape","figma","illustrator"]):
        before=set(bae.comps())
        press(CTRL,ord("I"))
        assert until(bae.dialog,30,"Import File")
        time.sleep(2)
        write(str(Path("native",name+".svg").resolve()))
        time.sleep(1)
        press(ENTER)
        assert until(lambda:not bae.dialog(),30,"closed picker")
        found=until(lambda:set(bae.comps())-before,60,"new composition")
        print(name,found,bae.layers(),flush=True)
        assert found and len(bae.layers())>index
        print(bae.tool("script_run", source='var readSVG="";for(var j=1;j<=app.project.numItems;j++){var cc=app.project.item(j);if(cc instanceof CompItem && cc.name.toLowerCase().indexOf("'+name+'")>=0){cc.openInViewer(); readSVG=cc.name+" "+cc.width+"x"+cc.height;break;}}readSVG;')[:160],flush=True)
        if not index:
            bae.prepared(70)
        time.sleep(7)
        bae.shot(name)
finally:
    bae.process.kill()
    bae.process.wait(20)
    bae.log.close()
