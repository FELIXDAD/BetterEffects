"""Temporary release checks, hosted ephemeral runners only."""
import hashlib
import json
import mmap
import os
from pathlib import Path
import re
import socketserver
import struct
import subprocess as sp
import sys
import threading
import zipfile

from mcp import Mcp, first, read_json

win = sys.platform == "win32"
os.environ.update(BAE_HOME=str(Path("home").resolve()), BAE_LANG="en", YZ_DEPTHPRO2_NO_PROMPT="1")
sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
yz = "https://github.com/LEAFCHINA/yz-depth-pro-2/releases/download/v0.1.2/YZ-Depth-Pro2-v0.1.2-"
osid = ["macos-arm64","windows-x64"]
digests = ["4d84588ce020e0a477e7f2e959943752ef022e93629d7b9eef48948b8b7bf6d6","3661ef1b918f594ffe20bf66a3eca505cfb148a6ae7e0db7c52b571ba69d5a19"]
def fetch(url, digest):
    dest = Path(url.split("/")[-1])
    sp.run(["curl","-fsSL","--retry","3","-o",dest,url], check=True)
    assert hashlib.sha256(dest.read_bytes()).hexdigest()==digest
    print(dest, digest)
    return dest

def depth_zip(index):
    a=fetch(yz + osid[index] + ".zip",digests[index])
    d=Path("scan")/osid[index]
    with zipfile.ZipFile(a) as z:
        assert sum(t.file_size for t in z.infolist()) < 16*1024**2
        for t in z.infolist():
            assert not (t.filename.startswith(("/","\\")) or ":" in t.filename or ".." in t.filename or (t.external_attr >> 28)==10)
        z.extractall(d)
    a.rename(d/a.name)
    return d

if sys.argv[1]=="scan":
    for i in [0,1]:
        depth_zip(i)
    choices=sorted(Path("C:/ProgramData/Microsoft/Windows Defender/Platform").glob("*/MpCmdRun.exe"))
    tool=choices[-1] if choices else Path("C:/Program Files/Windows Defender/MpCmdRun.exe")
    print(tool)
    p=sp.run([tool,"-Scan","-ScanType","3","-File",Path("scan").resolve(),"-DisableRemediation"],capture_output=True, text=True, errors="replace", timeout=540)
    print(p.stdout,p.stderr,p.returncode)
    assert p.returncode==0 and re.search("found no threats|no threats found",p.stdout+p.stderr,re.I)
    sys.exit()

prefix="https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.16/BAE-0.2.16-"
if win:
    app=fetch(prefix+"x86_64-windows.zip","42cd8d6b54365643fd9c3b3532e6cef4396d990b363e8c9be1573c63ccf7b298")
    zipfile.ZipFile(app).extractall("release")
    bae=next(Path("release").rglob("bae.exe")).resolve()
else:
    app=fetch(prefix+"aarch64-macos.dmg","9d9fb8ee7c0acdfa372de5c2dd1d4bc3519f5ceae6b0fe57ae35a51e7f1e09b5")
    sp.run(["hdiutil","attach","-quiet","-nobrowse","-mountpoint",Path("release").resolve(),app],check=True)
    bae=Path("release/BAE.app/Contents/MacOS/bae").resolve()
sp.run([bae,"--version"],check=True)

def physics():
    pid="hymbig666-debug.physics-drop"
    url="https://github.com/hymbig666-debug/bae-physics-drop/releases/download/v2.0.0/"+pid+"-2.0.0.baeplugin"
    src={
    "LICENSE": "90a827e8525b21aa9ed2c1efe7981f5681a8861b",
    "README.md": "f9be620731d8caa96d711a053f0ae833e66f7515",
    "bae-plugin.toml": "be3250b3a980c6b0bcc16e397d34227d4c4a605c",
    "images/cover.jpg": "8409713f487557fa72553ada48a66850fb4c450c",
    "images/demo-drop.jpg": "4f745ef36ae736aa38a1fcc5ab1a7b7115ce0545",
    "images/demo-explode.jpg": "998acb9a673680e2fce1bfb1da17c0da1b800120",
    "images/demo-magnet.jpg": "02a048c84f47c26fd89154517fb0bd0e4d8d04d0",
    "images/demo-rain.jpg": "e5a6d067a0be674791bccb495e9bb02907ad9a37",
    "locales/zh-CN.toml": "9a7640567ef61bcde5db8d0ff5c1d385529ca565",
    "schemas/clear.json": "06eae87a139c34044a031e9446085569058a0b0c",
    "schemas/drop.json": "1eeb5a8dc861186691f819784297b245c8f02b33",
    "schemas/explode.json": "ef4aa414d6dcab491dc3a3965ef2f9829f517c16",
    "schemas/magnet.json": "20e0629a3582281e0cfee6820ea33be735e084a1",
    "schemas/rain.json": "1eeb5a8dc861186691f819784297b245c8f02b33",
    "scripts/main.js": "ca36cfa07b41f789e56d068bde22c13512883a9a"
}
    pkg=fetch(url,"58c048e3035d2a8a72aaff34e0c46cfe714ea751aec9230c8d5471ed3d3d7161")
    with zipfile.ZipFile(pkg) as z:
        for i in z.infolist():
            if not i.is_dir():
                name=i.filename
                if name not in src and "/" in name:
                    name=name.split("/",1)[1]
                b=z.read(i)
                assert hashlib.sha1(f"blob {len(b)}\0".encode()+b).hexdigest()==src.pop(name),name
        assert set(src)<= {"README.md"},src
    print("Release contents matched the reviewed Git blobs")
    def cli(*args,code=0):
        p=sp.run([bae,"plugin",*args,"--json"],capture_output=True,text=True,encoding="utf-8",timeout=60)
        print(p.returncode, p.stdout[:1300],p.stderr[-300:])
        assert p.returncode==code
        return read_json(p.stdout)
    cli("release-entry",pkg,"--url",url,"--no-follow","--shelf","script/keyframe","--market","candidate")
    info=cli("info",pkg)
    assert [a["key"] for a in info["asks"]]==["project:write"]
    cli("install",pkg,code=3)
    cli("install",pkg,"--approve",info["approval"])
    try:
        m=Mcp(bae,os.environ["BAE_HOME"])
        try:
            def script(s):
                raw=m.text("script_run",source=s)
                print(raw[:600])
                return first(read_json(raw),"result")
            layer=script("var c=app.project.items.addComp('Test',640,360,1,4,25); var l=c.layers.addSolid([1,0,0],'TestLayer',32,32,1); l.position.setValueAtTime(0.2,[111,123]);l.position.setValueAtTime(2,[122,144]); [l]")[0]["layer"]
            tools=[t["name"] for t in m.call("tools/list",{})["tools"] if "physics" in t["name"]]
            print(tools)
            name=next((x for x in tools if x.endswith("_drop")),"plugin_hymbig666-debug_physics-drop_drop")
            print("BAKE",m.text(name,layers=[layer],duration=0.4)[:400])
            inspect="var l=app.project.layerByPath("+json.dumps(layer)+"); [l.position.numKeys,l.rotation.numKeys,l.scale.numKeys,l.position.keyValue(1),l.position.keyValue(l.position.numKeys)]"
            baked=script(inspect)
            assert baked[:3]==[12,11,11] and baked[-1][:2]==[122,144],baked
            print("UNDO",m.text("history_undo")[:300])
            restored=script(inspect)
            assert restored[:3]==[2,0,0] and restored[3][:2]==[111,123] and restored[4][:2]==[122,144],restored
        finally:
            m.close()
    finally:
        cli("remove",pid)
        assert not list(Path("home").rglob(pid+"/**/bae-plugin.toml"))
    print("PASS install, bake, undo, remove")

def depth():
    folder=depth_zip(int(win))
    plug=next(folder.rglob("DepthPro2.aex" if win else "YZDepthPro2.plugin"))
    runner=next(Path("release").rglob("bae-aex-runner.exe" if win else "bae-aex-runner")).resolve()
    if not win:
        (plug/"Contents/MacOS/YZDepthPro2").chmod(0o755)
    state=(Path(os.environ["LOCALAPPDATA"]) if win else Path.home()/"Library/Application Support")/"BAE/DepthPro2"
    state.mkdir(parents=True,exist_ok=True)
    # Exercise the native renderer with deterministic depth data. No licensed weights.
    observed=[]
    class Fixture(socketserver.StreamRequestHandler):
        def handle(self):
            n=struct.unpack(">I",self.rfile.read(4))[0]
            assert n < 65536
            r=json.loads(self.rfile.read(n))
            if r["cmd"]=="infer":
                assert r["allow_download"] is False
                name=r["shm_name"]
                assert r["width"]==r["height"]==64 and r["shm_size"]==65536
                assert r["out_offset"]==49152
                if win:
                    assert re.fullmatch(r"Local\\bae_dp2_\d+_\d+",name)
                    mm=mmap.mmap(-1,65536,tagname=name)
                else:
                    path=Path(name)
                    assert path.resolve().parent==(state/"shm").resolve()
                    assert re.fullmatch(r"bae_dp2_\d+_\d+\.shm",path.name)
                    with path.open("r+b") as f:
                        mm=mmap.mmap(f.fileno(),65536)
                with mm:
                    mm[49152:]=struct.pack("<4096f",*[0.01+i/4096 for i in range(4096)])
                observed.append((r["tier"],r["fov_mode"]))
            else:
                assert r["cmd"]=="ping"
            b=json.dumps(dict(ok=True,status="done",focal_length_px=60)).encode()
            self.wfile.write(struct.pack(">I",len(b))+b)
    with socketserver.TCPServer(("127.0.0.1",0),Fixture) as server:
        (state/"daemon.json").write_text(json.dumps(dict(version=1,pid=os.getpid(),host="127.0.0.1",port=server.server_address[1],token="fixture")))
        threading.Thread(target=server.serve_forever,daemon=True).start()
        p=sp.run([runner,"try",plug.resolve()],capture_output=True,text=True,encoding="utf-8",errors="replace",timeout=100)
        server.shutdown()
        print(p.stdout,p.stderr[-800:],observed)
        logs=(state/"plugin.log").read_text()
        print(logs[-900:])
        assert p.returncode==0 and all(depth+": rendered" in p.stdout for depth in ("Eight","Sixteen","Float"))
        assert observed and "inferred 64x64" in logs and "render error" not in logs
        print("PASS released native plug-in in BAE 0.2.16, synthetic depth input; no model inference")
if sys.argv[1]=="physics":
    physics()
else:
    depth()
