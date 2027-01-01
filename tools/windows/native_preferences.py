from pathlib import Path
import json,os,sys,subprocess as sp,time
assert os.environ.get("GITHUB_ACTIONS")=="true"
if sys.argv[1]=="fixture":
    p=Path("apps/bae/src/ui/workspace.rs")
    s=p.read_text(encoding="utf-8")
    a="        // Preferences ▸ Previews ▸ Built-in Replacements."
    assert a in s
    p.write_text(s.replace(a,"""        static OPEN: std::sync::Once = std::sync::Once::new();
        OPEN.call_once(|| {
            if std::env::var_os("EXAMPLE_NATIVE_PREFS").is_some() {
                self.show_settings(Some("memory_cpu"));
            }
        });
"""+a,1),encoding="utf-8")
    sys.exit(0)
from PIL import ImageGrab
phase=sys.argv[1]
folder=Path("screenshots",phase).resolve()
folder.mkdir(exist_ok=True,parents=True)
os.environ["EXAMPLE_NATIVE_PREFS"]="1"
for lang in ["zh-CN","en"]:
    home=Path("example-native-"+phase+"-"+lang).resolve()
    (home/"config").mkdir(parents=True,exist_ok=True)
    env=dict(os.environ,BAE_LANG=lang,BAE_HOME=str(home))
    settings={"startup_repair.enable_home_screen":False,"appearance.language":lang}
    (home/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":settings}))
    if sys.platform=="win32":
        from bae_window import Bae
        os.environ["BAE_LANG"]=lang
        app=Bae(str(Path("target/debug/bae.exe").resolve()),str(home),home=str(home))
        p=app.process
    else:
        p=sp.Popen(["target/debug/bae"],env=env,stdout=(home/"app.txt").open("wb"),stderr=sp.STDOUT)
    try:
        if sys.platform=="win32":app.front()
        time.sleep(11)
        assert p.poll() is None
        image=ImageGrab.grab()
        image.save(folder/("native-"+lang+".png"))
        print("RESULT native desktop",lang,phase,image.size)
    finally:
        if p.poll() is None:p.kill()
        p.wait(8)
