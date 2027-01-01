from pathlib import Path
import os,subprocess as sp
p=Path("crates/bae-ui/src/settings.rs")
s=p.read_text()
needle="        self.skin_hover = skins::Hover::default();"
assert s.count(needle)==1
p.write_text(s.replace(needle,needle+"""
        if let Ok(mode) = std::env::var("BAE_QA_PICKER") {
            self.skin_hover.open = mode != "closed";
            if mode == "custom" {
                self.duplicate_skin(crate::skin::preset("bae-slate").unwrap());
                self.confirm_layout = false;
            }
        }
"""))
p=Path("crates/bae-ui/src/settings/skins.rs")
p.write_text(p.read_text().replace("    fn duplicate_skin(", "    pub(super) fn duplicate_skin("))
sp.run(["cargo","build","--locked","-p","bae","--config",'profile.dev.package."*".opt-level=0',"--config","profile.dev.debug=false"],check=True)
out=Path("out-picker")
out.mkdir(exist_ok=True)
for mode in ["closed","picker","custom"]:
    path=out/(mode+".bmp")
    env=dict(os.environ,BAE_SMOKE_DEMO="1", BAE_SMOKE_FIXED_TIME="1",BAE_GPU_VALIDATION="0", BAE_LANG="zh",BAE_SMOKE_SIZE="1600x900",BAE_SMOKE_SCALE="1",BAE_SMOKE_SCREENSHOT=str(path),BAE_SMOKE_SKIN="adobe" if mode=="closed" else "bae-slate",BAE_SMOKE_INVOKE='app.settings{"page":"appearance"}',BAE_QA_PICKER=mode)
    sp.run(["target/debug/bae","--headless","--smoke-test","45"],check=True,env=env,timeout=140)
    assert path.stat().st_size>=1600*900*4
