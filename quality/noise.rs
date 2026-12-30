use bae_media::*;
use std::path::PathBuf;
#[test]
fn export_grain() {
    let dir = PathBuf::from(std::env::var_os("CHART").unwrap());
    let encoders = MediaEncoders::builtin();
    let formats = MediaFormats::builtin();
    let only_hw = std::env::var_os("CHART_HW_ONLY").is_some();
    let software = std::env::var_os("CHART_SOFTWARE").is_some();
    let cases = if only_hw {
        vec![("default15.mp4",15_000_000),("high40.mp4",40_000_000)]
    } else if software {
        vec![("software15.mp4",15_000_000)]
    } else {
        vec![("default15.mp4",15_000_000)]
    };
    for (name, bps) in cases {
        let codec = VideoCodec::H264;
        let rate = Some(bps);
        let path = dir.join(name);
        assert!(!path.exists());
        let mut settings = EncodeSettings::new(&path, codec, 1920, 1080, FrameRate::new(25, 1));
        settings.bit_rate = rate;
        settings.frames = Some(50);
        let mut enc = encoders.create(&settings).unwrap();
        let start = std::time::Instant::now();
        let mut load = std::time::Duration::ZERO;
        for n in 0..50 {
            let at = std::time::Instant::now();
            let frame = formats
                .open(
                    &dir.join(format!("source/grain-{n:04}.png")),
                    &OpenOptions::default(),
                )
                .unwrap()
                .decode_cpu(&FrameRequest::new(0))
                .unwrap();
            assert_eq!((frame.width, frame.height), (1920, 1080));
            load += at.elapsed();
            enc.push_frame(&frame).unwrap();
        }
        let output = enc.finish().unwrap();
        eprintln!(
            "{name} frames {} movie {} B, {:?}",
            output.frames,
            path.metadata().unwrap().len(),
            start.elapsed()
        );
        eprintln!("excluding PNG load {:?}",start.elapsed()-load);
        assert_eq!(output.frames, 50);
        let mut reader = formats.open(&path,&OpenOptions::default()).unwrap();
        for n in [0,25,49] {
            let frame=reader.decode_cpu(&FrameRequest::new(n)).unwrap();
            assert_eq!(frame.width,1920);
        }
        eprintln!("system read back {name}");
    }
}
