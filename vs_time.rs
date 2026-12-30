//! Not for dev: how long the shaders' texts take the first time and then, and that they are whole.
fn main() {
    let t = std::time::Instant::now(); let s = vello_shaders::shaders(); let first = t.elapsed();
    let t = std::time::Instant::now(); for _ in 0..1000 { std::hint::black_box(vello_shaders::shaders()); } let then = t.elapsed() / 1000;
    println!("first {:.3} ms, then {:.4} ms; flatten {} bytes, fine_area {} bytes", first.as_secs_f64() * 1e3, then.as_secs_f64() * 1e3, s.flatten.wgsl.code.len(), s.fine_area.wgsl.code.len());
}
