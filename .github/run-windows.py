"""Build the same comp in a new project, render frame 200 once and preserve each draw's responses."""
from pathlib import Path
import json
import os
import shutil
import subprocess as sp
import sys
import threading
import time

src=Path(__file__).resolve().parent
kit=Path(sys.argv[1]).resolve()
out=Path(sys.argv[2]).resolve()
out.mkdir(parents=True,exist_ok=False)
program=kit/"bae.exe"
runner=kit/"bae-aex-runner.exe"
project=out/"history.bae"
plug=out/"plug-ins"
plug.mkdir()
shutil.copyfile(Path("target/debug/examples/light_history.dll"),plug/"light_history.aex")
home=out/"home"
home.mkdir()
env=dict(os.environ, HOME=str(home), BAE_HOME=str(home/"bae"),
         BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_AEX_PLUGIN_PATH=str(plug),
         BAE_AEX_RUNNER=str(runner), BAE_EXAMINER=str(out))
seq=0
def rpc(method,params,notify=False):
    global seq
    question={"jsonrpc":"2.0","method":method,"params":params}
    if not notify:
        seq+=1
        question["id"]=seq
    p.stdin.write(json.dumps(question)+"\n")
    p.stdin.flush()
    while not notify:
        line=p.stdout.readline()
        assert line,"the application ended"
        answer=json.loads(line)
        if answer.get("id")==seq:
            assert "error" not in answer, answer.get("error")
            return answer["result"]

with (out/"project.log").open("w") as log:
    p=sp.Popen([program,"mcp","--permission","any-layer","--create",project],
               stdin=sp.PIPE,stdout=sp.PIPE,stderr=log,text=True,env=env,encoding="utf-8")
    timeout=threading.Timer(180,p.kill)
    timeout.daemon=True
    timeout.start()
    try:
        rpc("initialize",{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"history","version":"1"}})
        rpc("notifications/initialized",{},notify=True)
        answer=rpc("tools/call",{"name":"script_run","arguments":{"source":(src/"scene.js").read_text()}})
        assert not answer.get("isError"),answer
        output=answer["structuredContent"]["output"]
        assert not output.get("error") and output.get("result")=="Light history",output
        print("Created", output["result"], flush=True)
        p.stdin.close()
        assert p.wait(60)==0 and project.stat().st_size>0
    finally:
        timeout.cancel()
        if p.poll() is None:
            p.kill()
            p.wait()
if (out/"answers.tsv").exists():
    (out/"answers.tsv").rename(out/"before.tsv")
png=out/"frame200.png"
start=time.perf_counter()
with (out/"render.log").open("w") as log:
    q=sp.run([program,"render",project,"--comp","Light history","--time","8","-o",png],
             stderr=log,stdout=log,env=env,timeout=240)
print("Frame 200", q.returncode, "wall ms", round(1000*(time.perf_counter()-start),1))
assert q.returncode==0 and png.stat().st_size>0
answers=out/"answers.tsv"
assert answers.exists()
print("Answers",len(answers.read_text().splitlines()))
