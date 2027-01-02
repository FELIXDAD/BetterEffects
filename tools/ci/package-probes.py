from pathlib import Path
import runpy, subprocess as sp, hashlib, sys, shutil
core=Path("crates/bae-aex-runner/examples")
kit=Path("kits")
manifest=[
    ("s2","scene","BAE Scene Checks","artisan","GeneralMain",0),
    ("s3","audio","BAE Item Audio","item_audio","EffectMain",0),
    ("s3","fields","BAE Fields","footage_fields","EffectMain",0),
    ("s3","link","BAE Link","aeio_reader","ImportMain",0),
    ("s3","still","BAE Sequence","aeio_reader","StillMain",0),
    ("s3","cells","BAE Cells","aeio_reader","WriterMain",0),
    ("s3","monitor","BAE Monitor","queue_monitor","GeneralMain",0),
    ("s4","arbitrary","BAE Arbitrary Answers","arbitrary_answers","EffectMain",0),
    ("s4","sampling","BAE Sampling Answers","sampling_answers","EffectMain",1<<25),
    ("s4","ports","BAE Port Answers","port_answers","EffectMain",1<<15)
]
workspace=Path(sys.argv[1])
if sys.argv[2]=="prepare":
    workspace.mkdir()
    shutil.copyfile("Cargo.lock",workspace/"Cargo.lock")
    shutil.copyfile("crates/bae-model/src/icc.rs",workspace/"icc.rs")
    (workspace/"lib.rs").write_text("pub mod icc;\n")
    shutil.copytree(core/"examiner",workspace/"examiner")
    cargo='[workspace]\n[package]\nname = "sdk-probes"\nversion = "0.0.0"\nedition = "2024"\n[lib]\nname = "bae_model"\npath = "lib.rs"\n[dependencies]\nafter-effects-sys = "=0.4.0"\n'
    for lib in sorted({p[3] for p in manifest}):
        shutil.copyfile(core/(lib+".rs"),workspace/(lib+".rs"))
        cargo+=f'[[example]]\nname = "{lib}"\ncrate-type = ["cdylib"]\npath = "{lib}.rs"\n'
    (workspace/"Cargo.toml").write_text(cargo)
    sys.exit(0)
m=runpy.run_path("tools/aex-examiner/run.py")
pascal=m["pascal"]
digest=lambda f:hashlib.sha256(f.read_bytes()).hexdigest()
files=[]
for group,key,name,lib,entry,flags in manifest:
    binary=workspace/"target/debug/examples"/("lib"+lib+".dylib")
    assert "_"+entry in sp.check_output(["nm","-gU",binary],text=True).split()
    if entry=="EffectMain":
        kind="eFKT"
        m["resources"].__globals__.update(NAME=name,flags=lambda:(flags,0))
        data=m["resources"]()
    else:
        kind="AEgx"
        props=[(b"kind",b"AEgx"),(b"name",pascal(name)),(b"catg",pascal("General Plugin")),(b"ma64",pascal(entry)),(b"mi64",pascal(entry))]
        data=m["resource"](props)
    folder=kit/group/key/"plug-ins"
    bundle=folder/(name+".plugin")
    identifier="org.bae.examiner."+key if group!="s4" else "org.bae.s4."+lib.replace("_","-")
    m["make_bundle"](binary,folder,name,kind,identifier,data)
    sp.run(["codesign","--verify","--deep","--strict",bundle],check=True)
    files.append("\t".join([group,key,name,lib,entry,digest(core/(lib+".rs")),digest(bundle/"Contents/MacOS"/name)]))
(kit/"bundles.tsv").write_text("\n".join(files)+"\n")
shutil.copyfile("tools/ci/probe-source.txt",kit/"source.txt")
shutil.copyfile(workspace/"Cargo.lock",kit/"Cargo.lock")
