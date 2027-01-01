"""Reproducible UI fixtures for Actions. Never run on a desktop with real preferences."""
import os, subprocess as sp, sys, json
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true"
base=Path("screenshots")
base.mkdir(exist_ok=True)
op=sys.argv[1]
def replace(name, source, after):
    file=Path(name)
    body=file.read_text(encoding="utf-8")
    assert source in body,source
    file.write_text(body.replace(source,after,1),encoding="utf-8")

if op=="fixture":
    settings="crates/bae-ui/src/settings.rs"
    replace(settings,"        self.draft = current.clone();","""        self.draft = current.clone();
        let card = "NVIDIA GeForce RTX 4060 Laptop GPU";
        self.set_graphics_cards(vec![card.to_owned()], card);
        self.installed_ram = Some(32 << 30);
        self.set_levels(Levels { automatic: "high", details: |_| Vec::new() });
        self.draft.set(bae_prefs::keys::PERFORMANCE_LEVEL, "high");
        if std::env::var_os("EXAMPLE_OPEN_DETAILS").is_some() {
            self.open_folds.push("Details");
        }""")
    replace(settings,"        self.memory_bar = bar;","""        let _ = bar;
        let gb = 1u64 << 30;
        self.memory_bar = MemoryBar {
            total: 8 * gb,
            parts: vec![("BAE".to_owned(), 3*gb, String::new()),
                (tr("Plug-ins").to_owned(), 2*gb, String::new()),
                (tr("Other programs").to_owned(), gb, String::new())],
            free: Some((tr("Free").to_owned(), 2*gb)),
        };""")
    replace("apps/bae/src/headless.rs","time: Some(start.elapsed().as_secs_f64()),","time: Some(frame as f64 / 12.),")
elif op=="show":
    from PIL import Image,ImageChops
    phase=sys.argv[2]
    output=base/phase
    output.mkdir(exist_ok=True)
    job=Path("prefs-"+phase).resolve()
    job.mkdir(exist_ok=True)
    cases=[
        ("prefs-en","en",1,"980x870",False),
        ("prefs-zh","zh-CN",1,"980x870",False),
        ("prefs-en-expanded","en",1,"980x870",True),
        ("prefs-zh-expanded","zh-CN",1,"980x870",True),
        ("prefs-en-narrow","en",1.25,"936x638",False),
        ("prefs-zh-narrow","zh-CN",1.25,"936x638",False),
    ]
    bad=[]
    for name,lang,dpi,size,details in cases:
        temp=job/(name+".bmp")
        env=dict(os.environ,BAE_HOME=str(job/"home"),BAE_LANG=lang,BAE_SMOKE_SCALE=str(dpi),BAE_SMOKE_SIZE=size,BAE_SMOKE_INVOKE='app.settings{"page":"memory_cpu"}',BAE_SMOKE_SCREENSHOT=str(temp))
        if details: env["EXAMPLE_OPEN_DETAILS"]="1"
        try:
            r=sp.run(["target/debug/bae.exe","--headless","--smoke-test","11"],env=env,capture_output=True,timeout=140)
            if r.returncode or not temp.exists():
                print((r.stdout+r.stderr).decode("utf-8","replace")[-1400:])
                raise AssertionError((name,r.returncode))
            frame=Image.open(temp).convert("RGB")
            frame.save(output/(name+".png"))
            old=base/"before"/(name+".png")
            if phase=="after" and old.is_file():
                diff=ImageChops.difference(Image.open(old).convert("RGB"),frame)
                changed=sum(1 for p in diff.getdata() if max(p)>0)
                print("RESULT",name,dpi,"changed pixels",changed,"box",diff.getbbox(),flush=True)
        except Exception as ex:
            print("RESULT",name,str(ex),flush=True)
            bad.append(name)
    assert not bad,bad
