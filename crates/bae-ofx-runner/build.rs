fn main() {
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=src/native");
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
