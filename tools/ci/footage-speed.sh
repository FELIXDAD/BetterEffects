set -eo pipefail
export GITHUB_WORKSPACE="${GITHUB_WORKSPACE:-$PWD}"
if test -n "$PROOF"; then export GITHUB_WORKSPACE="$PROOF"; fi
cd crates/bae-ui-motion/src
save=$(mktemp -d)
cp project.rs effects/browser.rs tests.rs "$save/"
reset_panels() {
    cp "$save/project.rs" project.rs
    cp "$save/browser.rs" effects/browser.rs
}
trap 'reset_panels; cp "$save/tests.rs" tests.rs' EXIT
cat >> tests.rs <<'RUST'

#[test]
fn footage_idle_panel_cost() {
    let h = Harness::new();
    let mut effects = crate::effects::browser::EffectsPanel::default();
    let mut project = ProjectPanel::default();
    let mut frame = || {
        h.frame("effects", &mut effects, vec![]);
        h.frame("project", &mut project, vec![]);
    };
    for _ in 0..15 { frame(); }
    let mut values = Vec::new();
    for _ in 0..250 {
        let start = std::time::Instant::now();
        frame();
        values.push(start.elapsed().as_nanos());
    }
    values.sort_unstable();
    println!("empty extension list, effects and project per frame: p50={} ns p95={} ns", values[125], values[237]);
}
RUST
python3 - <<'PY'
from pathlib import Path
p = Path("effects/browser.rs")
s = p.read_text()
start = s.index("                if bae_ui::data::has_entries() {\n                    self.footage(")
end = s.index("                }\n",start)+len("                }\n")
p.write_text(s[:start]+s[end:])
p = Path("project.rs")
s = p.read_text()
start = s.index("        if over\n            && (hovering\n                || crate::footage_data::drop_on(")
end = s.index("            light_up(under.map_or",start)
p.write_text(s[:start]+"        if hovering && over {\n"+s[end:])
PY
cargo test --locked -p bae-ui-motion --lib footage_idle_panel_cost -- --nocapture 2>&1 |tee "$GITHUB_WORKSPACE/footage-before.log"
reset_panels
cargo test --locked -p bae-ui-motion --lib footage_idle_panel_cost -- --nocapture 2>&1 |tee "$GITHUB_WORKSPACE/footage-after.log"
grep 'p50=' "$GITHUB_WORKSPACE"/{footage-before,footage-after}.log
