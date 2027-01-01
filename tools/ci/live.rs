
#[test]
fn flac_live_and_conformed() {
    use crate::mix::AudioMix;
    let root=PathBuf::from(std::env::var("AUDIO_CASES").unwrap());
    let cases:Vec<serde_json::Value>=serde_json::from_slice(&std::fs::read(root.join("cases.json")).unwrap()).unwrap();
    let tmp=tempfile::tempdir().unwrap();
    let cache=CacheFolders::new(tmp.path(),tmp.path());
    for c in cases {
        let name=c["name"].as_str().unwrap();
        let file=root.join(name);
        let mut live=AudioMix::of_file(file.clone());
        live.prepare(48000);
        let mut reference=AudioMix::of_file(file.clone());
        let tick=std::time::Instant::now();
        cache.conform(&file).unwrap();
        let ms=tick.elapsed().as_millis();
        assert!(cache.ready(&file,crate::source_id_for(&file)).is_some());
        let mut warmed=AudioMix::of_file(file).with_cache(Some(Arc::new(ConformedAudio::new(cache.clone()))));
        let mut max_err=0.0_f32;
        let mut peak=0.0_f32;
        let last=c["seconds"].as_i64().unwrap()*48000;
        for start in [0_i64,24000,last-4800,4800] {
            for at in (start..start+4800).step_by(480) {
                let mut want=[[0.0;2];480];
                reference.render(at,48000,&mut want).unwrap();
                for mix in [&mut live,&mut warmed] {
                    let mut got=[[0.0;2];480];
                    mix.render(at,48000,&mut got).unwrap();
                    for (a,b) in got.as_flattened().iter().zip(want.as_flattened()) {
                        max_err=max_err.max((a-b).abs());
                        peak=peak.max(a.abs());
                    }
                }
            }
        }
        eprintln!("LIVE {name} cache_ms={ms} peak={peak} max_delta={max_err}");
        assert!(max_err<0.00001 && peak>0.2,"{name}");
    }
}
