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

if sys.argv[1]=="verify":
    for i in [1]:
        depth_zip(i)
    choices=sorted(Path("C:/ProgramData/Microsoft/Windows Defender/Platform").glob("*/MpCmdRun.exe"))
    tool=choices[-1] if choices else Path("C:/Program Files/Windows Defender/MpCmdRun.exe")
    print(tool)
    p=sp.run([tool,"-Scan","-ScanType","3","-File",Path("scan").resolve(),"-DisableRemediation"],capture_output=True, text=True, errors="replace", timeout=540)
    print(p.stdout,p.stderr,p.returncode)
    assert p.returncode==0 and re.search("found no threats|no threats found",p.stdout+p.stderr,re.I)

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

def depth():
    folder=Path("scan/windows-x64")
    plug=next(folder.rglob("DepthPro2.aex" if win else "YZDepthPro2.plugin"))
    runner=next(Path("release").rglob("bae-aex-runner.exe" if win else "bae-aex-runner")).resolve()
    if not win:
        (plug/"Contents/MacOS/YZDepthPro2").chmod(0o755)
    state=(Path(os.environ["LOCALAPPDATA"]) if win else Path.home()/"Library/Application Support")/"BAE/DepthPro2"
    state.mkdir(parents=True,exist_ok=True)
    # Supply only a missing-model response. No network request or model consent.
    observed=[]
    class Fixture(socketserver.StreamRequestHandler):
        def handle(self):
            n=struct.unpack(">I",self.rfile.read(4))[0]
            assert n < 65536
            r=json.loads(self.rfile.read(n))
            if r["cmd"]=="infer":
                assert r["allow_download"] is False
                observed.append((r["tier"],r["fov_mode"]))
            else:
                assert r["cmd"]=="ping"
            answer=dict(ok=False,status="download_required",missing=[]) if r["cmd"]=="infer" else dict(ok=True,status="done")
            b=json.dumps(answer).encode()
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
        assert len(observed)==1 and "headless mode: declined automatic download" in logs
        assert not any(state.rglob("*.pt")) and not any(state.rglob("*.part"))
        print("PASS headless decline, only one model request over three depths, no download")
def verify():
    from unittest.mock import patch
    import runpy
    import io
    d=next(Path("scan/windows-x64").rglob("downloads.py"))
    b=d.read_bytes().replace(b"\r\n",b"\n")
    assert hashlib.sha1(f"blob {len(b)}\\0".replace("\\0",chr(0)).encode()+b).hexdigest()=="fdac9576e72ce2097be746dca506ebb1d0d2e058"
    code=runpy.run_path(str(d))
    raw=b"local-test-data"
    expected=hashlib.sha256(raw).hexdigest()
    folder=Path("fixtures")
    ensure=code["ensure_checkpoint"]
    def load(data,progress=None):
        response=io.BytesIO(data)
        response.headers={"Content-Length":str(len(data))}
        with patch("urllib.request.urlopen",return_value=response):
            ensure(folder,"checkpoint.dat","https://example.invalid/fixture","test",len(raw),expected_sha256=expected,on_progress=progress)
    for wrong in [b"too-short",b"!"*len(raw)]:
        try: load(wrong)
        except code["ChecksumMismatchError"]: pass
        else: raise RuntimeError("bad checkpoint accepted")
        assert not list(folder.iterdir())
    def cancel(*args): raise OSError("test disconnect")
    try: load(raw,cancel)
    except code["DownloadCancelledError"]: pass
    else: raise RuntimeError("disconnect ignored")
    assert not list(folder.iterdir())
    load(raw)
    final=folder/"checkpoint.dat"
    assert final.read_bytes()==raw
    final.write_bytes(b"corrupt")
    try: load(raw)
    except code["ChecksumMismatchError"]: pass
    else: raise RuntimeError("bad local checkpoint accepted")
    assert final.read_bytes()==b"corrupt"
    print("PASS rejects wrong lengths and digests, cancels cleanly, preserves corrupt local file")
depth()
verify()
