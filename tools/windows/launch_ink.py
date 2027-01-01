"""Rotate pairs on the same runner. Only the ink cache is carried to the second launch."""
import os,time,re,sys,statistics,shutil
from pathlib import Path
import subprocess, json
from types import SimpleNamespace
def until(what,seconds,_):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        hit=what()
        if hit:return hit
        time.sleep(0.08)
def Bae(exe,folder,settings,home):
    Path(home,"config","preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":settings}))
    log=Path(folder,"bae.txt").open("wb")
    p=subprocess.Popen([exe,"--log","info"], stdout=log,stderr=subprocess.STDOUT,env={**os.environ,"BAE_HOME":home})
    return SimpleNamespace(process=p,log=log)
assert os.environ.get("GITHUB_ACTIONS")=="true"
root=Path("launches").resolve()
exe=str(Path("target/debug/bae").resolve())
def launch(run,mode,second):
    folder=root/f"{run}-{mode}-{second}"
    home=folder/"home"
    (home/"config").mkdir(parents=True)
    file=home/"cache"/"ui-ink-v1.bin"
    if mode=="cached":
        os.environ["INK_CACHE_ON"]="1"
        if second:
            file.parent.mkdir(parents=True)
            shutil.copyfile(root/f"{run}-{mode}-0"/"home"/"cache"/file.name,file)
            stamp=file.stat().st_mtime_ns
    else:
        os.environ.pop("INK_CACHE_ON",None)
    app=Bae(exe,str(folder),{"startup_repair.enable_home_screen":False,"appearance.language":"zh-CN","appearance.color_theme":"darkest","previews.cache_frames_when_idle":False},home=str(home))
    try:
        log=Path(app.log.name)
        def output():
            return re.search(r"FIRST_PRESENT ([.0-9]+) FACES (\d+) INK_US ([.0-9]+) CACHE_US ([.0-9]+)",log.read_text(encoding="utf-8",errors="replace"))
        measurement=until(output,60,None)
        assert measurement,log.read_text(encoding="utf-8",errors="replace").splitlines()[-8:]
        print("RESULT",run,mode,second,measurement[0],flush=True)
        if mode=="cached":
            assert until(lambda:file.exists() and file.stat().st_size>0,5,None)
            if second:assert stamp==file.stat().st_mtime_ns
        else:assert not file.exists()
        elapsed,count,ink,read=map(float,measurement.groups())
        assert (count==0)==(mode=="cached" and second==1)
        return elapsed,ink+read
    finally:
        app.process.kill()
        app.process.wait(12)
        time.sleep(0.5)
all_runs=[]
for run in range(3):
    runs={}
    for mode in ([ "baseline", "cached" ] if run!=1 else ["cached","baseline"]):
        runs[mode]=[launch(run,mode,n) for n in (0,1)]
    all_runs.append(runs)
for second in (0,1):
    for k,metric in enumerate(["first_frame_ms","ink_including_cache_us"]):
        a,b=[statistics.median(r[mode][second][k] for r in all_runs) for mode in ("baseline","cached")]
        print("RESULT median",second,metric,"before",a,"after",b,"saved",round(a-b,4),flush=True)
