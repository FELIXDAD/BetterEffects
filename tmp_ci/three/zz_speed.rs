//! (Not in the repository.) How long a cut 4K movie takes: opened with its first picture, on, to and fro; the least of three. Which picture frame 0 is.
#![cfg(any(windows, target_os = "macos"))]
use bae_media::{CpuFrame, FrameRequest, MediaFormats, OpenOptions};
use std::time::Instant;
fn number(frame: &CpuFrame) -> i64 { (0..10u32).fold(0, |n, bit| n * 2 + i64::from(frame.pixel_f32(frame.width * (2 * bit + 1) / 20, frame.height / 4)[1] > 0.5)) }
#[test]
fn zz_speed() {
    let Some(folder) = std::env::var_os("SPEED_DIR") else { return };
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "mp4")).collect();
    files.sort();
    for path in files {
        let mut best = [f64::MAX; 3];
        let mut shown = Vec::new();
        for _ in 0..3 {
            let t = Instant::now();
            let Ok(mut source) = MediaFormats::builtin().open(&path, &OpenOptions::default()) else { println!("speed| {}: not opened", path.display()); break };
            shown.push(number(&source.decode_cpu(&FrameRequest::new(0)).unwrap()));
            best[0] = best[0].min(t.elapsed().as_secs_f64() * 1e3);
            let count = source.info().video.as_ref().unwrap().frame_count.unwrap() as i64;
            let t = Instant::now();
            for i in 1..count { source.decode_cpu(&FrameRequest::new(i)).unwrap(); }
            best[1] = best[1].min(t.elapsed().as_secs_f64() * 1e3 / (count - 1) as f64);
            let t = Instant::now();
            for i in [0, 20, 1, 60, 5, 40, 0, 74, 10, 30] { source.decode_cpu(&FrameRequest::new(i % count)).unwrap(); }
            best[2] = best[2].min(t.elapsed().as_secs_f64() * 1e2);
        }
        println!("speed| {}: first picture {:.1} ms, each on {:.2} ms, a jump {:.1} ms; frame 0 is {shown:?}", path.file_name().unwrap().to_string_lossy(), best[0], best[1], best[2]);
    }
}
