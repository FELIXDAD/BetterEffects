from pathlib import Path
import tempfile, subprocess, json, os, sys
host=Path("target/debug/bae").resolve()
def test(src):
    with tempfile.TemporaryDirectory() as tmp:
        folder=Path(tmp)
        env=dict(os.environ, HOME=tmp, BAE_HOME=tmp, BAE_LANG="en")
        def run(*args, expected=0):
            p=subprocess.run([host,"plugin",*args,"--json"],env=env,text=True,capture_output=True,timeout=45)
            assert p.returncode==expected,(args,p.returncode,p.stdout[-550:],p.stderr[-500:])
            return json.loads(p.stdout[p.stdout.index("{"):])
        subprocess.run([host, "plugin", "check", src],check=True,env=env,timeout=45)
        run("pack",src,"--out",tmp)
        archive,=folder.glob("*.baeplugin")
        info=run("info",archive)
        name=info["id"]
        level="script" if src.name in ("agent-skill","expression") else "content"
        assert info["level"]==level,(name,info)
        approve=[]
        if level=="script":
            run("install",archive,expected=3)
            assert not (folder/"plugins"/name).exists()
            approve=["--approve",info["approval"]]
        run("install",archive,*approve)
        assert run("info",name)["version"]==info["version"]
        run("remove",name)
        print("PASSED sample",name,level)
errors=[]
for path in sorted(Path("check-samples").iterdir()):
    try:
        test(path)
    except Exception as exc:
        print("FAILED",path,repr(exc))
        errors.append(path.name)
assert len(list(Path("check-samples").iterdir()))==6 and not errors,errors
