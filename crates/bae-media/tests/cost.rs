
#[test]
fn import_probe_cost() {
    use std::{path::PathBuf,time::Instant};
    let root=PathBuf::from(std::env::var("AUDIO_CASES").unwrap());
    for name in ["long.flac","unknown_long.flac","unknown_wide.flac","unknown_narrow.flac","unknown_unbounded.flac","unknown.flac","unknown_all.flac"] {
        let path=root.join(name);
        let start=Instant::now();
        let info=bae_media::audio::file_info(&path).unwrap().audio.remove(0);
        let cold=start.elapsed();
        let opened=Instant::now();
        let known=bae_media::audio::probe(&path);
        eprintln!("IMPORT {name} first={cold:?} reopen={:?} count={:?} codec={}",opened.elapsed(),info.frame_count,info.codec);
        assert_eq!(info.frame_count,Some(u64::from(info.sample_rate) * if name.contains("long") {600} else {1}));
        assert_eq!(known[0],info);
    }
}
