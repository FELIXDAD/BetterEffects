from pathlib import Path
import subprocess
import sys
import os

test = r"""
use bae_model::{AuthorId,AssetFile,CommandRegistry,Project};
use bae_package::{PackSource,pack};
use serde_json::json;
use std::io::Write;
#[test]
fn copy_and_verify() {
    let dir=tempfile::tempdir().unwrap();
    let media=dir.path().join("plate.mov");
    let mut f=std::fs::File::create(&media).unwrap();
    let page=vec![0x67;1024*1024];
    for _ in 0..256{f.write_all(&page).unwrap();}
    f.sync_all().unwrap();
    drop(f);
    let mut project=Project::new();
    let registry=CommandRegistry::with_builtins();
    let mut run=|id:&str,params|{
        registry.execute(&mut project.stage,&AuthorId::system(),id,params).unwrap();
    };
    run("prim.create",json!({"path":"/clip","prim_type":"Asset"}));
    run("asset.set_file",json!({"path":"/clip","file":AssetFile::from_path(&media,None,false).unwrap()}));
    for _ in 0..3 {
        let target=dir.path().join("film.baez");
        let report=pack(&PackSource::project(&project),&target,&Default::default(),Default::default()).unwrap();
        assert_eq!(report.stats.asset_bytes,256*1024*1024);
        let stats=serde_json::to_value(report.stats).unwrap();
        eprintln!("handoff measured copy {} verify {}",stats["copy_ms"],stats["verify_ms"]);
        std::fs::remove_file(target).unwrap();
    }
}
"""
for repo in (Path("previous"),Path(".")):
    print("copy benchmark",repo.resolve().name,flush=True)
    pack = repo/"crates/bae-package/src/pack.rs"
    if repo.name == "previous":
        old = "    project.write_baez(output, &assets)?;"
        src = pack.read_text(encoding="utf-8")
        assert old in src
        pack.write_text(src.replace(old,'    let now=std::time::Instant::now();\n'+old+'\n    eprintln!("handoff baseline copy {}",now.elapsed().as_millis());'),encoding="utf-8")
    (repo/"crates/bae-package/tests/handoff_speed.rs").write_text(test,encoding="utf-8")
    subprocess.run(["cargo","test","--locked","-p","bae-package","--test","handoff_speed","--","--nocapture"],check=True,cwd=repo,env={**os.environ,"CARGO_TARGET_DIR":str((repo/"target").resolve())})
