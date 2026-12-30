//! (Not in the repository.) AAC through BAE's own writer: left and right say who they are (440 and 1000 Hz), pushed in blocks of several sizes, before the pictures or with them; read back here, and by FFmpeg (aac.py).
#![cfg(any(windows, target_os = "macos"))]
use bae_media::export::AudioEncodeSettings;
use bae_media::{AlphaMode, AudioBuffer, AudioSource, ColorInfo, CpuFrame, EncodeSettings, FileAudio, FrameRate, MediaEncoders, PixelFormat, VideoCodec};
fn tone(hz: f32, s: i64) -> f32 { (std::f32::consts::TAU * ((hz as f64 * s as f64 / 48000.0).fract()) as f32).sin() * 0.4 }
#[test]
fn zz_left_and_right() {
    let Some(dir) = std::env::var_os("AAC_OUT") else { return };
    for anti in [false, true] {
        for block in [1024_i64, 1920, 12_000, 48_000] {
            for first in [true, false] {
                let name = format!("{}-{block}-{}.mp4", if anti { "anti" } else { "two" }, if first { "first" } else { "with" });
                let path = std::path::Path::new(&dir).join(&name);
                let right = |s| if anti { -tone(440.0, s) } else { tone(1000.0, s) };
                let mut settings = EncodeSettings::new(&path, VideoCodec::H264, 160, 96, FrameRate::FPS_25);
                settings.audio = Some(AudioEncodeSettings::aac_stereo());
                let mut writer = MediaEncoders::builtin().create(&settings).unwrap();
                let picture = CpuFrame { width: 160, height: 96, format: PixelFormat::Bgra8, data: [64, 64, 64, 255].repeat(160 * 96), pixel_aspect: settings.pixel_aspect, alpha: AlphaMode::Opaque, color: ColorInfo::default() };
                let (mut at, all) = (0, 144_000);
                for f in 0..75 {
                    let until = if first { all } else { ((f + 50) * 1920).min(all) };
                    while at < until {
                        let to = (at + block).min(all);
                        let samples = (at..to).flat_map(|s| [tone(440.0, s), right(s)]).collect();
                        writer.push_audio(&AudioBuffer { sample_rate: 48_000, channels: 2, samples }).unwrap();
                        at = to;
                        if at == all { writer.end_audio().unwrap(); }
                    }
                    writer.push_frame(&picture).unwrap();
                }
                writer.finish().unwrap();
                let pcm = FileAudio::open(&path).unwrap().read(0, 144_000).unwrap();
                let pairs = pcm.samples.as_chunks::<2>().0;
                // How much of each tone is in each channel: with its sign.
                let part = |from: usize, channel: usize, of: &dyn Fn(i64) -> f32| {
                    let sum = |f: &dyn Fn(usize) -> f32| (from..from + 48_000).map(|s| f64::from(f(s))).sum::<f64>();
                    sum(&|s| pairs[s][channel] * of(s as i64)) / sum(&|s| of(s as i64) * of(s as i64))
                };
                let left = |s| tone(440.0, s);
                let start = (0..2048).map(|s| (pairs[s][0] - left(s as i64)).abs()).fold(0.0, f32::max);
                println!("aac| {name}: left has {:+.2} of the left, {:+.2} of the right; right has {:+.2} of the left, {:+.2} of the right; at the end {:+.2} {:+.2}; first 2048 off by {start:.3}; {} samples",
                    part(4800, 0, &left), part(4800, 0, &right), part(4800, 1, &left), part(4800, 1, &right), part(90_000, 0, &left), part(90_000, 1, &right), pairs.len());
            }
        }
    }
}
/// The same bytes read twice, by two names: what is not the same?
#[test]
fn zz_he_aac_twice() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sound/he-aac-said.m4a");
    let read = || FileAudio::open(&file).unwrap().read(0, 100_000).unwrap().samples;
    let (a, b, c) = (read(), read(), read());
    for (what, other) in [("again", &b), ("a third time", &c)] {
        let off: Vec<usize> = a.iter().zip(other).enumerate().filter(|(_, (x, y))| x != y).map(|(i, _)| i).collect();
        let most = a.iter().zip(other).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        println!("aac| he-aac-said.m4a {what}: {} and {} samples, {} differ (first {:?}, last {:?}), by at most {most}", a.len(), other.len(), off.len(), off.first(), off.last());
    }
}
