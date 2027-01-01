"""Measure UI layout and capture only the affected Windows surfaces."""
from pathlib import Path
from PIL import Image,ImageChops
from collections import Counter
import json, os, re, statistics, subprocess as sp, sys, time
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.name=="nt"
root=Path("ink-work").resolve()
root.mkdir(exist_ok=True)
out=Path("screenshots/scenes")
out.mkdir(parents=True,exist_ok=True)
exe="target/debug/bae.exe"
fx='effect.apply{"layers":["/comps/Main/layers/Star"],"match_name":"ADBE Gaussian Blur 2"},effect.apply{"layers":["/comps/Main/layers/Star"],"match_name":"ADBE Brightness & Contrast 2"}'
create='tracker.create{"layer":"/comps/Main/layers/Star","center":[240,220]}'
track_type='tracker.configure{"tracker":"/comps/Main/layers/Star/motion_trackers/tracker_2","values":{"track_type":{"type":"enum","value":"perspective"}}}'
cases={
'tracker':(','.join((create,create,track_type)),"423x315",{"BAE_SMOKE_DEMO":"1","BAE_SMOKE_PANELS":"tracker@174x315,tracker@245x315"}),
'timeline':(fx,"1264x390",{"BAE_SMOKE_DEMO":"1","BAE_SMOKE_PANELS":"timeline@900x390,effect_controls@360x390"}),
'dialog':('motion.comp.composition_settings',"960x760",{"BAE_SMOKE_DEMO":"1"}),
'output':('motion.add_to_render_queue',"1060x800",{"BAE_SMOKE_DEMO":"1","INK_OUTPUT":"1"}),
'prefs':('app.settings{"page":"memory_cpu"}',"960x880",{}),
'export':('app.settings{"page":"export"}',"960x880",{}),
'menu':('',"480x190",{"INK_MENU":"1","BAE_SMOKE_POINTER":"15,12|15,12,down|15,12,up|15,12"}),
}
def run(cmd,size,extra,mode,loc,dpi,frames=8):
    path=root/"scene.bmp"
    path.unlink(missing_ok=True)
    env=dict(os.environ, BAE_HOME=str(root/'home'), BAE_LANG=loc, BAE_SMOKE_SIZE=size, BAE_SMOKE_SCALE=str(dpi),BAE_SMOKE_INVOKE=cmd, BAE_SMOKE_SCREENSHOT=str(path), INK_MODE=mode, BAE_SMOKE_FIXED_TIME="1", **extra)
    r=sp.run([exe,'--headless','--smoke-test',str(frames)],env=env,capture_output=True,timeout=60)
    lines=(r.stdout+r.stderr).decode("utf-8","replace")
    if r.returncode:raise AssertionError(lines[-650:])
    if "INK_BENCH" in extra:return lines
    assert path.is_file(),lines[-530:]
    labels=[s[6:] for s in lines.splitlines() if s.startswith('LABEL ')]
    return Image.open(path).convert('RGB'),labels
def measure():
    cmds=','.join('layer.create'+json.dumps({"comp":"/comps/Main","kind":"solid","name":f"测试图层 {i:03d}","color":[.3,.2,.1]}) for i in range(50))
    cost={k:[] for k in ("current","round")}
    for order in [("round","current"),("current","round"),("round","current")]:
        for mode in order:
            lines=run(cmds,"920x330",{"BAE_SMOKE_PANELS":"timeline@920x330","BAE_SMOKE_DEMO":"1","INK_BENCH":"1"},mode,"zh-CN",1,42)
            t=re.search('PERF open-us ([0-9.]+) scroll-us ([0-9.]+) galleys ([0-9]+)',lines)
            assert t,lines[-530:]
            cost[mode].append(list(map(float,t.groups())))
            print("RESULT",mode,t.group(),flush=True)
            print('\n'.join(l[:260] for l in lines.splitlines() if l.startswith('PANEL ')),flush=True)
    for k,data in cost.items():print("RESULT median",k,[statistics.median(c) for c in zip(*data)],flush=True)
def capture():
    failures=[]
    for loc,dpi in [('zh-CN',1),('en',1),('zh-CN',1.25),('zh-CN',1.5),('zh-CN',2),('en',1.25),('en',1.5)]:
        for name,(cmd,size,extra) in cases.items():
            if name=="tracker" and loc!="zh-CN":continue
            if dpi==2 and name not in ("timeline","prefs"):continue
            if dpi!=1 and loc=="en" and name not in ("timeline","dialog"):continue
            label=f'{name}-{loc}-{round(dpi*100)}'
            results=[]
            for mode in ("current","round"):
                pic,labels=run(cmd,size,extra,mode,loc,dpi)
                if dpi==1 or (loc=="zh-CN" and dpi<2):pic.save(out/(label+"-"+mode+".png"))
                if not labels:failures.append((label,mode,"empty"))
                if dpi==1 and mode=="round":print("RESULT labels",label,' '.join(labels[:8])[:235],' '.join(labels[-7:])[:200],flush=True)
                bad=Counter(l for l in labels if not l.startswith("false 1 "))
                results.append((pic,bad,labels))
            a,b=results
            diff=ImageChops.difference(a[0],b[0]).getbbox()
            new=list((b[1]-a[1]).elements())
            print("RESULT comparison",label,diff,"new elisions or wraps",new[:7],flush=True)
            if new:failures.append((label,"new",new))
            if (loc=="en" or dpi==2) and diff:
                a[0].save(out/(label+"-before.png"))
                b[0].save(out/(label+"-after.png"))
                failures.append((label,'unrelated change',diff))
    assert not failures,failures
if sys.argv[1]=="measure":measure()
else:capture()
