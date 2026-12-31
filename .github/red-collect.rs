    #[test]
    fn collect_a_whole_light_history_before_retrying() {
        let empty: &[CompLayer] = &[];
        let mut frame = FrameCall::bare(still_frame(), Vec::new(), empty);
        for layer in [2, 3] {
            for frame_no in (0..200).rev() {
                let t = f64::from(frame_no) / 25.0;
                assert!(frame.then_at(t, "a moving light", layer).is_none());
            }
        }
        let mut asked = std::mem::take(&mut frame.moments_wanted);
        asked.sort_unstable_by(f64::total_cmp);
        assert_eq!(asked.len(), 200);
        assert_eq!(asked[0], 0.0);
        assert_eq!(asked[199], 199.0 / 25.0);
    }

    #[test]
    fn a_light_history_retry_includes_the_times_that_already_arrived() {
        let empty: &[CompLayer] = &[];
        let mut frame = FrameCall::bare(still_frame(), Vec::new(), empty);
        frame.moments.push(Moment {
            time: 1.0,
            of: None,
            comp: Vec::new(),
            masks: Vec::new(),
        });
        assert!(frame.then_at(1.0, "a moving light", 2).is_some());
        assert!(frame.then_at(2.0, "a moving light", 3).is_none());
        let mut asked = std::mem::take(&mut frame.moments_wanted);
        asked.sort_unstable_by(f64::total_cmp);
        assert_eq!(asked, [1.0, 2.0]);
    }
