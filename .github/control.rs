    #[test]
    fn measure_same_control() {
        static STEPS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
        unsafe extern "C" fn histogram(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            layer: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the bar handles setup and context lifetime. On DRAW
            // these are the host's suites, the current effect and its event.
            unsafe {
                if cmd as u32 != ae::PF_Cmd_EVENT as u32
                    || (*extra.cast::<ae::PF_EventExtra>()).e_type as i64
                        != ae::PF_Event_DRAW as i64
                {
                    return bar(cmd, input, output, params, layer, extra);
                }
                STEPS.lock().unwrap().push("draw");
                let ui: &ae::PF_EffectCustomUISuite2 =
                    suite(&*input, ae::kPFEffectCustomUISuite, 2);
                let options: &ae::AEGP_LayerRenderOptionsSuite2 =
                    suite(&*input, ae::kAEGPLayerRenderOptionsSuite, 2);
                let frames: &ae::AEGP_RenderAsyncManagerSuite1 =
                    suite(&*input, ae::kAEGPRenderAsyncManagerSuite, 1);
                let render: &ae::AEGP_RenderSuite5 = suite(&*input, ae::kAEGPRenderSuite, 8);
                let mut manager = std::ptr::null_mut();
                let mut source = std::ptr::null_mut();
                let mut receipt = std::ptr::null_mut();
                let mut world = std::ptr::null_mut();
                if ui.PF_GetContextAsyncManager.unwrap()(input, extra.cast(), &mut manager) != 0
                    || options.AEGP_NewFromUpstreamOfEffect.unwrap()(
                        0,
                        (*input).effect_ref.cast(),
                        &mut source,
                    ) != 0
                {
                    return 3;
                }
                let ask = frames
                    .AEGP_CheckoutOrRender_LayerFrame_AsyncManager
                    .unwrap();
                let error = ask(manager, 17, source, &mut receipt);
                options.AEGP_Dispose.unwrap()(source);
                if error != 0 {
                    return error;
                }
                if receipt.is_null() {
                    STEPS.lock().unwrap().push("empty");
                    return 0;
                }
                let status = render.AEGP_GetReceiptWorld.unwrap()(receipt, &mut world);
                STEPS
                    .lock()
                    .unwrap()
                    .push(if world.is_null() { "empty" } else { "ready" });
                render.AEGP_CheckinFrame.unwrap()(receipt);
                status
            }
        }
        let _canvas = canvas();
        let mut plugin = set_up("Histogram", histogram);
        plugin.out_flags2 = ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER as u32;
        let mut editors = Editors::default();
        let draw = event(UiEventKind::Draw, 0, 0);
        for (n, revision) in [51, 52, 52, 53, 53, 54, 54].into_iter().enumerate() {
            let mut request = dialog(DialogAction::Event(draw), vec![ParamValue::Float(1.0)]);
            request.context.animation.document = revision;
            request.layer.bounds = [0.0, 0.0, 640.0, 360.0];
            let asks = Asks {
                frames: Box::new(|_, _, _| {
                    STEPS.lock().unwrap().push("pixels");
                    Some(([640, 360], vec![255; 640 * 360 * 4]))
                }),
                ..Asks::none()
            };
            let start = std::time::Instant::now();
            plugin.event(&mut editors, request, draw, asks).unwrap();
            let elapsed = start.elapsed().as_nanos();
            let steps = std::mem::take(&mut *STEPS.lock().unwrap());
            assert_eq!(steps.last(), Some(&"ready"));
            if n > 0 {
                let pixels = steps.iter().filter(|s| **s == "pixels").count();
                eprintln!("SDK018_REDRAW {n} {elapsed} {pixels} {steps:?}");
            }
        }
        plugin.close_all(editors);
    }

