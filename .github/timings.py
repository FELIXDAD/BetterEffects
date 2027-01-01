from pathlib import Path
import re, json, statistics
out={}
for tag in ("base","batch"):
    rows=[list(map(int,p)) for p in re.findall(r"SDK018_REDRAW (\d+) (\d+) (\d+)",Path(f"results/new-redraw-{tag}.log").read_text(encoding='utf-8',errors='replace'))]
    assert len(rows)==6, rows
    out[tag]={}
    for change,key in enumerate(["unchanged","changed"]):
        data=[row[1]/1e6 for row in rows if row[0]%2==change]
        calls=[row[2] for row in rows if row[0]%2==change]
        assert calls==[int(tag=="base" or change)]*3, calls
        out[tag][key]=dict(median_ms=statistics.median(data),samples_ms=data,calls=calls)
report=json.dumps(out,indent=2)
print(report)
Path('results/redraw.json').write_text(report)
