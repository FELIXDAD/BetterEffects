
/// (Only on GitHub, not in the repository.) What opening costs, what the look at the edits adds to it (the least of
/// five, in ms), and the first pictures of 200 movies, one after the other, as the thread for the small pictures does.
#[test]
fn zz_what_the_look_at_the_edits_costs() {
    let Some(folder) = std::env::var_os("EDITS_DIR") else { return };
    let ms = |f: &mut dyn FnMut()| {
        (0..5).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min)
    };
    let mut files: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let first = |path: &Path, look: bool| {
        let mut source = Source::open_with_hardware(path, false).unwrap();
        if !look { source.unedited = Some(0); }
        source.decode_cpu(&FrameRequest::new(0)).unwrap();
    };
    for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "mp4")) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if Source::open_with_hardware(path, false).is_err() { println!("cost| {name}: not opened"); continue }
        let platform = Platform::new().unwrap();
        let open = ms(&mut || { Source::open_with_hardware(path, false).unwrap(); });
        let header = crate::mp4::read_moov(path).unwrap();
        let mut late = None;
        let look = ms(&mut || { let moov = crate::mp4::read_moov(path).unwrap(); late = edits::late(&platform, path, &moov, Track::Picture) });
        let (with, without) = (ms(&mut || first(path, true)), ms(&mut || first(path, false)));
        println!("cost| {name}: open {open:.2}, open and the first picture {without:.2} before, {with:.2} now; the look alone {look:.2} (header {} KB); {late:?} late", header.len() / 1024);
    }
    let many = tempfile::tempdir().unwrap();
    let from = Path::new(&folder).join("sync.mp4");
    let copies: Vec<_> = (0..200).map(|i| { let to = many.path().join(format!("{i}.mp4")); std::fs::copy(&from, &to).unwrap(); to }).collect();
    for round in 1..=3 {
        for look in [false, true] {
            let start = Instant::now();
            for path in &copies { first(path, look); }
            println!("cost| 200 movies, round {round}, {}: {:.0} ms", if look { "now" } else { "before" }, start.elapsed().as_secs_f64() * 1e3);
        }
    }
}

/// Pieces cut out without encoding, for trims.py.
#[test]
fn zz_pieces_for_ffmpeg() {
    let (Some(from), Some(to)) = (std::env::var_os("TRIMS_FROM"), std::env::var_os("TRIMS_TO")) else { return };
    let rate = FrameRate::FPS_25;
    for (mode, how) in [(TrimMode::Passthrough, "copy"), (TrimMode::Reencode, "again")] {
        for name in ["both", "only-sound", "only-picture", "cut", "late"] {
            for (a, b) in [(0, 20), (33, 58), (52, 75)] {
                let output = Path::new(&to).join(how).join("piece.mp4");
                let request = TrimRequest { source: Path::new(&from).join(format!("{name}.mp4")), output: output.clone(), range: TimeRange::new(rate.frame_to_time(a), rate.frame_to_time(b)), handles: Time::from_flicks(0), mode, reencode_codec: None };
                match MfTrimmer.trim(&request) {
                    Ok(cut) => { println!("cost| {how} {name} {a}..{b}: from {} on, {} frames, copied: {}", cut.first_frame, cut.frame_count, cut.passthrough);
                        std::fs::rename(&output, output.with_file_name(format!("{name}-{}-{}.mp4", cut.first_frame, cut.frame_count))).unwrap(); }
                    Err(error) => println!("cost| {how} {name} {a}..{b}: FAILED {error}"),
                }
            }
        }
    }
}
