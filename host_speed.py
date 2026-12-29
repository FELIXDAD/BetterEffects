"""host_speed.py <at 3> <at s>: both in turn, each at each place as often as the other; the difference with its error."""
import statistics as st, subprocess, sys, os
a, b = sys.argv[1:3]; got = {}
for i in range(16):
    for part, rounds in (("start", 150), ("shaders", 12), ("frame", 120)):
        for who in ((a, b) if i % 2 else (b, a)):
            p = subprocess.run([who, part, str(rounds)], capture_output=True, text=True)
            if p.returncode: print(part, "failed", p.stderr[-600:]); continue
            _, median, tenth = p.stdout.split()[-3:]
            got.setdefault(part, {}).setdefault(who, []).append((float(median), float(tenth)))
            if i == 0: print(part, p.stderr.strip()[-200:])
for part, by in got.items():
    if len(by) < 2: continue
    for k, what in enumerate(("median", "fastest tenth")):
        x, y = [v[k] for v in by[a]], [v[k] for v in by[b]]; d = [(q / p - 1) * 100 for p, q in zip(x, y)]
        print(f"{part:8} {what:14} {st.median(x):10.4f} ms -> {st.median(y):10.4f} ms  {st.mean(d):+6.2f} % ±{st.stdev(d) / len(d) ** .5:.2f}")
for part, rounds in (("start", 3), ("shaders", 2)):
    n = []
    for who in (a, b):
        p = subprocess.run(["valgrind", "--tool=cachegrind", "--cache-sim=no", "--cachegrind-out-file=/dev/null", who, part, str(rounds)], capture_output=True, text=True)
        line = [l for l in p.stderr.splitlines() if "I refs" in l or "I  refs" in l or "refs:" in l]
        n.append(int(line[0].split(":")[1].replace(",", "")) if line else 0)
        if not line: print(p.stderr[-400:])
    if all(n): print(f"{part:8} instructions   {n[0]:,} -> {n[1]:,}  {(n[1] / n[0] - 1) * 100:+.2f} %")
