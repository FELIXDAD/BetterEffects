
    #[test]
    fn sdk_c_existing_movie_cost() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_MOVIE").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        publish(&exe, vec![(plugin, module)]);
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("three.b3f");
        std::fs::write(&file,b"BAE3............").unwrap();
        let mut source = formats.open(&file,&Default::default()).unwrap();
        let _ = source.decode_cpu(&FrameRequest::new(0)).unwrap();
        let start = std::time::Instant::now();
        for n in 0..30 {
            let frame = source.decode_cpu(&FrameRequest::new(n%3)).unwrap();
            assert_eq!(frame.pixel(56,16), &[46; 4]);
        }
        eprintln!("movie-30-ms/frame {:.5}",start.elapsed().as_secs_f64()*1000./30.);
    }
