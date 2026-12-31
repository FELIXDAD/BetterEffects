"""Collect an uninterrupted 60-frame range. No third-party effects or projects."""
from pathlib import Path
from statistics import median, mean
from collections import Counter
import json, os, sys, subprocess as sp, time
path=Path(__file__).parent
n=int(sys.argv[3])
scene=(path/"scene.js").read_text().replace("320, 180","1920, 1080").replace(", 9, 25",", 12, 25").replace(", 1, 9);",", 1, 12);")
scene=scene.replace('var keyed =',f'''var owners = [subject];
for (var index=1; index < {n}; ++index) {{
    var extra = scene.layers.addSolid([0.24, 0.41, 0.66], "Extra "+index, 1920, 1080, 1, 12);
    extra.property("ADBE Transform Group").property("ADBE Opacity").setValue(45);
    owners.push(extra);
}}
for (var index=0; index < {48-n}; ++index) scene.layers.addNull();
var keyed =''')
scene=scene.replace("motion.setValueAtTime(8,", "motion.setValueAtTime(12,")
scene=scene.replace("var probe = subject.", "for (var index=0;index<owners.length;++index) {\nvar probe = owners[index].")
scene=scene.replace("scene.name;",'''}
if (scene.numLayers !== 50) throw new Error("Layer count "+scene.numLayers);
scene.name;''')
script=(path/"run-windows.py").read_text().split('if (out/"answers.tsv").exists():')[0]
script=script.replace('(src/"scene.js").read_text()', 'scene').replace('examples/light_history.dll','examples/light_bench.dll')
exec(script)
env.update(BAE_COUNT_HISTORY=str(out/"bytes.tsv"),BAE_AEX_TIMING="1")
with (out/"draw.log").open("w") as log:
    p=sp.run([program,"render",project,"--comp","Light history","--frames","200-259",
              "--depth","8","--resolution","full","-o",out/"sample_####.png","--json"],
              stderr=log,stdout=sp.PIPE,env=env,encoding="utf-8",errors="replace",timeout=1200)
(out/"raw.json").write_text(p.stdout)
assert p.returncode==0,p.returncode
data=json.loads(p.stdout)
frames=data["frames"]
assert [f["frame"] for f in frames]==list(range(200,260)),len(frames)
assert all((f["width"],f["height"])==(1920,1080) for f in frames)
b=[0]*60
fresh=[0]*60
messages=Counter()
instances=set()
sessions=set()
for line in (out/"bytes.tsv").read_text().splitlines():
    mode,instance,at,step,scale,w,h,size,new,doc=line.split()
    i=round(int(at)*25/int(scale))-200
    if 0<=i<60:
        b[i]+=int(size)
        fresh[i]+=int(new)
        messages[mode]+=1
        instances.add(instance)
        sessions.add(doc)
use=[f['eval_ms']+f['render_ms'] for f in frames]
record=dict(label=kit.name,instances=len(instances),documents=len(sessions),messages=dict(messages),warnings=data["warnings"],ms_total_per_frame=data["total_ms"]/60,
            ms_draw_avg=mean(use),ms_draw_after_first=mean(use[1:]),ms_draw_median=median(use[1:]),bytes_avg=mean(b),
            bytes_after_first=mean(b[1:]),bytes_first=b[0],fresh_per_frame=fresh,bytes_per_frame=b)
print(record,flush=True)
(out/"summary.json").write_text(json.dumps(record,indent=2))
assert len(instances)==n and all(k>0 for k in b),record
assert messages["draw"]>=n*60 and max(fresh)>=n*200,record
assert not data['warnings'],data['warnings']
