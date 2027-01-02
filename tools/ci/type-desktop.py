"""Type into the gap in an existing title, not a new text layer. Windows CI only."""
import json, os, sys, time
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS')=='true' and sys.platform=='win32'
sys.path.insert(0,str(Path("tools/windows").resolve()))
from seal_ui import Desktop, mid
from bae_window import write
from PIL import Image,ImageChops
out=Path('text-proof').resolve()
w=Desktop(Path(os.environ["RUNNER_TEMP"])/'market-pair'/'narrow'/'bae.exe',out)
record={}
def sample(name):
    w.shot(name)
    im=Image.open(out/(name+'.png')).convert('RGB')
    width,height=im.size
    x,y=int(width*.215),int(height*.105)
    r,g,b=im.crop((x,y,int(width*.725),int(height*.61))).split()
    def bounds(a):
        mask=a.point(lambda n:255 if n>140 else 0)
        box=mask.getbbox()
        if not box or sum(mask.histogram()[1:])<45:return None
        return [box[0]+x,box[1]+y,box[2]+x,box[3]+y]
    red=bounds(ImageChops.subtract(r,ImageChops.lighter(g,b)))
    yellow=bounds(ImageChops.subtract(ImageChops.darker(r,g),b))
    print(name, red, yellow,flush=True)
    record[name]=dict(red=red,yellow=yellow)
    return red,yellow
try:
    w.scene('l.position.setValue([220,262]);l.selected=false;var t=c.layers.addText("W   W");t.name="Title";'
            'var p=t.property("ADBE Text Properties").property("ADBE Text Document");'
            'var v=p.value;v.fontSize=44;v.fillColor=[1,1,0];p.setValue(v);'
            't.position.setValue([254,147]);t.selected=true;')
    w.rows()
    time.sleep(2)
    w.tap("^Layer 1 .*Title”$")
    if w.find("^Horizontal Type Tool"):w.tap("^Horizontal Type Tool")
    else:w.key("Ctrl+T")
    time.sleep(2)
    before,glyph=sample('before')
    assert before and glyph
    w.click(mid(glyph))
    time.sleep(.8)
    sample("entry")
    write('W'*200)
    time.sleep(3)
    during,_=sample('during')
    w.key('Ctrl+Enter')
    time.sleep(2)
    after,_=sample('committed')
    state=w.js('var c=app.project.activeItem;var s=c.layer(1).property("ADBE Text Properties").property("ADBE Text Document").value.text;'
               'c.numLayers+"|"+s.length+"|"+s.split("W").length;')
    print('layers, characters, W count plus one:',state,flush=True)
    record["state"]=state
    assert state=='2|205|203',state
    assert before==during==after,(before,during,after)
finally:
    (out/"observations.json").write_text(json.dumps(record))
    w.stop(graceful=True)
