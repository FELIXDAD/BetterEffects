"""Compile the exact service and tests with the real BAE platform and encoding modules."""
from pathlib import Path
import subprocess
import sys
probe = Path("crates/bae-call-probe")
probe.mkdir(exist_ok=True)
(probe / "Cargo.toml").write_text("""[package]
name = "bae-call-probe"
version = "0.1.0"
edition = "2024"
[dependencies]
bae-platform.workspace = true
serde_json.workspace = true
tempfile.workspace = true
""")
src = probe / "src"
src.mkdir(exist_ok=True)
base = "crates/bae-ui-motion/src/script_services"
def code(file):
    return subprocess.check_output(["git", "show", sys.argv[1] + ":" + file]).decode()
original = code(base + ".rs")
part = original[original.index("fn call_system("):original.index("/// Length and time of a file")]
(src / "lib.rs").write_text("""#![allow(dead_code)]
use serde_json::{Value,json};
type Result<T> = std::result::Result<T, String>;
mod text;
#[cfg(test)]
mod call_system_tests;
""" + part,encoding="utf-8")
for f in ["text.rs","call_system_tests.rs"]:
    (src/f).write_text(code(base + "/" + f),encoding="utf-8")
