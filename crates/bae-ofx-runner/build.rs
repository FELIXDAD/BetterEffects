fn main() {
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=src/native");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => println!("cargo:rustc-link-lib=framework=OpenGL"),
        Ok("windows") => {
            for library in ["opengl32", "gdi32", "user32"] {
                println!("cargo:rustc-link-lib={library}");
            }
        }
        _ => {}
    }
    cc::Build::new()
        .cpp(true)
        .define("BAE_OFX_HOST", None)
        .std("c++17")
        .flag_if_supported("-fvisibility=hidden")
        .flag_if_supported("/EHsc")
        .include("include")
        .file("src/native/host.cpp")
        .compile("ofx");
}
