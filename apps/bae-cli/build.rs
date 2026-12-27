//! What every program of BAE has: the commit it is built from, on Windows its icon and version.

#[allow(dead_code)] // (`main`)
#[path = "../bae/build.rs"]
mod bae;

fn main() {
    println!("cargo:rerun-if-changed=../bae/build.rs");
    bae::build_sha();
    bae::windows_resources();
}
