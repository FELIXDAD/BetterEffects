"""Temporary Windows CI driver for a generated source comp.
Collect three actual screen captures during Space playback, plus evidence
from the project and exported matte."""
from pathlib import Path
import json, os, sys, time
from PIL import Image, ImageChops, ImageGrab
if os.name!='nt' or os.getenv('GITHUB_ACTIONS')!='true':
    raise SystemExit('Only for an unoccupied GitHub Windows runner.')
from bae_window import Bae, until, U, write
from change_scale import scale
from use_mouse import Hand
from press_keys import Panels, press
scene = """
var s=app.project.items.addComp('R18Patch',480,270,1,34/24,24);
function box(n,rgb,x,y,w,h,dx) {
 var l=s.layers.addSolid(rgb,n,w,h,1,34/24),p=l.property('Transform').property('Position');
 var a=[x+w/2,y+h/2];
 if(dx)p.setValuesAtTimes([0,33/24],[a,[a[0]+33*dx,a[1]]]);else p.setValue(a);
}
box('field',[.04,.55,.72],0,0,480,270,0);
box('subject',[.82,.20,.13],100,48,150,180,2);
for(var i=0;i<5;i++)box('stripe'+i,[.75,.18,.11],126+i*23,62,7,150,2);
box('feature',[.90,.26,.17],193,117,15,12,2);
box('index',[.02,.98,.08],26,9,16,16,12);
var c=app.project.items.addComp('R18Test',480,270,1,34/24,24);
c.layers.add(s).name='R18Patch'; c.openInViewer(); c.time=0; 'ready';
"""
before_scale=scale()
scale(100)
out=Path(sys.argv[2]).resolve()
out.mkdir(parents=True,exist_ok=False)
os.environ["HOME"]=str(out/"home")
bae=Bae(str(Path(sys.argv[1]).resolve()),str(out),{
    'startup_repair.enable_home_screen':False,'previews.cache_frames_when_idle':False,
    'composition.double_click_paint_roto_opens_layer':True,
})
def gate():
    assert bae.process.poll() is None and U.GetForegroundWindow()==bae.window,'lost foreground'
def rgbbox(im,pred):
    a,b,c=im.convert('RGB').split()
    chans=[s.point(lambda x:255 if lo<=x<=hi else 0) for s,(lo,hi) in zip((a,b,c),pred)]
    return ImageChops.darker(ImageChops.darker(*chans[:2]),chans[2]).getbbox()
def mark(im):
    x,y,r,b=framebox
    roi=im.crop((x,y,r,y+round((b-y)*.115)))
    rect=rgbbox(roi,[(0,100),(210,255),(0,115)])
    if not rect:return -1
    return round(((rect[0]+rect[2])*.5*480/(r-x)-34)/12)
def effect():
    fx=json.loads(bae.tool('prim_find',prim_type='Effect'))['matches']
    return '\n'.join(bae.tool('prim_get',path=k['path']) for k in fx)
def export(frame):
    dest=out/('alpha-%02d.png'%frame)
    source="""var c;for(var i=1;i<=app.project.numItems;i++)if(app.project.item(i).name=='R18Test')c=app.project.item(i);
c.saveFrameToPng(%d/24,new File(%s)); 'rendered';"""%(frame,json.dumps(dest.as_posix()))
    print(bae.tool("script_run",source=source)[:180],flush=True)
    assert until(lambda: dest.exists() and dest.stat().st_size>100,120,'frame export')
    a=Image.open(dest).getchannel('A')
    return [a.getpixel((x+frame*2,139)) for x in (145,200)]
try:
    assert until(bae.endpoint,60,'endpoint')
    bae.prepared(100);bae.front();gate()
    panels=Panels(bae.window)
    hand=Hand()
    assert 'ready' in bae.tool('script_run',source=scene)
    def row():
        rows=[n for n in panels.read() if n[0].endswith('“R18Patch”') and ' · ' not in n[0] and n[3]-n[1]>80 and n[4]>n[2]]
        return max(rows,key=lambda n:n[2]) if rows else None
    _,a,b,c,d=until(row,40,'layer')
    bae.shot('before-layer')
    (out/'rows.txt').write_text(repr(panels.read()),encoding='utf-8')
    gate()
    tool=next(r for name,*r in panels.read() if name in ('Object Matte Tool','对象遮罩工具'))
    hand.click(((tool[0]+tool[2])/2,(tool[1]+tool[3])/2))
    time.sleep(1)
    hand.click(((a+c)/2,(b+d)/2),times=2)
    def canvas():
        return next((r for name,*r in panels.read() if ('Object Matte Canvas' in name or '对象遮罩画布' in name) and r[2]-r[0]>100),None)
    view=until(canvas,35,'Object Matte canvas')
    assert view
    bae.shot('initial-canvas')
    def locate():
        x,y,r,b=view
        area=ImageGrab.grab().crop(tuple(view))
        bb=rgbbox(area,[(0,95),(95,200),(130,235)])
        if bb and bb[2]-bb[0]>125 and abs((bb[2]-bb[0])/(bb[3]-bb[1])-480/270)<.08:
            return (x+bb[0],y+bb[1],x+bb[2],y+bb[3])
    framebox=until(locate,20,'generated scene')
    def at(x,y):
        a,b,c,d=framebox
        return (a+(c-a)*x/480,b+(d-b)*y/270)
    print("image",framebox,"canvas",view,"frame",mark(ImageGrab.grab()),flush=True)
    assert mark(ImageGrab.grab())==0
    gate();hand.drag(at(145,66),at(145,211))
    assert until(lambda: 'param:0000' in effect(),35,'real foreground stroke')
    time.sleep(2);bae.shot('first-stroke')
    # The span bar may change the scale of the viewer.
    view=until(canvas,20,'canvas after first stroke')
    framebox=until(locate,20,'source after first stroke')
    for f in [1,2,3]:
        gate();press('2')
        assert until(lambda:mark(ImageGrab.grab())==f,30,'frame '+str(f))
        print('at frame',f,flush=True)
    def closeup(label):
        global framebox, view
        view=until(canvas,15,'canvas for magnification')
        x,y,r,b=view
        def zoom_box():
            choices=[(l,t,u,v) for name,l,t,u,v in panels.read()
                     if name in ('Magnification','放大率') and u>l and v>t]
            if choices:return min(choices,key=lambda p:abs(p[1]-b)+abs(p[0]-x))
        def zoom_to(factor):
            l,t,u,v=until(zoom_box,12,'magnification edit field')
            gate();hand.click(((l+u)/2,(t+v)/2))
            time.sleep(.6);press('Ctrl+A');time.sleep(.2);write(str(factor))
            time.sleep(.3);press('Enter')
            def chosen():
                return next((n for n in panels.read()
                             if n[0].replace(' ','')==str(factor)+'%' and abs(n[2]-t)<18 and abs(n[1]-u)<48),None)
            assert until(chosen,15,str(factor)+'% magnification')
            hand.go((r-35,b-15));time.sleep(1)
        zoom_to(400)
        bae.shot('real-400-'+label)
        zoom_to(100)
        framebox=until(locate,15,'image at 100%')
        assert framebox and mark(ImageGrab.grab())==3
    prior=effect();(out/'before.json').write_text(prior,encoding='utf-8')
    bae.shot('before-subtraction')
    if os.getenv('R18_CLOSEUP')=='1':closeup('before')
    gate();hand.drag(at(206,100),at(206,178),keys=('Alt',))
    hand.go(at(420,215))
    after=until(lambda: (v if (v:=effect())!=prior else None),30,'eraser stroke')
    assert after and 'param:0000' in after
    (out/'after.json').write_text(after,encoding='utf-8')
    time.sleep(2);bae.shot('after-subtraction')
    assert mark(ImageGrab.grab())==3
    if os.getenv('R18_CLOSEUP')=='1':closeup('after')
    # Save the new strokes before playback, also for the old binary.
    project=out/'drawn.bae'
    save='app.project.save(new File('+json.dumps(project.as_posix())+')); "saved";'
    assert 'saved' in bae.tool('script_run',source=save)
    assert until(lambda:project.exists(),25,'saved file')
    gate();press('Space')
    end=time.monotonic()+160; captured={};seen=[]
    while time.monotonic()<end:
        gate();im=ImageGrab.grab();f=mark(im)
        if 4<=f<=33:
            if not seen or seen[-1]!=f:seen.append(f)
            stage=0 if f<12 else 1 if f<26 else 2
            if stage not in captured or abs(f-[4,18,33][stage])<abs(captured[stage][0]-[4,18,33][stage]):
                captured[stage]=(f,im)
            if f==33:break
        time.sleep(.015)
    print("screen frame indices",seen,flush=True)
    for f,im in captured.values():im.save(out/('mouse-N-plus-%02d.png'%(f-3)))
    if seen and seen[-1]!=33:press('Space')
    time.sleep(1)
    bae.shot('canvas-100')
    scale(150)
    assert until(lambda:bae.scale()==1.5,20,'150 percent scale')
    time.sleep(3);bae.shot('canvas-150')
    scale(100)
    assert until(lambda:bae.scale()==1,20,'100 percent scale')
    alpha={f:export(f) for f in [0,3,4,18,33]}
    print('alpha control / cut',alpha,flush=True)
    (out/'checks.json').write_text(json.dumps(dict(samples=alpha,frames=seen)))
    assert len(captured)==3 and seen[-1]==33,'did not reach N+30'
    assert all(v[0]>127 and (v[1]>127)==(f==0) for f,v in alpha.items())
finally:
    if bae.process.poll() is None:
        try:(out/'last-nodes.txt').write_text(repr(panels.read()),encoding='utf-8')
        except Exception:pass
        bae.shot('last');bae.process.kill();bae.process.wait(20)
    scale(before_scale)
