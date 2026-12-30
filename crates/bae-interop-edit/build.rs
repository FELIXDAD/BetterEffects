//! The panel's files (`bridges/pr/panel`) in one deflated piece in `$OUT_DIR`: `name`, a zero,
//! four bytes of length, the file. They are unpacked when it is installed.

use std::io::Write;
use std::path::{Path, PathBuf};

const FILES: [&str; 8] = [
    "CSXS/manifest.xml",
    "META-INF/signatures.xml",
    "app.js",
    "bae.js",
    "host.jsx",
    "index.html",
    "panel.css",
    "sync.js",
];

fn main() {
    let panel = Path::new("../../bridges/pr/panel");
    let mut all = Vec::new();
    for name in FILES {
        let file = panel.join(name);
        println!("cargo:rerun-if-changed={}", file.display());
        let bytes = std::fs::read(&file).expect("a file of the panel");
        all.extend(name.as_bytes());
        all.push(0);
        all.extend((bytes.len() as u32).to_le_bytes());
        all.extend(bytes);
    }
    let mut deflate = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    deflate.write_all(&all).expect("deflate");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(
        out.join("panel.deflate"),
        deflate.finish().expect("deflate"),
    )
    .expect("write");
}
