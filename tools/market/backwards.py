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

    for name,digest in versions.items():
        version=name.split("-")[1]
        app=fetch("https://github.com/FELIXDAD/BetterEffects/releases/download/v"+version+"/"+name,digest)
        root=Path(version)
        zipfile.ZipFile(app).extractall(root)
        globals()["bae"]=next(root.rglob("bae.exe")).resolve()
        os.environ["BAE_HOME"]=str((Path("home")/version).resolve())
        info=cli("info",pkg)
        assert [a["key"] for a in info["asks"]]==["project:write"]
        cli("install",pkg,"--approve",info["approval"])
        cli("remove",pid)
        print("PASS",version,"install/remove")
versions={'BAE-0.2.15-x86_64-windows.zip': 'aa0fb05327463a9da999d5c0ff12b813dabbc70ccab96f4fde5c4425c0bf656e', 'BAE-0.2.14-x86_64-windows.zip': '0b80e81208970202f1cd7aa45c59801cb8a70368d430f01f0000a903d257f385', 'BAE-0.2.13-x86_64-windows.zip': '5ffec5b74a3bf8bf9bcc2a0880772e097fa608bb33d2434aafdad64da89790d4', 'BAE-0.2.12-x86_64-windows.zip': 'a20bdff94b4296983a2b973610de5f8692a8acac78e707259b7ae54ca88fda65', 'BAE-0.2.11-x86_64-windows.zip': '1474c7476506c60c617292bf968213a242447da5fc2a6339dd121f6a5cdf102b', 'BAE-0.2.10-x86_64-windows.zip': 'd02aa7c3d2c6033ebd3de9e3f945966a05591f8bbd1fece8d09dc25babb983b9', 'BAE-0.2.9-x86_64-windows.zip': 'be8aae1e4ba6c0e7d1b1bd040fc0938b65ed95239ce41e0945c80228a31497e2', 'BAE-0.2.8-x86_64-windows.zip': '98b5a5837e664eb9ccd2db5505ea4c05c587642bd659c3e0df6a02bff28c06a2'}
physics()
