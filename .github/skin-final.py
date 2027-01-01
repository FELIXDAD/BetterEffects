import os
from pathlib import Path
import json
import subprocess as sp
import sys
import re
import struct
import math
from collections import defaultdict

out = Path("out-skin")
out.mkdir(exist_ok=True)
shots = out / "shots"
shots.mkdir(exist_ok=True)
data = out / "frames"
data.mkdir(exist_ok=True)
windows = os.name == "nt"
suffix = ".exe" if windows else ""
app = Path("target/debug") / ("bae" + suffix)
sha = os.environ["GITHUB_SHA"]
test = "ui_frame_times_on_a_600_layer_project"
def run(*command, **kwargs):
    return sp.run(command, check=True, **kwargs)

def patch(path, before, after):
    p=Path(path)
    text=p.read_text()
    assert text.count(before)==1,(path,before)
    p.write_text(text.replace(before,after))
def instrument():
    p=Path("crates/bae-ui/src/settings.rs")
    s=p.read_text()
    needle="        self.skin_hover = skins::Hover::default();"
    assert s.count(needle)==1
    p.write_text(s.replace(needle,needle+'''
            if let Ok(mode) = std::env::var("BAE_QA_PICKER") {
                self.skin_hover.open = mode != "closed";
                if mode == "custom" {
                    self.duplicate_skin(crate::skin::preset("bae-slate").unwrap());
                    self.confirm_layout = false;
                }
            }
    '''))
    p=Path("crates/bae-ui/src/settings/skins.rs")
    p.write_text(p.read_text().replace("    fn duplicate_skin(", "    pub(super) fn duplicate_skin("))
    
    patch("apps/bae/src/headless.rs","    let workspaces = workspace.workspaces();","""    if std::env::var_os("BAE_QA_CHOICE").is_some() {
        workspace.offer_performance_level(true);
        workspace.set_graphics_cards(gpu);
    }
    let workspaces = workspace.workspaces();""")
    patch("apps/bae/src/headless.rs","        let frame_start = Instant::now();","""        let frame_start = Instant::now();
        if frame == 10 && std::env::var("BAE_QA_CHOICE").as_deref() == Ok("bae") {
            assert_eq!(workspace.active_workspace(), "user:bae-slate");
            let ids = workspace.open_panels();
            for name in ["project", "composition", "effects", "properties", "timeline"] {
                assert!(ids.iter().any(|id| id.kind() == name), "{name} missing from {ids:?}");
            }
            println!("Starter panels {ids:?}");
        }""")
    patch("apps/bae/src/ui/workspace.rs","        let done = window.show(ctx, &self.graphics_cards.1, machine);","""        let mode = std::env::var("BAE_QA_CHOICE").unwrap();
        window.appearance = Some(mode != "welcome-classic");
        let done = mode == "bae" || window.show(ctx, &self.graphics_cards.1, machine);""")
def picker():
    out=shots
    out.mkdir(exist_ok=True)
    for mode in ["closed","picker","custom"]:
        path=out/(mode+".bmp")
        env=dict(os.environ,BAE_SMOKE_DEMO="1", BAE_SMOKE_FIXED_TIME="1",BAE_GPU_VALIDATION="0", BAE_LANG="zh",BAE_SMOKE_SIZE="1600x900",BAE_SMOKE_SCALE="1",BAE_SMOKE_SCREENSHOT=str(path),BAE_SMOKE_SKIN="adobe" if mode=="closed" else "bae-slate",BAE_SMOKE_INVOKE='app.settings{"page":"appearance"}',BAE_QA_PICKER=mode)
        sp.run(["target/debug/bae","--headless","--smoke-test","45"],check=True,env=env,timeout=140)
        assert path.stat().st_size>=1600*900*4
    
def choose():
    picker()
    for mode in ("welcome-classic","welcome-bae"):
        shot(mode,"1440x900",False,BAE_QA_CHOICE=mode)
    shot("welcome-1366-125","1093x614",False,"1.25",BAE_QA_CHOICE="welcome-classic")
    shot("welcome-1280-150","853x480",False,"1.5",BAE_QA_CHOICE="welcome-classic")
    for demo in (False,True):
        for size in ("1440x900","2560x1440"):
            name = ("demo-" if demo else "empty-")+size
            shot(name,size,demo,BAE_QA_CHOICE="bae")
def shot(name,size,demo=True,scale="1",mode="darkest",**extra):
    path = shots / (name + ".bmp")
    env=dict(os.environ, BAE_SMOKE_FIXED_TIME="1", BAE_GPU_VALIDATION="0", BAE_LANG="zh", BAE_SMOKE_SIZE=size, BAE_SMOKE_SCALE=scale, BAE_SMOKE_APPEARANCE=mode, BAE_SMOKE_SCREENSHOT=str(path), BAE_SMOKE_SKIN="adobe", **extra)
    if demo: env["BAE_SMOKE_DEMO"]="1"
    else: env["BAE_SMOKE_INVOKE"]=""
    print("Capture",name, flush=True)
    run(str(app),"--headless","--smoke-test","24" if name.startswith("welcome") else "12",env=env,timeout=140)
    w,h = [int(x) for x in size.split("x")]
    assert path.stat().st_size>=w*h*4
def captures(variant):
    for mode in ("darkest","dark","light"):
        for scale in ("1","1.5","2"):
            shot(f"{variant}-{mode}-{scale}","1600x900",True,scale,mode)
def build(label,n):
    run("git","checkout","--detach",f"{sha}^{n}")
    print("Head",label,sp.check_output(["git","rev-parse","HEAD"],text=True).strip(),flush=True)
    if label=="full":
        instrument()
        patch("apps/bae/src/shell/skin_files.rs","pub(super) fn restore(","pub(crate) fn restore(")
    startup = "    if let Ok(case) = std::env::var(\"BAE_QA_START\") {\n        use bae_prefs::{Preferences, keys};\n        use bae_ui::skin::Skin;\n        let home = std::path::Path::new(\"out-skin/starts\");\n        let dirs = AppDirs::under_root(home);\n        if case == \"prepare\" {\n            let mut p = Preferences::default();\n            let folder = dirs.data.join(\"Skins\");\n            std::fs::create_dir_all(&folder).unwrap();\n            std::fs::write(home.join(\"0.json\"), b\"{}\").unwrap();\n            for n in 1..=10 {\n                let id = format!(\"custom-{n}\");\n                let zip = home.join(format!(\"{n}.zip\"));\n                let skin = Skin::from_path(&id, &zip).unwrap();\n                assert_eq!(skin.resources.background.as_ref().unwrap().size, [3840,2160]);\n                std::fs::copy(&zip, folder.join(format!(\"{}.zip\", skin.resource_id()))).unwrap();\n                p.set_custom_skin(&id, skin.to_json());\n                if n == 1 || n == 10 {\n                    std::fs::write(home.join(format!(\"{n}.json\")), serde_json::to_vec(&p.to_json()).unwrap()).unwrap();\n                }\n            }\n            return ExitCode::SUCCESS;\n        }\n        let count = case.split('-').next().unwrap();\n        let data = std::fs::read(home.join(format!(\"{count}.json\"))).unwrap();\n        let (mut prefs, bad) = Preferences::from_json(&serde_json::from_slice(&data).unwrap());\n        assert!(bad.is_empty());\n        assert_eq!(prefs.custom_skins().count(), count.parse::<usize>().unwrap());\n        let selected = case.ends_with(\"-active\");\n        if selected { prefs.set(keys::SKIN, \"custom-1\"); }\n        let start = std::time::Instant::now();\n        std::hint::black_box(shift_down());\n        let notice = crate::shell::skin_files::restore(Some(&dirs), &prefs);\n        bae_ui::settings::apply(&prefs);\n        let ns = start.elapsed().as_nanos();\n        assert!(notice.is_none(), \"{notice:?}\");\n        let loaded = prefs.custom_skins().filter(|(_,v)| Skin::resources_loaded(Skin::resource_key(v).unwrap())).count();\n        assert_eq!(loaded, usize::from(selected));\n        std::fs::write(home.join(\"sample.txt\"),format!(\"{ns} {loaded}\")).unwrap();\n        return ExitCode::SUCCESS;\n    }\n" if label=="full" else "    if std::env::var_os(\"BAE_QA_START\").is_some() {\n        let prefs = bae_prefs::Preferences::default();\n        let start = std::time::Instant::now();\n        bae_ui::settings::apply(&prefs);\n        let ns = start.elapsed().as_nanos();\n        std::fs::write(\"out-skin/starts/sample.txt\",format!(\"{ns} 0\")).unwrap();\n        return ExitCode::SUCCESS;\n    }\n"
    before="    console::attach_parent_console();"
    patch("apps/bae/src/startup.rs",before,before+"\n"+startup)
    patch("apps/bae/src/document.rs", "            bae_platform::VERSION\n", '            "0.2.18"\n')
    run("cargo","build","--locked","-p","bae","--config",'profile.dev.package."*".opt-level=0',"--config","profile.dev.debug=false")
    run("git","restore","--worktree","--","apps/bae/src","crates/bae-ui/src/settings.rs","crates/bae-ui/src/settings/skins.rs")
def pixels():
    report = {}
    for previous in sorted(shots.glob("parent-*.bmp")):
        current = shots / previous.name.replace("parent","classic")
        a,b = previous.read_bytes(), current.read_bytes()
        assert a[:54] == b[:54] and len(a)==len(b) and struct.unpack_from("<I",a,10)[0]==54
        count, largest = 0, 0
        if a != b:
            for i in range(54,len(a),4):
                if a[i:i+4] != b[i:i+4]:
                    count += 1
                    largest = max(largest, *(abs(x-y) for x,y in zip(a[i:i+4],b[i:i+4])))
        report[previous.name] = (count, largest)
        print(previous.name, "pixels, maximum delta", report[previous.name])
    (shots/"differences.json").write_text(json.dumps(report,indent=2))
    assert len(report)==9 and all(item == (0,0) for item in report.values())

def start_times(label):
    import zlib,zipfile,statistics
    folder=out/"starts"
    folder.mkdir(exist_ok=True)
    def launch(case):
        run(str(app),env=dict(os.environ,BAE_QA_START=case),timeout=120)
    def chunk(tag,data):
        return struct.pack(">I",len(data))+tag+data+struct.pack(">I",zlib.crc32(tag+data))
    if label=="full":
        header=chunk(b"IHDR",struct.pack(">2I5B",3840,2160,8,2,0,0,0))
        for i in range(1,11):
            stripes=(b"\x00"+bytes([i*13,57,79])*3840)*2160
            png=b"\x89PNG\r\n\x1a\n"+header+chunk(b"IDAT",zlib.compress(stripes,1))+chunk(b"IEND",b"")
            with zipfile.ZipFile(folder/f"{i}.zip","w",compression=zipfile.ZIP_STORED) as f:
                f.writestr("skin.toml",f"skin_version=2\nname='Sample {i}'\n[background]\nfile='background.png'\nblur=0\n")
                f.writestr("background.png",png)
        launch("prepare")
    cases=["0","1-active","10-active","1","10"] if label=="full" else ["0"]
    values={case:[] for case in cases}
    for _ in range(3):
        for case in cases:
            launch(case)
            ns,loaded=map(int,(folder/"sample.txt").read_text().split())
            values[case].append(ns)
            print(label,case,ns,"ns",loaded,"archives",flush=True)
    (shots/f"{label}-startup.json").write_text(json.dumps(values))

if __name__=="__main__":
    action,*args=sys.argv[1:]
    globals()[action](*args)
