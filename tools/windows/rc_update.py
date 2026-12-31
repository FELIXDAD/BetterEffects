"""Exercise the previous releases' update libraries on isolated Actions desktops."""
from pathlib import Path
import hashlib, json, os, re, subprocess as sp, sys, tempfile, time
import shutil, urllib.request, traceback
from seal_package import earlier, unpack, OLD, MAC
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
        if old in ("0.2.13","0.2.14"):
            assert mode=="full"
            expected_old={
                ("0.2.13",True):"a9e27000f4b266406a281d074387b0b55eeb9aaa8ca540c618d48606b715307c",
                ("0.2.13",False):"5ffec5b74a3bf8bf9bcc2a0880772e097fa608bb33d2434aafdad64da89790d4",
                ("0.2.14",True):"a22954d0f892adfcdf6d86b908e1af202a49d5778fb93c2ba7e310a58b6a5fd0",
                ("0.2.14",False):"0b80e81208970202f1cd7aa45c59801cb8a70368d430f01f0000a903d257f385",
            }[(old,MAC)]
            previous=folder/("BAE-"+old+"-"+OLD[0])
            urllib.request.urlretrieve("https://github.com/FELIXDAD/BetterEffects/releases/download/v"+old+"/"+previous.name,previous)
            assert digest(previous)==expected_old
            exe=unpack(previous,folder/"old")
        else:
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

def main():
    assert os.getenv("GITHUB_ACTIONS")=="true" and sys.platform in ("win32","darwin")
    helper=Path(sys.argv[1]).resolve(strict=True)
    old=sys.argv[2]
    assert old in ("0.2.13","0.2.14","0.2.15")
    package=Path("signed").resolve()
    archive=package/("BAE-0.2.16-"+OLD[0])
    os.environ["NO_PROXY"]="127.0.0.1,localhost"
    with tempfile.TemporaryDirectory(prefix="expected-") as tmp:
        exe=unpack(archive,Path(tmp)/"new")
        expected={p.relative_to(root(exe)):digest(p) for p in root(exe).rglob("*") if p.is_file()}
        assert len(expected)>50 and Path(exe.relative_to(root(exe))) in expected
        print("Expected files",len(expected),flush=True)
    serve()
    results=[]
    for mode in (["full","delta"] if old=="0.2.15" else ["full"]):
        try:
            results.append(walk(helper,archive,expected,mode,old))
        except Exception as error:
            traceback.print_exc()
            results.append(dict(mode=mode,prior=old,error=repr(error)))
        Path("update-report.json").write_text(json.dumps(results,indent=2)+"\n")
    assert all(r.get("phase")=="good" for r in results)

if __name__=="__main__":main()
