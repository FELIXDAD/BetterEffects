use bae_media::{CpuFrame, FrameRequest, MediaFormats, OpenOptions, small};
use std::{path::Path, time::Instant};

fn read(p: &Path) -> CpuFrame {
    MediaFormats::builtin()
        .open(p, &OpenOptions::default())
        .unwrap()
        .decode_cpu(&FrameRequest::new(0))
        .unwrap()
}
fn corners(size: [u32; 2], rgba: &[u8]) -> [usize; 4] {
    let palette = [
        [224u8, 32, 32],
        [24, 192, 32],
        [32, 64, 224],
        [224, 192, 32],
    ];
    let [w, h] = size;
    [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| {
        let at = ((y * h / 4 * w + x * w / 4) * 4) as usize;
        (0..4)
            .min_by_key(|&i| {
                (0..3)
                    .map(|k| palette[i][k].abs_diff(rgba[at + k]) as usize)
                    .sum::<usize>()
            })
            .unwrap()
    })
}
fn compare(f: &CpuFrame, r: &CpuFrame, what: &str) -> bool {
    if (f.width, f.height) != (r.width, r.height) {
        return false;
    }
    let diff: Vec<_> = f
        .data
        .iter()
        .zip(&r.data)
        .enumerate()
        .filter(|(i, _)| i % 4 != 3)
        .map(|(_, (&a, &b))| a.abs_diff(b))
        .collect();
    let mean = diff.iter().map(|&d| d as f64).sum::<f64>() / diff.len() as f64;
    let max = *diff.iter().max().unwrap();
    eprintln!("{what}: RGB max {max}, mean {mean:.3} /255");
    if !what.contains("JPEG") {
        return mean <= 3.0 && max <= 24;
    }
    // JPEG subsampling spreads chroma across these hard patch edges. Record
    // the whole image above, separately check all four flat fields and ICC.
    let mut interior = 0;
    let mut exceeded = 0;
    for (i, &e) in diff.iter().enumerate() {
        let x = i / 3 % 96;
        let y = i / 3 / 96;
        if !(44..52).contains(&x) && !(28..36).contains(&y) {
            interior = interior.max(e);
        }
        if e > 24 {
            exceeded += 1;
        }
    }
    let same_icc = f.color.icc_profile == r.color.icc_profile;
    eprintln!(
        "HEIC vs JPEG, identical ICC {same_icc}, field max {interior}, channels exceeding 24 across full image {exceeded}"
    );
    mean <= 3.0 && interior <= 5 && same_icc
}
#[test]
fn photo_directions() {
    let dir = std::env::var("PHOTO_DIR").unwrap();
    let dir = Path::new(&dir);
    let out = dir.join(if cfg!(windows) { "win" } else { "mac" });
    std::fs::create_dir_all(&out).unwrap();
    let expected = [
        [0, 1, 2, 3],
        [1, 0, 3, 2],
        [3, 2, 1, 0],
        [2, 3, 0, 1],
        [0, 2, 1, 3],
        [2, 0, 3, 1],
        [3, 1, 2, 0],
        [1, 3, 0, 2],
    ];
    let mut ok = true;
    for i in 1..=8 {
        let path = dir.join(format!("{i}.heic"));
        let mut source = MediaFormats::builtin()
            .open(&path, &OpenOptions::default())
            .unwrap();
        let v = source.info().video.as_ref().unwrap();
        let size = [v.width, v.height];
        let icc = v.color.icc_profile.as_ref().map_or(0, |p| p.len());
        let f = source.decode_cpu(&FrameRequest::new(0)).unwrap();
        let icon = small::of(&path, [24, 24]).unwrap();
        let c = corners([f.width, f.height], &f.data);
        let t = corners(icon.size, &icon.rgba);
        eprintln!(
            "{i}: probe {size:?} full {}x{} {c:?}, icon {:?} {t:?}, ICC {icc}",
            f.width, f.height, icon.size
        );
        ok &= icc > 0
            && c == expected[i - 1]
            && t == c
            && size == [f.width, f.height]
            && size == if i <= 4 { [96, 64] } else { [64, 96] }
            && icon.size == if i <= 4 { [24, 16] } else { [16, 24] };
        let name = format!("{i}.png");
        let mut enc = png::Encoder::new(
            std::fs::File::create(out.join(&name)).unwrap(),
            f.width,
            f.height,
        );
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&f.data)
            .unwrap();
        if i == 1 {
            let jpg = read(&dir.join("same.jpg"));
            ok &=
                jpg.color.icc_profile.is_some() && compare(&f, &jpg, "same HEIC to JPEG via sips");
        }
        if cfg!(windows) {
            let path = dir.join("mac").join(name);
            if path.exists() {
                ok &= compare(&f, &read(&path), "Windows vs Mac");
            } else {
                eprintln!("No Mac reference for {i}, compare the saved PNGs later");
                ok = false;
            }
        }
    }
    for n in [12, 48] {
        let path = dir.join(format!("{n}MP.heic"));
        let now = Instant::now();
        let mut s = MediaFormats::builtin()
            .open(&path, &OpenOptions::default())
            .unwrap();
        let open = now.elapsed();
        let icon = small::of(&path, [96, 96]).unwrap();
        let thumb = now.elapsed() - open;
        let f = s.decode_cpu(&FrameRequest::new(0)).unwrap();
        let full = now.elapsed() - open - thumb;
        eprintln!(
            "{n}MP: open {open:?}, preview {:?} {thumb:?}, full {}x{} {full:?}",
            icon.size, f.width, f.height
        );
        ok &=
            f.width * f.height == n * 1000000 && f.width < f.height && icon.size[0] < icon.size[1];
    }
    assert!(ok, "Check orientation, color and reference logs");
}
