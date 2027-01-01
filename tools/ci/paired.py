from pathlib import Path
import os,json,statistics,subprocess
root=Path(os.environ["RUNNER_TEMP"])
cpu=min(os.sched_getaffinity(0))
os.sched_setaffinity(0,{cpu})
def launch(v):
    proc=subprocess.Popen([root/v,"--exact","timeline::tests::layer_bars::measure_timeline_steady_frames","--ignored","--nocapture","--test-threads=1"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,bufsize=1)
    for line in proc.stdout:
        if 'PAIR_READY' in line:
            return proc
    raise RuntimeError(v)
players={label:launch(label) for label in ('before','after')}
def sample(v):
    p=players[v]
    p.stdin.write("a")
    p.stdin.flush()
    s=p.stdout.readline()
    assert s.startswith('DURATION'), (v, s)
    return list(map(int,s.split()[1:]))
raw={v:[] for v in players}
for i in range(100):
    for v in (("after","before") if i%2 else ("before","after")):
        raw[v].append(sample(v))
for p in players.values():
    assert p.wait(30)==0
report={"cpu":cpu,"samples":raw}
for j,unit in enumerate(["wall","thread"]):
    def stats(rows):
        data=sorted(row[j] for row in rows)
        return {"median":statistics.median(data),"p95":data[94],"mean":round(statistics.mean(data),2)}
    tb={v:stats(raw[v]) for v in players}
    tb["change_percent"]={metric:round(100*(tb["after"][metric]/val-1),3) for metric,val in tb["before"].items()}
    report[unit]=tb
    print(unit,tb)
Path("reports/pairs.json").write_text(json.dumps(report,indent=2))
