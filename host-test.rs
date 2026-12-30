    /// The render's pre-render can ask for more than the bounds call did.
    /// No time can be silently replaced by the current frame.
    #[test]
    fn smart_render_replans_missing_times_before_drawing() {
        let module = super::dialog::tests::set_up("Steps", steps);
        let mut when = still_frame();
        when.at.time = 9;
        let values = [ParamValue::Layer(when.layer.id)];
        let context = FrameContext::default();
        let mut instance = module.instance(1, &when, [4, 2], &Default::default()).unwrap();
        fn world(pixels: &mut [u8]) -> World<'_> { World {
            width: 4,
            height: 2,
            depth: Depth::Eight,
            origin: [0, 0],
            pixels,
        } }
        let mut now = [255, 1, 0, 0].repeat(8);
        let mut out = [0; 32];
        let first = module.render(
            &mut instance, &when, &values, &mut world(&mut now), &mut [], &mut [], &[],
            &context, &mut world(&mut out),
        );
        assert!(matches!(first, Err(Error::NeedsTimes)), "{first:?}");
        let at = |time| LayerTime { time, scale: 30 };
        let earlier = [(0, at(8)), (0, at(7)), (0, at(6))];
        assert_eq!(instance.times.of(when.at), earlier);
        let mut a = [255, 2, 0, 0].repeat(8);
        let mut b = [255, 3, 0, 0].repeat(8);
        let mut c = [255, 1, 0, 0].repeat(8);
        module.render(
            &mut instance, &when, &values, &mut world(&mut now),
            &mut [(0, at(8), world(&mut a)), (0, at(7), world(&mut b)), (0, at(6), world(&mut c))],
            &mut [], &[], &context, &mut world(&mut out),
        ).unwrap();
        assert_eq!(out[1], 1 + (2 << 2) + (3 << 4) + (1 << 6));
        module.forget(instance);
    }

