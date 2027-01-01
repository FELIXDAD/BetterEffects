#[test]
fn effect_crop_cost() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let dir = tempfile::tempdir().unwrap();
    let main = PrimPath::new("/comps/main").unwrap();
    let source = picture_file(dir.path(), [200, 140], [0, 0, 200, 140]);
    let picture = RenderLayer::new(main.child("picture").unwrap(), source);
    let mut picture = with_effects(
        picture,
        &[(
            "ADBE BEZMESH",
            vec![
                (1, Value::Vec2([191.59403996163758, -6.111012551297286])),
                (2, Value::Vec2([21.385837274391882, 134.62965076649354])),
                (3, Value::Vec2([190.85954240195943, 56.37084357143033])),
                (4, Value::Vec2([177.97567377085286, 114.10930730256514])),
                (5, Value::Vec2([204.21687471335736, 64.75292848478901])),
                (7, Value::Vec2([-8.967690010770262, 40.18860257467112])),
                (9, Value::Vec2([200.86692174988144, -9.333046582869603])),
                (10, Value::Vec2([101.86400080602817, 104.38146266690825])),
                (11, Value::Vec2([118.04252401549533, 106.43730511624001])),
                (12, Value::Vec2([115.59622827244735, 75.64886854872273])),
                (14, Value::Int(5)),
            ],
        )],
    );
    picture.track_matte = Some(TrackMatte {
        layer: 1,
        mode: TrackMatteMode::Alpha,
    });
    let mut matte = RenderLayer::new(
        main.child("matte").unwrap(),
        LayerContent::Solid {
            color: [1.; 4],
            width: 15,
            height: 23,
        },
    );
    matte.visible = false;
    matte.transform = DAffine2::from_translation(DVec2::new(25., 45.));
    let mut comp = RenderComp::new(main, 200, 140);
    comp.layers = vec![picture, matte];

    let request = RenderRequest {
        purpose: RenderPurpose::Final,
        depth: BitDepth::Float32,
        ..RenderRequest::full()
    };
    let mut time = |name, comp: &RenderComp| {
        let mut elapsed = Vec::new();
        let mut area = 0;
        for i in 0..28 {
            let from = std::time::Instant::now();
            let frame = renderer.render_frame(comp, &request).unwrap();
            assert!(!frame.incomplete);
            gpu.device()
                .poll(bae_gpu::wgpu::PollType::wait_indefinitely())
                .unwrap();
            if i >= 8 {
                elapsed.push(from.elapsed().as_nanos());
                area = frame.stats.effect_texels;
            }
        }
        assert!(area > 0);
        elapsed.sort_unstable();
        eprintln!("BENCH {name} {area} {} {}", elapsed[9], elapsed[10]);
    };
    time("matte", &comp);
    comp.layers[0].track_matte = None;
    comp.layers.truncate(1);
    time("plain", &comp);
}
