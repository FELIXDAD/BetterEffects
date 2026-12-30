use bae_media::{
    pcm::Pcm,
    wav::{SoundWriter, bitrates},
};
#[test]
fn sound_native() {
    let dir = std::env::var("AUDIO_FILES").unwrap();
    let dir = std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    // Deterministic correlated noise lets the independent reader locate the attack.
    let mut seed = 9876543u32;
    let mut prev = 0.0;
    let mono: Vec<f32> = (0..48001)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            prev = prev * 0.68 + 0.2 * (seed as i32 as f32 / i32::MAX as f32);
            prev
        })
        .collect();
    std::fs::write(
        dir.join("expected.raw"),
        mono.iter()
            .flat_map(|x| x.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut failures = 0;
    for format in ["m4a", "mp3"] {
        #[cfg(windows)]
        eprintln!(
            "{format} MF encoder present {}",
            bae_media::media_foundation::audio_available(format == "mp3", false)
        );
        if format == "mp3" && !cfg!(windows) {
            continue;
        }
        for channels in [1, 2] {
            let samples: Vec<_> = mono
                .iter()
                .flat_map(|&v| std::iter::repeat_n(v, channels as usize))
                .collect();
            for level in
                std::iter::once(None).chain(bitrates(format, channels).iter().copied().map(Some))
            {
                let path = dir.join(format!(
                    "{}-{}.{format}",
                    channels,
                    level.unwrap_or("default")
                ));
                eprintln!("Writing {}", path.display());
                let start = std::time::Instant::now();
                let result = (|| {
                    let mut writer =
                        SoundWriter::create(&path, format, 48000, channels, Pcm::Int16, level)
                            .map_err(|e| format!("create {e:?}"))?;
                    for b in samples.chunks(3200) {
                        writer
                            .write_interleaved(b)
                            .map_err(|e| format!("push {e:?}"))?;
                    }
                    writer.finish().map_err(|e| format!("finish {e:?}"))
                })();
                eprintln!(
                    "{format} {channels}ch {level:?} {result:?} {:?}",
                    start.elapsed()
                );
                failures += usize::from(result.is_err());
            }
        }
    }
    assert_eq!(failures, 0);
}
