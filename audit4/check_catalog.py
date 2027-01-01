"""Exercise unmodified release hosts in a fresh BAE_HOME. No key, mirror or injected catalog."""
from pathlib import Path
import argparse, contextlib, hashlib, json, os, re, subprocess as sp, sys, tempfile, tomllib, zipfile

HERE = Path(__file__).resolve().parent
SITES = {"com.loyoi.xfxc": "https://loyoi.com/xfxc",
         "com.leafchina.yz-depth-pro-2": "https://github.com/LEAFCHINA/yz-depth-pro-2/releases/tag/v0.1.2"}
PACK = "org.bae.agent-companions"
MOTION = "market:" + PACK + "/agent-companions"
FP = "520e78b37fc073c36b021898bf25da9cc6ec5d15e7c55dba9994df3415dc069f"
SHA = "e5c9084edb2c68d5032a8c5034d55e8e1d509eaead5dfdf8d7c37c34315e866d"
COVER = "cbe7a87ec5636c83592f5870dc1d4da175e0e768e86753a54519541514827215"
PREVIEW = "0225ec0a45f9350a24eab848357b83cb69bee4400b3e768dc92085d4d0bd10d4"
NEW = set(SITES) | {PACK}
OLD = set(json.loads((HERE / "original.json").read_bytes()))
WIN = sys.platform == "win32"

def root_env(home):
    env = {k:v for k,v in os.environ.items() if not k.startswith(("BAE_", "GH_", "GITHUB_", "ACTIONS_"))}
    env.update(BAE_HOME=str(home), BAE_LANG="en", HOME=str(home), PYTHONUTF8="1")
    return env

def signed(raw, serial):
    # This file was cached by BAE only after production signature verification.
    header, data = raw.split(b'{"',1)
    data = b'{"' + data
    assert b"product BAE-MARKET\n" in header and b"ed25519 " in header
    assert b"version %d\n" % serial in header and b"sha256 " + hashlib.sha256(data).hexdigest().encode() in header
    doc = json.loads(data)
    assert doc["number"] == serial and doc["format"] == 1
    listing = {p["id"]:p for p in doc["plugins"]}
    assert len(listing) == len(doc["plugins"]) and set(listing) == (OLD if serial == 3 else OLD | NEW)
    if serial == 4:
        for i,url in SITES.items():
            assert listing[i]["site"] == url and not listing[i]["versions"]
        pack = listing[PACK]
        assert pack["author"]["name"] == "上善无形、ZipZipPipe"
        assert all("CC BY-NC-SA 4.0" in pack["about"][lang] for lang in ("zh-CN","en"))
        assert pack["shelves"] == ["skin/motion"] and pack["cover"]["sha256"] == COVER
        assert PREVIEW in {s["sha256"] for s in pack["screenshots"]}
        v, = pack["versions"]
        assert v["version"] == "1.0.0" and v["bae"] == ">=0.2.18" and v["level"] == "content" and not v.get("permissions")
        assert v["fingerprint"] == FP and v["package"]["sha256"] == SHA and v["package"]["size"] == 842730
    return doc

def installed(home):
    folder = home / "plugins" / PACK
    record = json.loads((folder/"installed.json").read_bytes())
    assert record["version"] == "1.0.0" and not record.get("approval")
    skin = folder / "1.0.0/skins/agent-companions.toml"
    actors = tomllib.loads(skin.read_text(encoding="utf-8"))["actor"]
    assert {a["who"] for a in actors} == {"agent:claude","agent:gpt","agent:deepseek"}
    for a in actors:
        for name in (a["portrait"], a["idle"]["file"]):
            assert (skin.parent/name).read_bytes().startswith(b"\x89PNG")
    return [a["who"] for a in actors]

def check(exe, home, out, baseline=False):
    out.mkdir(parents=True, exist_ok=True)
    env = root_env(home)
    def run(name, *args, **opts):
        p = sp.run([exe,*args],env={**env,**opts},capture_output=True,timeout=140)
        (out/(name+".log")).write_bytes(p.stdout + b"\n" + p.stderr)
        assert not p.returncode, (name,p.returncode,p.stderr[-240:])
        return p.stdout.decode("utf-8-sig")
    version = run("version","--version").strip()
    match = re.search(r"\b0\.2\.(\d+)\b",version)
    assert match and 7 <= int(match[1]) <= 18,version
    current = int(match[1]) == 18
    found = json.loads(run("search","plugin","search","--json"))
    seen = {p["id"]:p for p in found["plugins"]}
    raw = (home / "cache/market/catalog.signed").read_bytes()
    doc = signed(raw, 3 if baseline else 4)
    assert seen and "org.bae.halftone" in seen and len(seen)==len(found["plugins"])
    if current and not baseline:
        assert set(seen) == OLD | NEW, sorted((OLD | NEW)^set(seen))
        assert all(seen[i]["site"]==url for i,url in SITES.items())
        p = seen[PACK]
        assert p["level"]=="content" and p["version"]=="1.0.0" and not p["permissions"]
    else:
        assert set(seen) == OLD and not (NEW & set(seen)), sorted(OLD ^ set(seen))
    report = dict(host=version, catalog=doc["number"], cached_sha256=hashlib.sha256(raw).hexdigest(),
                  visible=sorted(seen), missing_legacy=sorted(OLD-set(seen)))
    (out/"catalog.json").write_text(json.dumps(report,indent=2),encoding="utf-8")
    print(version, "catalog", doc["number"], "visible",len(seen),flush=True)
    frame = (out/"market.bmp").resolve()
    run("market","--headless","--smoke-test","45",BAE_SMOKE_SIZE="1120x720",
        BAE_SMOKE_PANELS="plugin_market@1120x720",BAE_SMOKE_SCALE="1",BAE_SMOKE_SCREENSHOT=str(frame))
    assert frame.stat().st_size>500000 and frame.read_bytes()[:2]==b"BM"
    return report

@contextlib.contextmanager
def release(number, directory):
    base = Path(directory).resolve()
    version = "0.2."+str(number)
    file = "BAE-"+version+("-x86_64-windows.zip" if WIN else "-aarch64-macos.dmg")
    digest = json.loads((HERE/"releases.json").read_bytes())[file]
    archive = base/file
    sp.run(["curl","-fsSL","--retry","2","--max-time","150","-o",archive,
            "https://github.com/FELIXDAD/BetterEffects/releases/download/v"+version+"/"+file],check=True)
    assert "sha256:"+hashlib.sha256(archive.read_bytes()).hexdigest()==digest
    if WIN:
        with zipfile.ZipFile(archive) as z:
            z.extractall(base/"bin")
        exe, = list((base/"bin").rglob("bae.exe"))
        yield exe
    else:
        mount = base/"image"
        sp.run(["hdiutil","attach","-quiet","-nobrowse","-readonly","-mountpoint",mount,archive],check=True)
        try:
            yield mount/"BAE.app/Contents/MacOS/bae"
        finally:
            sp.run(["hdiutil","detach",mount],check=True)

if __name__=="__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--host",type=Path)
    parser.add_argument("--baseline3",action="store_true",help="Rehearsal only, not a catalog 4 pass")
    args = parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=False)
    if args.host:
        with tempfile.TemporaryDirectory() as work:
            check(args.host.resolve(),Path(work),args.out,args.baseline3)
    else:
        assert not args.baseline3
        failures=[]
        for number in range(17,6,-1):
            try:
                with tempfile.TemporaryDirectory() as work, release(number,work) as exe:
                    home=Path(work)/"home"
                    home.mkdir()
                    report=check(exe,home,args.out/str(number))
                    assert "0.2."+str(number)+" " in report["host"]
            except Exception as e:
                print(number,repr(e),flush=True)
                failures.append(number)
        if failures: raise SystemExit("Failed old builds: "+str(failures))
