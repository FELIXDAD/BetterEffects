"""Use unmodified releases for input and readback. Only synthetic projects."""
from pathlib import Path
import json
import subprocess
import sys
old, new = sys.argv[1:]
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
    response = run("mcp", *([] if path.exists() else ["--create"]), "--permission", "any-layer", "--name", "artist"+number, str(path), stdin=text)
    replies = {v["id"]:v for v in map(json.loads,response.splitlines()) if "id" in v}
    for i in [2,3]:
        assert not replies[i]["result"]["isError"], replies[i]
    assert replies[3]["result"]["structuredContent"]["output"]["path"] == "/"+label
    assert path.is_file()

def both(path, names):
    global exe
    results = []
    for exe in (old,new):
        text = run("export-json",str(path))
        data = json.loads(text)
        for label in names:
            assert label in text, (exe,path,label)
        results.append(data)
    assert results[0] == results[1], ("content mismatch",path)
    return results[0]

for ext in ("bae","baez"):
    folder = Path("probe").resolve()
    names = ["Before","Boundary","After"]
    full = folder / ("full."+ext)
    slim = folder / ("slim."+ext)
    assert both(full,names)==both(slim,names)
    print("MATCH full and shallow",ext,flush=True)
    for path in (full, slim, folder/("from16."+ext)):
        expected = names.copy() if path.exists() else []
        for number,exe in [("16",old),("17",new)]:
            label = "Edit"+number
            create(label,path)
            expected.append(label)
            both(path, expected)
            print("MATCH",path.name,"saved by",number,"seen by both",expected,flush=True)
