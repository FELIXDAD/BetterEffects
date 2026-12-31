#!/bin/bash
set -euo pipefail
out="$RUNNER_TEMP/results"
home="$RUNNER_TEMP/gaps-work"
export CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup"
export HOME="$home/home" BAE_HOME="$home/bae" COLLAB="$home/team"
mkdir -p "$COLLAB"
git fetch --depth 1 https://github.com/FELIXDAD/BetterEffects.git refs/tags/v0.2.13:refs/tags/v0.2.13 refs/tags/v0.2.14:refs/tags/v0.2.14
for version in v0.2.13 v0.2.14 current; do
    tag="$version"
    if [[ $version == current ]]; then tag="$GITHUB_SHA"; fi
    git switch --detach "$tag"
    cat >>apps/bae/src/sharing_followups.rs <<'RUST'

#[test]
fn shared_across_three_releases() {
    let dir = std::path::PathBuf::from(std::env::var_os("COLLAB").unwrap());
    let path = dir.join("Film.bae");
    let case = std::env::var("CASE").unwrap();
    let mut doc = Document::new(None);
    if case == "First" {
        doc.save_as_folder(&path).unwrap();
    } else {
        let start = Instant::now();
        while !dir.join("First").is_file() {
            assert!(start.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(50));
        }
        doc.open(&path).unwrap();
    }
    doc.share(ClientId::new(&case).unwrap(), Arc::new(|| {})).unwrap();
    pump_until(&mut [&mut doc], |d| online(d[0]));
    std::fs::write(dir.join(&case), []).unwrap();
    let names = ["First","Second","Third"];
    pump_until(&mut [&mut doc], |_| names.iter().all(|n| dir.join(n).exists()));
    run(&mut doc,"prim.create",serde_json::json!({"path":format!("/{case}"),"prim_type":"Comp"}));
    pump_until(&mut [&mut doc], |d| d[0].nothing_unconfirmed() && names.iter().all(|n| d[0].stage().prim(&format!("/{n}").parse().unwrap()).is_some()));
    stop(&mut doc);
    eprintln!("{case} sees all three edits");
}

#[test]
fn single_user_project_timings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.bae");
    let mut doc = Document::new(None);
    for i in 0..50 {
        run(&mut doc,"prim.create",serde_json::json!({"path":format!("/Comp{i}"),"prim_type":"Comp"}));
    }
    doc.save_as_folder(&path).unwrap();
    let mut open=Duration::ZERO;
    let mut save=Duration::ZERO;
    for i in 0..20 {
        let mut d=Document::new(None);
        let t=Instant::now();
        d.open(&path).unwrap();
        open+=t.elapsed();
        run(&mut d,"attr.set",serde_json::json!({"path":"/Comp0","attr":"note","value":{"type":"string","value":format!("edit{i}")}}));
        let t=Instant::now();
        d.save().unwrap();
        save+=t.elapsed();
    }
    eprintln!("single editor, 50 comps, mean open {:?}, save {:?}",open/20,save/20);
}
RUST
    if [[ "$version" != v0.2.13 ]]; then
        sed -i '/    fn playback_goes_on_without_a_viewer() {/a\        let bench = Instant::now(); for _ in 0..1000 {' crates/bae-ui-motion/src/session.rs
        sed -i '/    fn playback_goes_on_without_a_viewer() {/,/^    }$/s/^    }$/        } eprintln!("single editor, 90000 playback ticks incl. presentation {:?}", bench.elapsed());\n    }/' crates/bae-ui-motion/src/session.rs
        cargo test --locked -p bae-ui-motion --lib -- playback_goes_on_without_a_viewer --nocapture 2>&1 |tee "$out/play-$version.log"|tail -10
    fi
    cargo test --locked -p bae-shell --lib --no-run --message-format=json > "$home/build-$version.json" 2>"$out/compat-$version.log" || { tail -15 "$out/compat-$version.log"; exit 1; }
    cp "$(jq -r 'select(.executable != null) | .executable' "$home/build-$version.json" |tail -1)" "$home/$version"
    git restore apps/bae/src/sharing_followups.rs crates/bae-ui-motion/src/session.rs
done
pids=()
for spec in 'current First' 'v0.2.14 Second' 'v0.2.13 Third'; do
    read -r version person <<< "$spec"
    CASE="$person" BAE_HOME="$home/$person" "$home/$version" shared_across_three_releases --nocapture > "$out/team-$version.log" 2>&1 &
    pids+=("$!")
done
failed=0
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
cat "$out"/team-*.log
for version in v0.2.14 current; do
    "$home/$version" single_user_project_timings --nocapture 2>&1|tee "$out/solo-$version.log" || failed=1
done
exit "$failed"
