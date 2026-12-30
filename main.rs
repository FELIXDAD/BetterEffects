//! Not for dev. `read <folder>`: every EXR in it, each sample of each channel as bits, to one line a file.
//! `write <folder>`: pictures in each compression, half and float, linear or not; then `read` compares them, too.
//! `time <file> <n>`: how long reading it takes, first and then.
use exr::prelude::*;
use std::{collections::BTreeSet, fmt::Write as _, path::{Path, PathBuf}, time::Instant};
fn fnv(h: &mut u64, b: &[u8]) { for b in b { *h = (*h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3); } }
fn files(at: &Path, out: &mut BTreeSet<PathBuf>) {
    for e in std::fs::read_dir(at).unwrap() { let p = e.unwrap().path(); if p.is_dir() { files(&p, out) } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exr")) { out.insert(p); } }
}
fn one(p: &Path) -> String {
    let data = std::fs::read(p).unwrap(); let mut said = String::new();
    let image = read().no_deep_data().all_resolution_levels().all_channels().all_layers().all_attributes().non_parallel().from_buffered(std::io::Cursor::new(&data));
    let image = match image { Ok(i) => i, Err(e) => return format!("error {e}") };
    for l in &image.layer_data {
        write!(said, "[{:?}", l.encoding.compression).unwrap(); let mut n = 0;
        for c in &l.channel_data.list {
            let mut h = 0xcbf2_9ce4_8422_2325_u64;
            let levels: Vec<&FlatSamples> = match &c.sample_data { Levels::Singular(s) => vec![s], Levels::Mip { level_data, .. } => level_data.iter().collect(), Levels::Rip { level_data, .. } => level_data.map_data.iter().collect() };
            for s in levels { match s {
                FlatSamples::F16(v) => { n += v.len(); for v in v { fnv(&mut h, &v.to_bits().to_le_bytes()) } }
                FlatSamples::F32(v) => { n += v.len(); for v in v { fnv(&mut h, &v.to_bits().to_le_bytes()) } }
                FlatSamples::U32(v) => { n += v.len(); for v in v { fnv(&mut h, &v.to_le_bytes()) } }
            } }
            write!(said, " {}{}={h:016x}", c.name, if c.quantize_linearly { "(linear)" } else { "" }).unwrap();
        }
        write!(said, " {n} samples]").unwrap();
    }
    said
}
fn main() {
    let a: Vec<String> = std::env::args().collect(); let at = PathBuf::from(&a[2]);
    match a[1].as_str() {
        "write" => {
            std::fs::create_dir_all(&at).unwrap(); let (w, h) = (203, 131); let mut seed = 77_u32;
            let mut r = move || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
            // Every half there is among them: the not finite ones, the negative ones, the smallest ones.
            let halves: Vec<f16> = (0..w * h).map(|i| match i % 4 { 0 => f16::from_bits((i * 7919) as u16), 1 => f16::from_f32((i % w) as f32 / w as f32), 2 => f16::from_f32((r() % 4000) as f32 / 100.0), _ => f16::from_bits(r() as u16) }).collect();
            let floats: Vec<f32> = halves.iter().map(|h| if h.is_finite() { h.to_f32() * 1.37 } else { 0.25 }).collect();
            for (name, c) in [("none", Compression::Uncompressed), ("rle", Compression::RLE), ("zip1", Compression::ZIP1), ("zip16", Compression::ZIP16), ("piz", Compression::PIZ), ("pxr24", Compression::PXR24), ("b44", Compression::B44), ("b44a", Compression::B44A), ("dwaa", Compression::DWAA(None)), ("dwab", Compression::DWAB(Some(45.0)))] {
                let ch = |name: &str, s: FlatSamples, q: bool| AnyChannel { name: name.into(), sample_data: s, quantize_linearly: q, sampling: Vec2(1, 1) };
                let list = smallvec::smallvec![ch("A", FlatSamples::F16(halves.clone()), false), ch("B", FlatSamples::F16(halves.iter().rev().copied().collect()), true), ch("G", FlatSamples::F16(halves.clone()), true), ch("R", FlatSamples::F16(halves.iter().rev().copied().collect()), false), ch("Z", FlatSamples::F32(floats.clone()), false)];
                let enc = Encoding { compression: c, blocks: Blocks::ScanLines, line_order: LineOrder::Increasing };
                let layer = Layer::new((w, h), LayerAttributes::named("x"), enc, AnyChannels::sort(list));
                match Image::from_layer(layer).write().non_parallel().to_file(at.join(format!("{name}.exr"))) { Ok(()) => {} Err(e) => println!("{name}: not written: {e}") }
            }
            let mut all = BTreeSet::new(); files(&at, &mut all);
            for p in all { let d = std::fs::read(&p).unwrap(); let mut h = 0xcbf2_9ce4_8422_2325_u64; fnv(&mut h, &d); println!("wrote {} {} bytes {h:016x}", p.file_name().unwrap().to_string_lossy(), d.len()); }
        }
        "read" => { let mut all = BTreeSet::new(); files(&at, &mut all); for p in &all { println!("{} {}", p.strip_prefix(&at).unwrap().display().to_string().replace('\\', "/"), one(p)); } println!("{} files", all.len()); }
        _ => {
            let n: usize = a[3].parse().unwrap(); let mut t = Vec::new();
            for _ in 0..n { let s = Instant::now(); std::hint::black_box(one(&at).len()); t.push(s.elapsed().as_secs_f64() * 1e3); }
            let first = t.remove(0); t.sort_by(f64::total_cmp); println!("first {first:.2} ms, then {:.2} ms (the middle one of {}), {:.2} at best", t[t.len() / 2], t.len(), t[0]);
        }
    }
}
