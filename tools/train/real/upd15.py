"""Exercise the previous releases' update libraries on isolated Actions desktops."""
from pathlib import Path
import hashlib, json, os, re, subprocess as sp, sys, tempfile, time
import shutil, urllib.request, traceback
import zipfile
MAC=False
OLD=['x86_64-windows.zip']
def earlier(folder):
    archive=Path.cwd()/"BAE-0.2.15-x86_64-windows.zip"
    assert digest(archive)=="aa0fb05327463a9da999d5c0ff12b813dabbc70ccab96f4fde5c4425c0bf656e"
    with zipfile.ZipFile(archive) as z:z.extractall(folder/"old")
    return folder/"old"/"bae.exe"
from releases_page import Page, downloaded, publish, serve

def digest(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()

def root(exe):
    return exe.parents[2] if MAC else exe.parent

def version(exe, expected):
    value=sp.check_output([exe, "--version"],timeout=60,stderr=sp.STDOUT).decode(errors="replace")
    assert re.search(r"\b"+re.escape(expected)+r"\b",value),value

def inventory(folder):
    return {f.relative_to(folder):digest(f) for f in folder.rglob("*")
            if ".update" not in f.relative_to(folder).parts and f.is_file()}

def install_addons(home,exe):
    folders=[(home/"plugins",home/"data/Scripts")]
    if not MAC:
        folders.append((root(exe)/"Plug-ins",root(exe)/"Scripts"))
    keep={}
    for plugins,scripts in folders:
        plugin=plugins/"UserDuotone"
        shutil.copytree("plugins/market/duotone",plugin)
        assert (plugin/"bae-plugin.toml").is_file()
        scripts.mkdir(parents=True,exist_ok=True)
        script=scripts/"UserScript.jsx"
        script.write_text("var userSaved = 214;\n")
        for f in [script,*plugin.rglob("*")]:
            if f.is_file():keep[f]=digest(f)
    return keep

def walk(helper,archive,expected,mode,old):
    with tempfile.TemporaryDirectory(prefix="update-",dir=Path.cwd()) as temp:
        folder=Path(temp).resolve()
        os.environ["BAE_HOME"]=str(folder/"user")
        assert old=="0.2.15"
        exe=earlier(folder)
        version(exe,old)
        was=inventory(root(exe))
        obsolete=set(was)-set(expected)
        keep=install_addons(folder/"user",exe)
        Page.asked.clear()
        Page.packages.clear()
        assert publish(str(archive))=="0.2.16"
        if mode=="full":
            Page.packages={k:v for k,v in Page.packages.items() if k in (archive.name, archive.name+".sig")}
        wanted=archive.name if mode=="full" else f"BAE-0.2.16-from-0.2.15-{OLD[0].replace('.dmg','.zip')}"
        assert {wanted,wanted+".sig"}<=Page.packages.keys()
        begin=time.monotonic()
        rc=sp.Popen([helper,exe,old],cwd=folder,stdin=sp.DEVNULL)
        assert rc.wait(timeout=240)==0
        files=downloaded()
        assert files==[wanted],files
        state=(root(exe).parent/".BAE-update" if MAC else root(exe)/".update")/"state.json"
        limit=time.monotonic()+120
        while True:
            try:
                status=json.loads(state.read_bytes())
                assert status["phase"] not in ("back","returning"),status.get("why")
                if status["phase"]=="good":
                    assert (status["from"],status["to"])==(old,"0.2.16")
                    break
                wrong=[status["phase"]]
            except (OSError,ValueError) as err:
                wrong=[str(err)]
            assert time.monotonic()<limit,wrong[:5]
            time.sleep(.25)
        # Phase::Good precedes the sweep of files absent from the new archive.
        limit=time.monotonic()+15
        while any((root(exe)/f).exists() for f in obsolete) and time.monotonic()<limit:
            time.sleep(.25)
        remaining=[str(f) for f in obsolete if (root(exe)/f).exists()]
        assert not remaining,remaining[:5]
        assert all(f.is_file() and digest(f)==h for f,h in keep.items())
        actual=inventory(root(exe))
        official={f:h for f,h in actual.items() if root(exe)/f not in keep}
        assert official==expected,([str(f) for f in set(official)^set(expected)][:5],
                                    [str(f) for f in expected if official.get(f)!=expected[f]][:5])
        version(exe,"0.2.16")
        if MAC:
            sp.run(["codesign","--verify","--deep","--strict",root(exe)],check=True)
        assert os.environ["BAE_BUILD_SHA"].encode() in exe.read_bytes()
        result=dict(mode=mode,prior=old,prior_files=sorted(f.as_posix() for f in was),obsolete=len(obsolete),kept=len(keep),asset=wanted,digest=digest(Path(Page.packages[wanted])),files=len(expected),phase=status["phase"],
                    seconds=round(time.monotonic()-begin,3),version="0.2.16",commit=os.environ["BAE_BUILD_SHA"])
        print("RESULT ok",result,flush=True)
        # Allow the installer to finish tidying the old package before removing this private fixture.
        time.sleep(3)
        return result
