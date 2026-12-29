"""frames.py <before> <after>: how long a frame of the window takes in both, in turn, five times each (same kind of
build). The smoke test says it: `... (x ms/frame)`."""
import os, re, statistics, subprocess, sys
SELECT = 'smoke.select{"layers":["/comps/Main/layers/Star"]}'
for size, text in (("1920x1080", ""), ("1280x720", ""), ("1920x1080", "large")):
    took = {"before": [], "after": []}
    for turn in range(6):
        for name, exe in zip(took, sys.argv[1:3]):
            env = dict(os.environ, BAE_LANG="zh-CN", BAE_SMOKE_DEMO="1", BAE_SMOKE_INVOKE=SELECT, BAE_SMOKE_SIZE=size, BAE_SMOKE_TEXT_SIZE=text, BAE_LOG="error")
            if not text: env.pop("BAE_SMOKE_TEXT_SIZE")
            r = subprocess.run([exe, "--headless", "--smoke-test", "300"], env=env, capture_output=True, text=True, timeout=300)
            m = re.search(r"\(([\d.]+) ms/frame\)", r.stdout)
            if m and turn: took[name].append(float(m[1]))
    print(size, text or "standard", {k: f"{statistics.median(v):.2f} ms ({min(v):.2f}-{max(v):.2f})" for k, v in took.items() if v}, "differ", flush=True)
