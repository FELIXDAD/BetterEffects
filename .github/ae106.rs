#[test]
fn effect_references_follow_the_three_measured_ae_106_states() {
    let gpu = gpu().expect("software Vulkan adapter");
    let mut r = Renderer::new(gpu);
    r.effects_mut().register(Arc::new(Paint(
        EffectDef {
            match_name: "test.blue".into(),
            name: "Blue".into(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        },
        wgpu::Color::BLUE,
    )));
    let red = [255u8, 0, 0, 255];
    let blue = [0u8, 0, 255, 255];
    for (name, refs, modes, expected) in [
        ("initial", &[][..], ["add", "add"], [blue, blue, blue]),
        ("one", &[1][..], ["add", "add"], [[0; 4], blue, red]),
        (
            "modes",
            &[2, 1, 2][..],
            ["none", "intersect"],
            [red, blue, blue],
        ),
    ] {
        let mut b = SceneBuilder::new();
        let comp = b
            .comp(name, 120, 64, FrameRate::FPS_30, Time::from_seconds(1.))
            .unwrap();
        let layer = b
            .solid_layer(&comp, "Red", [1., 0., 0., 1.], [120, 64], [0., 0.])
            .unwrap();
        let left = b
            .mask(&layer, "Left", rect_path(0., 0., 80., 64.), modes[0])
            .unwrap();
        let right = b
            .mask(&layer, "Right", rect_path(40., 0., 120., 64.), modes[1])
            .unwrap();
        b.prim(&format!("{}/effects", layer.as_str()), "Folder")
            .unwrap();
        let fx = b
            .prim(&format!("{}/effects/paint", layer.as_str()), "Effect")
            .unwrap();
        b.set(&fx, "match_name", Value::String("test.blue".into()))
            .unwrap();
        for (i, &which) in refs.iter().enumerate() {
            let path = if which == 1 { &left } else { &right };
            b.set(
                &fx,
                &bae_model::effect::mask_attr(i),
                Value::PrimRef(path.clone()),
            )
            .unwrap();
        }
        let stage = b.into_stage();
        let rc = AnimEvaluator::new(None)
            .evaluate(&stage, &comp, Time::ZERO)
            .unwrap();
        let frame = r.render_frame(&rc, &RenderRequest::full()).unwrap();
        let image = r.read_rgba8(&frame, OutputAlpha::Premultiplied).unwrap();
        for (x, want) in [20, 60, 100].into_iter().zip(expected) {
            let i = ((32 * image.width + x) * 4) as usize;
            let pixel = &image.data[i..i + 4];
            println!("AE106 {name} ({x},32) {pixel:?}");
            assert!(pixel.iter().zip(want).all(|(&x, y)| x.abs_diff(y) <= 1));
        }
    }
}
