"""Create a 25 fps slider-and-lights probe which asks for the previous 200 samples of every draw."""
from pathlib import Path
import sys
root=Path("crates/bae-aex-runner")
s=(root/"examples/light_history.rs").read_text()
assert s.count("for frame in (0..200).rev()") == 2
s=s.replace("for frame in (0..200).rev()", "let n = input.current_time / input.time_step.max(1);\n        for frame in (n-200..n).rev()")
# No per-sample file I/O in the measured interval.
s=s.replace('#[allow(dead_code)]\n#[path = "examiner/log.rs"]\nmod log;', '''mod log {
    pub fn note(name: &str, key: &str, _: &str, code: i32, value: &str) {
        if code != 0 || name == "layers" {
            eprintln!("benchmark {name} {key} {code} {value}");
        }
    }
}''')
assert "mod log {" in s
(root/"examples/light_bench.rs").write_text(s)
with (root/"Cargo.toml").open("a") as f:
    f.write('\n[[example]]\nname = "light_bench"\ncrate-type = ["cdylib"]\n')
