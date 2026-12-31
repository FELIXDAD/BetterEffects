#!/bin/bash
set -euo pipefail
out="$RUNNER_TEMP/results"
export CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup"
export HOME="$RUNNER_TEMP/gaps-work/home" BAE_HOME="$RUNNER_TEMP/gaps-work/bae"
export CLOCK_HZ=$(getconf CLK_TCK)
model=crates/bae-model/src/asset/mounted.rs
ui=crates/bae-ui-motion/src/mounted.rs
pkg=crates/bae-package/src/usage/mounted.rs
trap 'git restore "$model" "$ui" "$pkg"; git switch --detach "$GITHUB_SHA"' EXIT
for version in before after; do
    tag="$GITHUB_SHA"
    if [[ $version == before ]]; then tag=1fffe4d9ccb; fi
    git switch --detach "$tag"
    cat >>"$model" <<'RUST'
pub static READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static LISTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
RUST
    sed -i '/pub fn read(path: .*Self> {/a\        READS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);' "$model"
    sed -i '/let frames = if let Some(seq) = asset.sequence {/a\            bae_model::asset::mounted::LISTS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);' "$pkg"
    cat >>"$ui" <<'RUST'
#[test]
fn continuous_edits_with_a_shared_sequence() {
    use bae_model::{AssetFile,AuthorId,CommandRegistry,Time};
    use bae_model::asset::mounted::{READS, LISTS};
    use serde_json::json;
    use std::fs;
    fn cpu() -> u64 {
        fs::read_to_string("/proc/self/stat").unwrap().split_whitespace()
            .skip(13).take(2).map(|s|s.parse::<u64>().unwrap()).sum()
    }
    let tmp=tempfile::tempdir().unwrap();
    let root=tmp.path();
    let share=root.join("mounted");
    fs::create_dir(&share).unwrap();
    for i in 0..10000 {
        fs::write(share.join(format!("pic{i:05}.png")), [1]).unwrap();
    }
    let source=AssetFile::from_path(&share.join("pic00000.png"),None,false).unwrap();
    let mut stage=Stage::new();
    let mut cmds=CommandRegistry::with_builtins();
    bae_package::register_commands(&mut cmds);
    let run=|stage:&mut Stage,id:&str,args:serde_json::Value| {
        cmds.execute(stage,&AuthorId::system(),id,args).unwrap();
    };
    for (path,ty) in [("/Film","Comp"),("/Film/layers","Folder"),("/Card","Asset")] {
        run(&mut stage,"prim.create",json!({"path":path,"prim_type":ty}));
    }
    run(&mut stage,"asset.set_file",json!({"path":"/Card","file":source}));
    run(&mut stage,"attr.set",json!({"path":"/Card","attr":"kind","value":{"type":"enum","value":"sequence"}}));
    for i in 0..3000 {
        let path=format!("/Film/layers/l{i}");
        run(&mut stage,"prim.create",json!({"path":path,"prim_type":"Layer"}));
        run(&mut stage,"attr.set",json!({"path":path,"attr":"source","value":{"type":"prim_ref","value":"/Card"}}));
        run(&mut stage,"attr.set",json!({"path":path,"attr":"out_point","value":{"type":"time","value":Time::FLICKS_PER_SECOND}}));
    }
    let mount=Mounted::new(&root.join("Film.bae"),&bae_platform::AppDirs::under_root(root),||("lab".into(),false));
    let ctx=egui::Context::default();
    let settle=|| {
        let start=Instant::now();
        while mount.0.state.lock().scanning {
            assert!(start.elapsed()<Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    mount.tick(&ctx,&stage);
    settle();
    assert_eq!(mount.0.state.lock().plan.as_ref().unwrap().files.len(),10000);
    eprintln!("first scan: {} list(s) {} metadata calls",LISTS.swap(0,Ordering::Relaxed),READS.swap(0,Ordering::Relaxed));
    let start=Instant::now();
    let before=cpu();
    for i in 1..=1200 {
        run(&mut stage,"attr.set",json!({"path":"/Film/layers/l0","attr":"opacity","value":{"type":"float","value":(i%90) as f64}}));
        mount.tick(&ctx,&stage);
        std::thread::sleep(Duration::from_millis(50*i).saturating_sub(start.elapsed()));
    }
    settle();
    let ticks=cpu()-before;
    let hz=std::env::var("CLOCK_HZ").unwrap().parse::<f64>().unwrap();
    eprintln!("3000 layers x 10000 sequence members, 1200 edits over {:?}, process CPU {:.2} s, {} directory walks, {} source metadata reads",start.elapsed(),ticks as f64/hz,LISTS.load(Ordering::Relaxed),READS.load(Ordering::Relaxed));
}
RUST
    cargo test --locked -p bae-ui-motion --lib -- continuous_edits_with_a_shared_sequence --nocapture --test-threads=1 2>&1 |tee "$out/scan-$version.log"|tail -20
    git restore "$model" "$ui" "$pkg"
done
