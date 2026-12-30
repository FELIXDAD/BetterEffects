    #[test]
    fn large_scene_is_shared_only_when_changed() {
        let mut runner = script("scene", "head -c 1 >/dev/null");
        let context = FrameContext {
            kept: Kept::new(vec![37; 1 << 20]),
            ..FrameContext::default()
        };
        let again = context.clone();
        let data = |c: &FrameContext| c.kept.data.as_ref().unwrap().0.as_ptr();
        assert_eq!(data(&context), data(&again));
        let sent = runner.told(1, &context);
        assert!(serde_json::to_vec(&sent.kept).unwrap().len() < 256);
        assert!(sent.kept.data.is_none());
        let next = runner.told(1, &again);
        assert_eq!(next.kept.id, context.kept.id);
        assert!(next.kept.data.is_none());
        let mut changed = context;
        changed.kept = Kept::new(vec![38; 1 << 20]);
        let updated = runner.told(1, &changed);
        assert_ne!(next.kept.id, updated.kept.id);
        let small = Kept::new(vec![1, 2, 3]);
        assert_eq!(serde_json::to_value(small).unwrap()["data"], "AQID");
    }

