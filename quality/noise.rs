use bae_media::*;
use std::path::PathBuf;
#[test]
fn export_grain() {
    let dir = PathBuf::from(std::env::var_os("CHART").unwrap());
    let encoders = MediaEncoders::builtin();
    let formats = MediaFormats::builtin();
    let case = std::env::var("PROBE").unwrap();
    let cases = [(format!("{case}.mp4"),VideoCodec::H264,Some(15_000_000))];
    for (name, codec, rate) in cases {
        let path = dir.join(&name);
        assert!(!path.exists());
        let mut settings = EncodeSettings::new(&path, codec, 1920, 1080, FrameRate::new(25, 1));
        settings.bit_rate = rate;
        settings.frames = Some(50);
        let mut enc = encoders.create(&settings).unwrap();
        let start = std::time::Instant::now();
        for n in 0..50 {
            let frame = formats
                .open(
                    &dir.join(format!("source/grain-{n:04}.png")),
                    &OpenOptions::default(),
                )
                .unwrap()
                .decode_cpu(&FrameRequest::new(0))
                .unwrap();
            assert_eq!((frame.width, frame.height), (1920, 1080));
            enc.push_frame(&frame).unwrap();
        }
        let output = enc.finish() .unwrap();
        eprintln!(
            "{name} frames {} movie {} B, {:?}",
            output.frames,
            path.metadata().unwrap().len(),
            start.elapsed()
        );
        assert_eq!(output.frames, 50);
        let mut reader = formats.open(&path,&OpenOptions::default()).unwrap();
        for n in [0,25,49] {
            let frame=reader.decode_cpu(&FrameRequest::new(n)).unwrap();
            assert_eq!(frame.width,1920);
        }
        eprintln!("system read back {name}");
    }
}
