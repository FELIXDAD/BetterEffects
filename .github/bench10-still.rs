
    #[test]
    fn sdk_c_still_sequence_process_count() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_STILL").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let pools = Arc::new(Pools::default());
        let format = Readers {runner:exe, modules: Box::leak(vec![(plugin.clone(),module)].into_boxed_slice()),
            suffixes:vec!["b3s"],pools:pools.clone(),still:true,sequence:None};
        let formats = MediaFormats::from_formats([Arc::new(format) as Arc<dyn MediaFormat>]);
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..30).map(|i|dir.path().join(format!("f{i:03}.b3s"))).collect();
        for path in &paths { std::fs::write(path,b"BAE3............").unwrap(); }
        let count = || -> (u64,usize) {
            let map = pools.0.lock();
            let slots = &map[&plugin].lanes;
            let mut epochs = 0;
            let mut active = 0;
            for lane in slots {
                let slot = lane.lock();
                epochs+=slot.epoch;
                if let Some(p) = slot.current.as_ref() {
                    assert_eq!(p.inputs,0);
                    active+=1;
                }
            }
            (epochs,active)
        };
        let start=std::time::Instant::now();
        for path in &paths {
            let mut source = formats.open(path,&Default::default()).unwrap();
            let frame = source.decode_cpu(&FrameRequest::new(0)).unwrap();
            assert_eq!(frame.pixel(56,16), &[46; 4]);
        }
        let cold = start.elapsed().as_secs_f64()*1000./30.;
        assert_eq!(count(),(30,0));
        let start=std::time::Instant::now();
        let mut sequence=formats.open(&paths[0],&bae_media::OpenOptions::sequence(FrameRate::FPS_30)).unwrap();
        for i in 0..30 {
            let frame=sequence.decode_cpu(&FrameRequest::new(i)).unwrap();
            assert_eq!(frame.pixel(56,16), &[46; 4]);
        }
        let warm = start.elapsed().as_secs_f64()*1000./30.;
        assert_eq!(count(),(31,1));
        drop(sequence);
        assert_eq!(count(),(31,0));
        eprintln!("sequence-30-ms/frame single {:.5} sequence {:.5}, launches 30 vs 1, remaining 0",cold,warm);
    }
