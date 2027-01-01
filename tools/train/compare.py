"""Only released archives with published digests, in isolated folders."""
import json, os, sys, tempfile, subprocess as sp, hashlib, urllib.request, time
from pathlib import Path
from seal_package import earlier, unpack, OLD, MAC
assert os.environ.get("GITHUB_ACTIONS")=="true"
base=Path.cwd()
suffix=OLD[0]
digests=json.loads((base/"tools/train/releases.json").read_text())
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    (root/"user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(root/"user"), BAE_HOME=str(root/"layout"))
    archive,=(base/"package").rglob("BAE-0.2.17-"+suffix)
    new=unpack(archive,root/"current")
    assert os.environ["BAE_BUILD_SHA"].encode() in new.read_bytes()
    if sys.argv[1]=="scenes":
        old=earlier(root)
        sp.run([sys.executable,"-u","tools/windows/shipped_shaders.py",new,"scenes","--own","--than",old,"--scenes","tools/windows/shipped_scenes.jsx"],check=True)
    else:
        olds=[]
        for i in [13,14,15,16]:
            v="0.2."+str(i)
            name="BAE-"+v+"-"+suffix
            path=root/name
            for attempt in range(3):
                try:
                    urllib.request.urlretrieve("https://github.com/FELIXDAD/BetterEffects/releases/download/v"+v+"/"+name,path)
                    break
                except OSError:
                    if attempt>=2:raise
                    time.sleep(2)
            sha=hashlib.sha256(path.read_bytes()).hexdigest()
            assert sha==digests[name]
            print(name,sha,flush=True)
            olds.append(unpack(path,root/v))
        sp.run([sys.executable,"-u","tools/versions/versions.py","check",new,*olds,"--out",root/"projects"],check=True)
