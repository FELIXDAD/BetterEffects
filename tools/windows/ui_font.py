"""Fixtures and timing for the UI font check. Only used on disposable CI runners."""
import os, subprocess as sp, sys, json, time
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true"
base=Path("screenshots")
base.mkdir(exist_ok=True)
op=sys.argv[1]
def replace(name, source, after):
    file=Path(name)
    body=file.read_text(encoding="utf-8")
    assert source in body
    file.write_text(body.replace(source,after,1),encoding="utf-8")

theme="crates/bae-ui/src/theme.rs"
if op=="time":
    replace(theme, "    let fonts = find_system_ui_fonts_uncached();", """    let fonts = find_system_ui_fonts_uncached();
    eprintln!("RESULT font discovery {:.3} ms", started.elapsed().as_secs_f64()*1000.);
""")
    if "ink_offset(" in Path(theme).read_text(encoding="utf-8"):
        replace(theme,"    for face in &mut out {","""    let measuring = std::time::Instant::now();
    for face in &mut out {""")
        replace(theme,"    let mut plain = Vec::new();","""    eprintln!("RESULT ink measurement {:.3} ms", measuring.elapsed().as_secs_f64()*1000.);
    for face in &out {
        eprintln!("RESULT face {} {} {:?} shift {:.6}", face.name, face.family, face.weight, face.y_offset_factor);
    }
    let warm = std::time::Instant::now();
    for face in &out {
        std::hint::black_box(ink_offset(std::hint::black_box(face)));
    }
    eprintln!("RESULT resident font data {:.3} ms", warm.elapsed().as_secs_f64()*1000.);
    let mut plain = Vec::new();""")

elif op=="fixture":
    replace("apps/bae/src/updates.rs", "impl Updates {", """impl Updates {
    pub fn preview_on_runner() -> Self {
        let dirs = AppDirs::resolve().unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut product = Product::bae("0.2.16");
        product.releases.clear();
        let updater = Updater::new(product, exe, &dirs, || {});
        updater.set(Status::Ready(Version(0, 2, 17)));
        Self {
            updater, prefs: Arc::default(), place: Err(Problem::NotAPackage), news: None,
            first: false, shown_at: None, next_look: None, asked: true, closed: None,
            open: false, in_the_way: InTheWay::default(), plug_ins: None, height: 0.0,
        }
    }
""")
    replace("apps/bae/src/headless.rs", "    let workspaces = workspace.workspaces();", """    if std::env::var_os("SHOW_TEST_UPDATE").is_some() {
        workspace.updates = Some(crate::updates::Updates::preview_on_runner());
    }
    let workspaces = workspace.workspaces();""")
elif op=="show":
    from PIL import Image,ImageChops
    phase=sys.argv[2]
    output=base/phase
    output.mkdir(exist_ok=True)
    job=Path("example-"+phase).resolve()
    job.mkdir(exist_ok=True)
    fx='window.panel{"id":"effect_controls"}|effect.apply{"layers":["/comps/Main/layers/Star"],"match_name":"ADBE Gaussian Blur 2"},effect.apply{"layers":["/comps/Main/layers/Star"],"match_name":"ADBE Brightness & Contrast 2"}'
    cases=[
        ("update","",1.5,"760x510"),
        ("dialog","motion.comp.composition_settings",1.5,"1070x790"),
        ("queue","motion.add_to_render_queue",1.25,"1380x840"),
        ("home","app.home",1.0,"1220x820"),
        ("timeline",fx,1.5,"1360x850"),
    ]
    bad=[]
    for name,action,dpi,size in cases:
        temp=job/(name+".bmp")
        env=dict(os.environ,BAE_HOME=str(job/"home"),BAE_LANG="zh-CN",BAE_SMOKE_SCALE=str(dpi),BAE_SMOKE_SIZE=size,BAE_SMOKE_INVOKE=action,BAE_SMOKE_SCREENSHOT=str(temp))
        if name in ("dialog","timeline","queue"): env["BAE_SMOKE_DEMO"]="1"
        if name=="update":env["SHOW_TEST_UPDATE"]="1"
        try:
            r=sp.run(["target/debug/bae.exe","--headless","--smoke-test","11"],env=env,capture_output=True,timeout=140)
            if r.returncode or not temp.exists():
                print((r.stdout+r.stderr).decode("utf-8","replace")[-2000:])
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
elif op=="size":
    records=[]
    for label in ["before","after"]:
        records.append(json.loads((base/(label+"-size.json")).read_text())["bytes"])
    print("RESULT Signed binary",records[0],records[1],"delta",records[1]-records[0])
elif op=="bundle":
    bundle=next(path for path in Path("target/dist").glob("**/BAE.app") if path.is_dir())
    size=sum(path.stat().st_size for path in bundle.rglob("*") if path.is_file() and not path.is_symlink())
    (base/(sys.argv[2]+"-bundle-size.json")).write_text(json.dumps({"bytes":size}))
    print("RESULT bundle",sys.argv[2],size)
    if sys.argv[2]=="after":
        delta=size-json.loads((base/"before-bundle-size.json").read_text())["bytes"]
        print("RESULT Mac bundle delta",delta)
        assert delta<=3072,delta
