"""On the runner only, measure the changed scopes on the UI thread's CPU clock."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import statistics as stats

scopes = {
    "crates/bae-ui-motion/src/viewer/bar.rs": "bottom_bar",
    "crates/bae-ui-motion/src/timeline/header.rs": "footer",
    "crates/bae-ui-motion/src/timeline/search.rs": "search_ui",
    "crates/bae-ui-motion/src/tools/toolbar.rs": "ui",
    "crates/bae-ui/src/widgets.rs": "workspace_bar",
}
clock = """
pub mod probe_centre {
    use std::{cell::Cell, sync::OnceLock};
    pub static CPU: OnceLock<fn() -> u64> = OnceLock::new();
    pub fn clock() -> u64 {
        CPU.get().unwrap()()
    }
    thread_local! {
        pub static NS: Cell<[u64;5]> = const { Cell::new([0;5]) };
    }
    pub struct Timer(pub usize, pub u64);
    impl Drop for Timer {
        fn drop(&mut self) {
            let time = clock() - self.1;
            let mut numbers = NS.get();
            numbers[self.0] += time;
            NS.set(numbers);
        }
    }
}
"""
probe = """
#[test]
#[ignore]
fn profile_strip_paint_scopes() {
    use bae_ui::probe_centre::{CPU, NS};
    use std::io::Write as _;
    fn thread_ns() -> u64 {
        cpu_time().as_nanos() as u64
    }
    CPU.set(thread_ns).unwrap();
    crate::i18n::init_from_env();
    let skin = std::env::var("BAE_SMOKE_SKIN").unwrap();
    let gui = Gui::new();
    bae_ui::theme::set_skin(Some(bae_ui::skin::preset(&skin).unwrap().clone()));
    let mut h = gui_scaled(gui, egui::vec2(1800., 960.), 1.5);
    comp_with(&mut h, &[]);
    to_front(&mut h, "preview");
    for _ in 0..50 {frame(&mut h);}
    println!("CPU_READY");
    std::io::stdout().flush().unwrap();
    for _ in std::io::stdin().lines() {
        let mut samples = Vec::new();
        for _ in 0..120 {
            NS.set([0; 5]);
            frame(&mut h);
            samples.push(NS.get());
        }
        println!("SCOPES {:?}", samples);
        std::io::stdout().flush().unwrap();
    }
}
"""
def inject():
    for index,(file,fn) in enumerate(scopes.items()):
        path = Path(file)
        text = path.read_text()
        assert text.count("fn "+fn+"(") == 1
        pos = text.index("{",text.index("fn "+fn+"("))+1
        namespace = "crate" if file.startswith("crates/bae-ui/") else "bae_ui"
        path.write_text(text[:pos]+f"\nuse {namespace}::probe_centre as timer; let _profile = timer::Timer({index},timer::clock());\n"+text[pos:])
    for file,suffix in [("crates/bae-ui/src/lib.rs",clock),("apps/bae/src/acceptance/mod.rs",probe)]:
        with open(file,"a") as out:
            out.write(suffix)

def collect(root):
    output=root/"strips"
    versions=["old","loaded","aligned"]
    def line(proc,wanted):
        while line := proc.stdout.readline():
            if wanted in line:
                return line.split(wanted,1)[-1]
            print(line[:200],end="",flush=True)
        raise ValueError(f"{wanted} missing, exit {proc.poll()}")
    for skin in ("adobe","bae-slate"):
        children={}
        try:
            for tag in versions:
                child=sp.Popen([root/tag,"--ignored","--nocapture","--test-threads=1","profile_strip_paint_scopes"],env={**os.environ,"BAE_HOME":str(root/(tag+"-"+skin)), "BAE_SMOKE_SKIN":skin},stdin=sp.PIPE,stdout=sp.PIPE,text=True)
                children[tag]=child
                line(child,"CPU_READY")
            samples={k:[] for k in versions}
            for start in range(3):
                for tag in versions[start:]+versions[:start]:
                    child=children[tag]
                    child.stdin.write("go\n")
                    child.stdin.flush()
                    batch=json.loads(line(child,"SCOPES "))
                    assert len(batch)==120 and len(batch[0])==5
                    samples[tag].append(batch)
            (output/(skin+".json")).write_text(json.dumps(samples))
            for tag in versions:
                by_scope=[stats.median(x) for x in zip(*(y for batch in samples[tag] for y in batch))]
                total=[stats.median(sum(frame) for frame in batch) for batch in samples[tag]]
                print(skin,tag,list(scopes.values()),by_scope,"sum ns",total)
                assert min(by_scope)>0
        finally:
            for child in children.values():
                child.stdin.close()
                assert child.wait(timeout=30)==0
if __name__=="__main__":
    if sys.argv[1]=="inject":
        inject()
    else:
        collect(Path(os.environ["RUNNER_TEMP"]))
