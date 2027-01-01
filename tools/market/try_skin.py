import os,shutil,tempfile,sys,json
from pathlib import Path
import check,skin_previews
bae=Path("target/debug/bae.exe").resolve()
with tempfile.TemporaryDirectory() as t:
    home=Path(t)/"home"
    src=Path(t)/"night"
    shutil.copytree("plugins/market/night-harbor",src)
    f=src/"bae-plugin.toml"
    f.write_text(f.read_text(encoding="utf-8").replace(">=0.2.18",">=0.2.16"),encoding="utf-8")
    code,info=check.run(bae,home,"info",str(src))
    print("info",code,info)
    assert code==0
    code,installed=check.run(bae,home,"install",str(src))
    print("install",code,installed)
    assert code==0
    try:
        skin_previews.generate(bae,home,dict(kind="skin",cover="author.jpg"),info,Path("capture"))
    except Exception as e:
        print("stderr",getattr(e,"stderr",b"")[-1600:])
        raise
    print("PASS captured",next(Path("capture").glob("*.json")).read_text())
    assert check.run(bae,home,"remove",info["id"])[0]==0
