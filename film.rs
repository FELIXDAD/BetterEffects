#[test]
fn independent_film_samples() {
    let dir = std::path::PathBuf::from(std::env::var("FILM_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut frames:Vec<_> = (0..7).map(|i| rgba8_frame(i,11,8)).collect();
    for frame in &mut frames {
        for a in frame.data.iter_mut().skip(3).step_by(4) { *a = 255; }
    }
    for (ext, codec) in [
        ("dpx", VideoCodec::Film { cineon: false }),
        ("cin", VideoCodec::Film { cineon: true }),
        ("psd", VideoCodec::Psd),
        ("avi", VideoCodec::Avi),
    ] {
        let path = dir.join(format!("frame.{ext}"));
        let settings = EncodeSettings::new(&path, codec,11,8,FrameRate::FPS_23_976);
        if ext == "avi" {
            let movie = write_sequence(&settings,&frames);
            assert_eq!(movie.frames,7);
        } else {
            bae_media::export::write_image_file(&settings,&path,&frames[3]).unwrap();
        }
    }
    let path=dir.join("frame.cin");
    let mut data = std::fs::read(&path).unwrap();
    data.truncate(data.len()-1);
    std::fs::write(&path.with_extension("truncated.cin"),&data).unwrap();
    assert!(MediaFormats::builtin().open(&path.with_extension("truncated.cin"),&OpenOptions::default()).is_err());
}
