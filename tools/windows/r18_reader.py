"""Compare stroke rendering in the released reader against its own brush commands."""
import json
import os
from pathlib import Path
import struct
import sys
import time

if os.name != 'nt' or os.getenv('GITHUB_ACTIONS') != 'true':
    raise SystemExit('Only for an unoccupied GitHub Windows runner.')

from PIL import Image
from bae_window import Bae, U, until, write
from press_keys import press

first, old, root = [Path(p).resolve() for p in sys.argv[1:]]
cases = {'Manual': 1}
scene = """
var s=app.project.items.addComp('Patch',320,180,1,1,24);
function box(n,rgb,x,y,w,h){
 var l=s.layers.addSolid(rgb,n,w,h,1,1);
 l.property('Transform').property('Position').setValue([x+w/2,y+h/2]);
}
box('field',[.04,.55,.72],0,0,320,180);
box('subject',[.82,.20,.13],38,15,192,150);
box('left',[.79,.22,.11],78,24,12,126);
box('right',[.90,.26,.17],168,32,31,104);
var m=app.project.items.addComp('Manual',320,180,1,1,24);
var q=app.project.items.addComp('Quick',320,180,1,1,24);
m.layers.add(s); q.layers.add(s); m.openInViewer(); 'ready';
"""
# Both binaries get these identical inputs through the same command as the UI.
strokes = [(18.5, [[85, 40], [85, 83], [85, 132]]),
           (-5.75, [[85, 78], [85, 102]]),
           (9.375, [[180, 59], [180, 126]]),
           (-3.1, [[180, 85], [180, 96]])]

def bits(value):
    return struct.unpack('>Q', struct.pack('>d', value))[0]

def script(app, text):
    result = app.tool('script_run', source=text)
    print(result[:360], flush=True)
    return result

def open_file(app, path):
    app.front()
    assert U.GetForegroundWindow() == app.window
    press('Ctrl+O')
    assert until(app.dialog, 45, 'file picker')
    time.sleep(2)
    write(str(path))
    time.sleep(1)
    press('Enter')
    assert until(lambda: not app.dialog(), 40, 'open dialog dismissed')
    assert until(lambda: path.name in app.tool('script_run', source="app.project.file ? app.project.file.name : ''"), 60, 'project ' + path.name)

def draw(app):
    assert 'ready' in script(app, scene)
    layers = app.layers()
    print('layers', layers, flush=True)
    for name in cases:
        layer, = [l for l in layers if l.startswith('/comps/' + name + '/layers/')]
        for radius, pts in strokes:
            result = app.tool('roto_stroke', layer=layer, time=0, radius=abs(radius),
                              points=pts, background=radius<0, manual=name=='Manual',
                              quick=name=='Quick')
            print(name, radius, result[:280], flush=True)

def values(app, folder):
    fx = json.loads(app.tool('prim_find', prim_type='Effect'))['matches']
    out = {}
    for name in cases:
        path, = [m['path'] for m in fx if m['path'].startswith('/comps/' + name + '/layers/')]
        raw = app.tool('prim_get', path=path)
        (folder/(name+'.json')).write_text(raw, encoding='utf-8')
        attrs = json.loads(raw)['attributes']
        segments = attrs['param:0000']['value']['value']
        modes = attrs['param:50010']['value']['value']
        print(folder.name, name, modes, [hex(bits(r)) for r in segments[1::6]], flush=True)
        out[name] = (segments, modes)
    return out

def export(app, folder, name):
    path = folder / (name+'.png')
    source = """var c; for (var i=1;i<=app.project.numItems;i++)
if(app.project.item(i).name==%s)c=app.project.item(i);
c.saveFrameToPng(0,new File(%s)); 'rendered';"""%(json.dumps(name),json.dumps(path.as_posix()))
    script(app,source)
    assert until(lambda:path.is_file() and path.stat().st_size>100,120,'frame 0')
    with Image.open(path) as im:
        assert im.size==(320,180) and 'A' in im.getbands()
        rgba=im.convert('RGBA')
        print(folder.name,name,'alpha',rgba.getchannel('A').getextrema(),flush=True)
        return rgba

def run(exe, name, source=None, dest=None):
    folder = root/name
    folder.mkdir()
    app = Bae(str(exe), str(folder), {'startup_repair.enable_home_screen': False,
                                     'previews.cache_frames_when_idle': False})
    try:
        assert until(app.endpoint, 90, 'endpoint')
        app.prepared(120)
        if source:
            open_file(app, source)
        else:
            draw(app)
        raw = values(app, folder)
        images = {case: export(app,folder,case) for case in cases} if source else {}
        if dest:
            script(app, 'app.project.save(new File(' + json.dumps(dest.as_posix()) + ')); "saved";')
            assert until(lambda:dest.is_file() and dest.stat().st_size>0, 60, 'saved project')
            print('saved',dest.name,dest.stat().st_size,flush=True)
        return raw,images
    finally:
        if app.process.poll() is None:
            app.shot('last')
            app.process.kill()
            app.process.wait(20)

# The first attempt produced the entire unmasked source when exporting
# immediately after drawing in the active viewer. Reload the reference
# project in a clean release process, as for the new writer's project.
native = root/'native.bae'
from_cmd,_ = run(old,'nativeDraw',dest=native)
from_disk,own = run(old,'nativeAfterOpen',source=native)
cases['Quick'] = 2

def archived_keys(folder):
    data = {}
    for name in cases:
        attrs = json.loads((first/folder/(name+'.json')).read_text(encoding='utf-8'))['attributes']
        data[name] = (attrs['param:0000']['value']['value'],attrs['param:50010']['value']['value'])
    return data

def archived_image(folder,name):
    with Image.open(first/folder/(name+'.png')) as im:
        assert im.size==(320,180) and 'A' in im.getbands()
        return im.convert('RGBA')

authored,legacy,opened,restored = [archived_keys(n) for n in ('new','native016','open016','reopened')]
assert from_disk==from_cmd=={'Manual':legacy['Manual']}
own['Quick'] = archived_image('native016','Quick')
read = {name: archived_image('open016',name) for name in cases}
checks={}
for name,mode in cases.items():
    expected = [r for r,pts in strokes for _ in pts]
    a,modes = authored[name]
    b,legacy_modes = legacy[name]
    assert len(a)==len(b)==6*len(expected)
    assert b[1::6]==expected and modes==legacy_modes==[mode]*len(expected)
    assert all(bits(x)==bits(y) for i,(x,y) in enumerate(zip(a,b)) if i%6!=1)
    assert all(bits(r)&0xfffff==0xbae18 for r in a[1::6])
    assert all(struct.pack('f',x)==struct.pack('f',y) for x,y in zip(a[1::6],expected))
    for other in (opened,restored):
        v,flags = other[name]
        assert list(map(bits,v))==list(map(bits,a)) and flags==modes
    def pixels(im):
        raw=im.tobytes()
        return [raw[i:i+4] for i in range(0,len(raw),4)]
    alpha=own[name].getchannel('A')
    hits=sum(v>127 for v in alpha.tobytes())
    assert 0<hits<320*180
    assert alpha.getpixel((85,55))>127 and alpha.getpixel((85,90))<128
    diff=sum(x!=y for x,y in zip(pixels(own[name]),pixels(read[name])))
    checks[name]={'different_rgba_pixels':diff,'pixels':320*180,'selected':hits,
                  'tagged_roundtrip_segments':len(modes)}
    print('RESULT',name,checks[name],flush=True)
(root/'checks.json').write_text(json.dumps(checks,indent=2))
assert own['Manual'].tobytes()!=own['Quick'].tobytes()
assert all(c['different_rgba_pixels']==0 for c in checks.values())
