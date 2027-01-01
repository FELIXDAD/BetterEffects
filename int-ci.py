import json, os, subprocess, sys
from pathlib import Path
root = Path(__file__).parent
exe = Path(json.loads(Path("size.json").read_text())["binary"])
env = dict(os.environ, BAE_HOME=str(root / "api-home"), BAE_LANG="en")
with (root/"api-stderr.log").open("w") as log:
    p = subprocess.Popen([exe,"mcp","--name","curves","--no-autosave"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, text=True, env=env)
    def call(i, method, params):
        msg = dict(jsonrpc="2.0",method=method,params=params)
        if i: msg["id"]=i
        p.stdin.write(json.dumps(msg)+"\n")
        p.stdin.flush()
        if not i:return
        while True:
            line=p.stdout.readline()
            if not line: raise ValueError("No reply")
            data=json.loads(line)
            if data.get("id")==i:
                if "error" in data: raise ValueError(data["error"])
                return data["result"]
    try:
        call(1,"initialize",{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"curves","version":"1"}})
        call(None,"notifications/initialized",{})
        val=call(2,"tools/call",{"name":"script_run","arguments":{"source":Path(sys.argv[1]).read_text()}})
        ans=val["content"][0]["text"]
        (root/(sys.argv[2]+".json")).write_text(ans)
        a=json.loads(ans)
        print(a.get("output",a).get("result",str(a)[:1200]))
    finally:
        p.stdin.close()
        p.wait(timeout=12)

got = a["output"]["result"].splitlines()
reference = Path(sys.argv[1]).with_suffix(".ae.txt").read_text().splitlines()
assert len(got) == len(reference) == 3
for b,ae in zip(got,reference):
    bcols = b.split("|")
    ref = ae.split("|")
    assert bcols[:-1] == ref[:-1], (b,ae)
    assert round(float(bcols[-1])) == round(float(ref[-1])), (b,ae)
print("All three integer sliders accept linear, Bezier and hold. Samples agree at slider precision.")
