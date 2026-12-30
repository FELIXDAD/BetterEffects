//! Not for dev: how long naga takes for BAE's shaders: reading, checking and writing them, as wgpu does when one is first
//! used. `<folder with .wgsl>`: the files that are whole shaders. Prints the milliseconds for all of them, the middle of 41 rounds.
use naga::{back::{hlsl, msl}, front::wgsl, valid::{Capabilities, ValidationFlags, Validator}};
use std::{path::Path, time::Instant};
fn files(at: &Path, out: &mut Vec<(String, String)>) {
    let mut all: Vec<_> = std::fs::read_dir(at).unwrap().map(|e| e.unwrap().path()).collect(); all.sort();
    for p in all { if p.is_dir() { files(&p, out) } else if p.extension().is_some_and(|e| e == "wgsl") { out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap())) } }
}
fn one(text: &str) -> Option<[f64; 4]> {
    let t = Instant::now(); let module = wgsl::parse_str(text).ok()?; let a = t.elapsed();
    let t = Instant::now(); let info = Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).ok()?; let b = t.elapsed();
    if module.entry_points.is_empty() { return None; }
    let t = Instant::now(); let mut out = String::new();
    let options = hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let po = hlsl::PipelineOptions::default();
    hlsl::Writer::new(&mut out, &options, &po).write(&module, &info, None).ok()?; let c = t.elapsed();
    let t = Instant::now();
    msl::write_string(&module, &info, &msl::Options { fake_missing_bindings: true, ..Default::default() }, &msl::PipelineOptions::default()).ok()?; let d = t.elapsed();
    Some([a, b, c, d].map(|x| x.as_secs_f64() * 1e3))
}
fn main() {
    let mut all = Vec::new(); for at in std::env::args().skip(1) { files(Path::new(&at), &mut all); }
    all.retain(|(_, t)| one(t).is_some());
    let bytes: usize = all.iter().map(|(_, t)| t.len()).sum(); let mut rounds = Vec::new();
    for _ in 0..41 { let mut sum = [0.0; 4]; for (_, t) in &all { let r = one(t).unwrap(); for i in 0..4 { sum[i] += r[i]; } } rounds.push(sum); }
    let mid = |f: &dyn Fn(&[f64; 4]) -> f64| { let mut v: Vec<f64> = rounds.iter().map(f).collect(); v.sort_by(f64::total_cmp); v[v.len() / 2] };
    println!("{} shaders {bytes} bytes: read {:.3} check {:.3} hlsl {:.3} msl {:.3}; Windows {:.3} Mac {:.3}", all.len(), mid(&|r| r[0]), mid(&|r| r[1]), mid(&|r| r[2]), mid(&|r| r[3]), mid(&|r| r[0] + r[1] + r[2]), mid(&|r| r[0] + r[1] + r[3]));
}
