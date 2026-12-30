//! What `build.rs` packs of this crate: the executable has it deflated in two pieces, a
//! fifth of its size.

use bae_gpu::Pack;

/// The built-in effect packages (`packages/`), the two shaders any of them may include and
/// Lumetri's larger tables: inflated when the first package is registered.
static PACKAGES: Pack = Pack::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/packages.deflate"
)));

/// The shaders of `src/`: inflated when the first of their kernels is built, not at the start.
pub(crate) static SHADERS: Pack =
    Pack::new(include_bytes!(concat!(env!("OUT_DIR"), "/shaders.deflate")));

/// What is in the packed file `name`: a path in `packages/`, or the name of another file.
pub(crate) fn file(name: &str) -> &'static [u8] {
    PACKAGES.file(name)
}

/// [`file`] of a text.
pub(crate) fn text(name: &str) -> &'static str {
    if let Some(dir) = std::env::var_os("BLUR_VARIANT")
        && let Some(file) = name.strip_prefix("immersive/shaders/")
        && !file.contains('/')
        && file.ends_with(".wgsl")
    {
        let path = std::path::Path::new(&dir).join(file);
        if path.is_file() {
            println!("BENCH {file}");
            return std::fs::read_to_string(path).unwrap().leak();
        }
    }
    PACKAGES.text(name)
}

/// The shader in a file (path as for `include_str!`), a [`bae_gpu::Wgsl`].
macro_rules! wgsl {
    ($($file:tt)+) => {{
        // It is there.
        const _: &[u8] = include_bytes!($($file)+);
        bae_gpu::Wgsl::packed(&$crate::packed::SHADERS, file!(), $($file)+)
    }};
}
pub(crate) use wgsl;
