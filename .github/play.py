"""A real space-bar preview. Measure actual distinct incoming frame times and sizes, not a nominal rate."""
from pathlib import Path
import os,json,shutil,sys,time
from collections import Counter
path=Path(__file__).parent
sys.path.insert(0,str(Path.cwd()/"tools/windows"))
from bae_window import press,click,start,until
from plugin_windows import Names
exec((path/"bench-scene.py").read_text().split("script=(path/")[0])
kit=Path(sys.argv[1]).resolve()
out=Path(sys.argv[2]).resolve()
plug=out/"effects"
plug.mkdir(parents=True)
shutil.copyfile(Path("target/debug/examples/light_bench.dll"),plug/"light_bench.aex")
counter=out/"traffic.tsv"
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(plug), BAE_AEX_RUNNER=str(kit/"bae-aex-runner.exe"),
                  BAE_AEX_TIMING="1", BAE_COUNT_HISTORY=str(counter), HOME=str(out/"account"))
(out/"account").mkdir()
app=start(str(kit/"bae.exe"),str(out))
def traffic():
    seen={}
    sizes=Counter()
    transmitted=0
    fresh=0
    if counter.exists():
        for line in counter.read_text().splitlines():
            if len(line.split())!=10:continue
            kind,instance,at,step,scale,w,h,size,new,doc=line.split()
            f=round(int(at)*25/int(scale))
            if 200<=f<=259:
                transmitted+=int(size)
                fresh+=int(new)
                if kind=="draw":
                    sizes[w+"x"+h]+=1
                    seen.setdefault(f,set()).add(instance)
    return sum(len(a)>=n for a in seen.values()),sorted(seen),dict(sizes),transmitted,fresh
try:
    labels=Names(app.window)
    new=labels.find("New project") or labels.find("新建项目")
    if new:
        click(*new[1])
        time.sleep(2)
    ui=scene.replace('scene.name;','scene.workAreaStart=8; scene.workAreaDuration=2.4; scene.openInViewer(); scene.time=8; "history ready";')
    msg=app.tool("script_run",source=ui)
    print(msg[-400:],flush=True)
    assert 'history ready' in msg
    until(lambda: traffic()[0]>=1,150,"first frame")
    time.sleep(2)
    app.front()
    initial=traffic()
    print("before playback",initial,flush=True)
    t0=time.monotonic()
    press(0x20)
    last=initial
    while time.monotonic()-t0<240:
        last=traffic()
        if last[0]>=60: break
        if app.process.poll() is not None:break
        time.sleep(0.03)
    elapsed=time.monotonic()-t0
    press(0x20)
    app.shot("play")
    count=max(1,last[0]-initial[0])
    report=dict(label=kit.name,instances=n,initial=initial,final=last,measured_seconds=elapsed,ms_per_new_frame=elapsed*1000/count,
                bytes_per_new_frame=(last[3]-initial[3])/count)
    (out/"summary.json").write_text(json.dumps(report,indent=2))
    print(report,flush=True)
    assert last[0]==60 and last[0]>initial[0],last
finally:
    if app.process.poll() is None:app.process.kill()
    app.process.wait(timeout=20)
    app.log.close()
