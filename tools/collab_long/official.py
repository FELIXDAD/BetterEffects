"""Use unmodified releases for input and readback. Only synthetic projects."""
from pathlib import Path
import json
import subprocess
import sys
exe, number, phase = sys.argv[1:]
def run(*args, stdin=None):
    return subprocess.run([exe, "--safe-mode", *args], input=stdin, check=True,
                          text=True, capture_output=True, timeout=120).stdout
def create(label, path):
    messages = [
        {"id": 1, "method": "initialize", "params": {"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"artist","version":"1"}}},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/call", "params": {"name": "sublayer_set_edit_target","arguments": {"id":"root"}}},
        {"id": 3, "method": "tools/call", "params": {"name": "prim_create","arguments":{"path":"/"+label,"prim_type":"Effect"}}},
    ]
    text = ''.join(json.dumps({"jsonrpc":"2.0",**m})+"\n" for m in messages)
    response = run("mcp", "--create", "--permission", "any-layer", "--name", "artist"+number, str(path), stdin=text)
    replies = {v["id"]:v for v in map(json.loads,response.splitlines()) if "id" in v}
    for i in [2,3]:
        assert not replies[i]["result"]["isError"], replies[i]
    assert replies[3]["result"]["structuredContent"]["output"]["path"] == "/"+label
    assert path.is_file()
if phase == "seed":
    path = Path("seeds") / (number+".bae")
    create("From"+number, path.absolute())
    print("official edit", number, path.stat().st_size)
elif phase == "read":
    for mode in ["hub","folder"]:
        path = Path("evidence") / mode
        expected = json.loads(path.with_suffix(".json").read_text())
        actual = json.loads(run("export-json",str(path.with_suffix(".bae").absolute())))
        assert expected == actual, (number,mode,actual,expected)
        print("official read",number,mode,"exact match")
else:
    raise ValueError(phase)
