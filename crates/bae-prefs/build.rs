//! Pack the shipping TOMLs together so repeated color and label keys compress together.
#[cfg(feature = "skin")]
fn main() {
    use std::{env, fs, io::Write as _, path::PathBuf};
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo::rerun-if-changed=build.rs");
    let mut bundle = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    for id in [
        "adobe",
        "bae-slate",
        "bae",
        "vscode-dark",
        "vscode-light",
        "codex",
        "claude",
        "one-dark",
        "dracula",
        "nord",
        "github-dark",
    ] {
        let path = format!("../../assets/skins/{id}.toml");
        println!("cargo::rerun-if-changed={path}");
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains('\0'));
        write!(bundle, "{id}\n{text}\0").unwrap();
    }
    fs::write(out.join("skins.z"), bundle.finish().unwrap()).unwrap();
}

#[cfg(not(feature = "skin"))]
fn main() {}
