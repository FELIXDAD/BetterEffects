//! (Not in the repository.) The movies of uneven_movies.rs once more on a Mac, with new readers only (no direct decoding): what each frame shows, against the table.
#![cfg(target_os = "macos")]
use bae_media::{CpuFrame, FrameRequest, MediaSource, apple::AvSource};
fn number(frame: &CpuFrame) -> i64 {
    (0..8u32).fold(0, |n, bit| n * 2 + i64::from(frame.pixel_f32(frame.width * (2 * bit + 1) / 16, frame.height / 4)[1] > 0.5))
}
#[test]
fn zz_readers_alone() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uneven");
    for line in std::fs::read_to_string(folder.join("times.txt")).unwrap().lines() {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap().to_owned();
        let times: Vec<i64> = words.map(|t| t.parse().unwrap()).collect();
        for direct in [true, false] {
            let Ok(mut source) = AvSource::open(&folder.join(&name)) else { println!("mac| {name}: not opened"); break };
            source.set_direct_seeks(direct);
            let video = source.info().video.clone().unwrap();
            let (rate, count) = (video.frame_rate.unwrap(), video.frame_count.unwrap() as i64);
            let (n, second) = (i64::from(rate.num), 90_000 * i64::from(rate.den));
            let due = |i: i64| (times.iter().filter(|at| (2 * **at * n + second).div_euclid(2 * second) <= i).count() as i64 - 1).max(0);
            let mut ways: Vec<(&str, Vec<i64>)> = vec![("on", (0..count).collect()), ("back", (0..count).rev().step_by(3).collect())];
            ways.push(("jumps", (0..40).map(|k| (k * 7919 + 13) % count).collect()));
            for (way, asked) in ways {
                let start = std::time::Instant::now();
                let wrong: Vec<String> = asked.iter().filter_map(|&i| match source.decode_cpu(&FrameRequest::new(i)) {
                    Ok(frame) if times.get(number(&frame) as usize) == Some(&times[due(i) as usize]) => None,
                    Ok(frame) => Some(format!("{i}: {} for {}", number(&frame), due(i))),
                    Err(error) => Some(format!("{i}: {error}")),
                }).collect();
                println!("mac| {name}, {}, {way}: {} of {} wrong in {:.1} s {}", if direct { "direct" } else { "readers" }, wrong.len(), asked.len(), start.elapsed().as_secs_f32(), wrong.iter().take(5).cloned().collect::<Vec<_>>().join(", "));
            }
        }
    }
}
