"""Bundle the 14 compiled examples as 20 distinct, verifiable AE kits on CI."""
import os
from pathlib import Path
import platform
import shutil
import subprocess as sp
import hashlib
import examiner

GROUPS = [
    ("artisan_"+tag,"BAE Renderer "+tag.upper(),"GeneralMain") for tag in "abc"
] + [
    ("reader","BAE Three","GeneralMain"),
    ("reader","BAE Three Legacy","LegacyMain"),
    ("reader","BAE Cells","WriterMain"),
    ("reader","BAE Link","ImportMain"),
    ("field_label","BAE Examiner","EffectMain"),
    ("monitor","BAE Queue Answers","GeneralMain"),
    ("tracker","BAE Tracker Answers","GeneralMain"),
    ("frame","BAE Frame Answers","GeneralMain"),
    ("device","BAE Device Answers","EffectMain"),
    ("slider","BAE Slider Answers","EffectMain"),
    ("arbitrary","BAE Arbitrary Answers","EffectMain"),
    ("port","BAE Port Answers","EffectMain"),
    ("sampling","BAE Sampling Answers","EffectMain"),
    ("session","BAE Session Commands","GeneralMain"),
    ("session","BAE Static Only","StaticMain"),
    ("session","BAE Updates Only","UpdatesMain"),
    ("session","BAE Session Answers","EffectMain"),
]


def pack():
    assert os.getenv("GITHUB_ACTIONS")=="true" and platform.system()=="Darwin" and platform.machine()=="arm64"
    out=Path("kits")
    out.mkdir(exist_ok=False)
    base=Path("target/debug")
    custom,deep,session,async_ui=map(int,sp.check_output([base/"probe_flags"],text=True).split())
    flags=examiner.flags()
    for name in ("SHA256SUMS","SOURCES"):
        shutil.copyfile(name,out/name)
    report=[]
    for src,title,symbol in GROUPS:
        lib=base/"examples"/("lib"+src+".dylib")
        assert "_"+symbol in sp.check_output(["nm","-gU",lib],text=True).split(),symbol
        path=out/title/"plug-ins"
        if symbol=="EffectMain":
            kind="eFKT"
            examiner.NAME=title
            pair={"session":(session,async_ui),"port":(custom,0),"sampling":(deep,0),"field_label":flags}.get(src,(0,0))
            examiner.flags=lambda:pair
            data=examiner.resources()
        else:
            kind="AEgx"
            entry=examiner.pascal(symbol)
            data=examiner.resource([(b"kind",b"AEgx"),(b"name",examiner.pascal(title)),
                (b"catg",examiner.pascal("General Plugin")),(b"ma64",entry),(b"mi64",entry)])
        identifier="org.bae.answers."+title.lower().replace(" ","-")
        examiner.make_bundle(lib,path,title,kind,identifier,data)
        bundle=path/(title+".plugin")
        sp.run(["codesign","--verify","--deep","--strict",bundle],check=True)
        executable=bundle/"Contents/MacOS"/title
        assert sp.check_output(["lipo","-archs",executable],text=True).strip()=="arm64"
        report.append("\t".join((src,symbol,title,hashlib.sha256(executable.read_bytes()).hexdigest())))
    (out/"bundles.tsv").write_text("\n".join(report)+"\n")
    sp.run(["tar","-czf","ae-probes.tar.gz","kits"],check=True)


if __name__=="__main__":
    pack()
