//! Packs the shaders (`src/packed.rs`).

#[path = "../bae-gpu/build_pack.rs"]
mod build_pack;

fn main() {
    let mut shaders = build_pack::Files::default();
    shaders.add_texts("src", build_pack::is_wgsl);
    shaders.write("shaders.deflate");
    let mut terms = build_pack::Files::default();
    for name in ["cc", "boris-fx", "plugin-everything", "common", "keep"] {
        let path = format!("../../dictionaries/locales/zh-CN/{name}.json");
        println!("cargo:rerun-if-changed={path}");
        terms.add(name, &std::fs::read(path).unwrap());
    }
    terms.write("dictionary.deflate");
}
