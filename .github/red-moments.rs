    #[test]
    fn one_frame_can_ask_for_two_hundred_past_light_positions() {
        let effect = PrimPath::new("/comps/main/layers/a/effects/b").unwrap();
        let mut moments = Moments::default();
        let expected: Vec<f64> = (0..200).map(|i| f64::from(i) / 25.0).collect();
        let past: Vec<f64> = expected.iter().rev().copied().collect();
        assert_eq!(moments.again(&effect, 8.0, &past), Some(true));
        let next = moments.of(&effect, 8.0);
        assert_eq!(next.len(), expected.len());
        assert!(next.into_iter().zip(expected).all(|(a, b)| same(a, b)));
        assert_eq!(moments.again(&effect, 8.0, &[]), Some(false));
    }

    #[test]
    fn a_seek_cannot_crowd_out_the_times_the_lights_just_asked_for() {
        let effect = PrimPath::new("/comps/main/layers/a/effects/b").unwrap();
        let mut moments = Moments::default();
        let old: Vec<f64> = (0..200).map(|i| f64::from(i) / 25.0).collect();
        moments.note(&effect, 8.0, &old);
        moments.note(&effect, 8.04, &old);
        let past: Vec<f64> = (300..500).map(|i| f64::from(i) / 25.0).collect();
        assert_eq!(moments.again(&effect, 20.0, &past), Some(true));
        let next = moments.of(&effect, 20.0);
        assert!(next.len() <= MOST_MOMENTS);
        for t in past {
            assert!(next.iter().any(|a| same(*a, t)), "missing requested time {t}");
        }
    }
