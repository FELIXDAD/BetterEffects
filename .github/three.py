"""One machine. Alternate the first build each round and reverse it at 4K."""
import json,os,shutil,re,statistics,subprocess
from pathlib import Path
out=Path('results')
plugin=Path('fixture/probe.aex').resolve()
plugin.parent.mkdir(exist_ok=True)
shutil.copyfile('target/debug/examples/probe_copy.dll',plugin)
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(plugin.parent), BAE_AEX_TIMING="1")
reports=[]
for i in range(3):
    for w,h in [(1920,1080),(3840,2160)]:
        order=['before','stack']
        if (w==3840) ^ (i==1): order.reverse()
        for label in order:
            exe=Path('measured')/label/'bae-aex-runner.exe'
            p=subprocess.run([exe,'try','--frames',f'{w}x{h}x61',plugin],stdout=subprocess.PIPE, stderr=subprocess.PIPE,text=True,encoding='utf-8',errors='replace',timeout=200)
            (out/f'{label}-{w}-{i}.txt').write_text(p.stdout+'\n'+p.stderr,encoding='utf-8')
            frames=[float(t) for t in re.findall(r'timing: RENDER ([\d.]+) ms',p.stderr)]
            full=re.findall(r'the next 60: ([\d.]+) ms each',p.stdout)
            assert p.returncode==0 and len(frames)==61 and len(full)==1, (p.returncode,len(frames),full,p.stdout[-300:])
            record=dict(round=i+1,label=label,width=w,first=frames[0],median=statistics.median(frames[1:]),module=float(full[0]),frames=frames)
            reports.append(record)
            print(label,w,i+1,record['first'],record['median'],record['module'],flush=True)
            (out/'three.json').write_text(json.dumps(reports,indent=2))
