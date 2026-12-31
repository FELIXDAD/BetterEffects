from pathlib import Path
import hashlib, json, os, re, statistics, subprocess

root = Path.cwd()
out = root / "results"
bench = root / "bench"
plugin = bench / "looks.aex"
rows = []
for binary in sorted(bench.glob("*")):
    with binary.open("rb") as f:
        print("MEASURED",binary.name,binary.stat().st_size, hashlib.file_digest(f, "sha256").hexdigest())
for rnd, order in enumerate([(1,2,3),(2,3,1),(3,1,2)], 1):
    for pos, version in enumerate(order, 1):
        command = [bench / f"{version}.exe","try","--frames","3840x2160x16",plugin]
        proc = subprocess.run(command, env={**os.environ,"BAE_AEX_TIMING":"1","BAE_AEX_ONLY_PLUGIN_PATH":"1"},
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=100, check=True)
        ts = [float(v) for v in re.findall(rb"timing: RENDER ([\d.]+) ms",proc.stderr)]
        assert len(ts)==16, (proc.stdout[-600:],proc.stderr[-600:])
        assert b"plug-in wrote into its input" not in proc.stdout
        row = dict(round=rnd, position=pos, version=version, first=ts[0],
                   median=statistics.median(ts[1:]), frames=ts)
        rows.append(row)
        print("ORDER",rnd,pos,version,row["first"],row["median"],ts,flush=True)
(out / "rotate.json").write_text(json.dumps(rows, indent=2))
for k in ["version","position","round"]:
    for n in (1,2,3):
        group = [r for r in rows if r[k]==n]
        print("GROUP",k,n, "median",statistics.median(r["median"] for r in group),
              "pooled",statistics.median(t for r in group for t in r["frames"][1:]))
