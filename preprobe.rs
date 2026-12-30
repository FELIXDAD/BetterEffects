
#[cfg(test)]
#[test]
fn hevc_pre_render_from_saved_template() {
    use templates::Output;
    let mut library = Library::default();
    let mut module = QueueOutput::new(ExportFormat::Hevc, "test.mp4".into(), Default::default());
    module.bits = 10;
    module.constant_bit_rate = true;
    module.bit_rate_mbps = 21.0;
    library.outputs.insert("Main 10".into(), Output::capture(&module));
    library.output_defaults.insert(Purpose::PreRender, "Main 10".into());
    let json = serde_json::to_string(&library).unwrap();
    let store = Arc::new(Store::new(None));
    store.replace(serde_json::from_str(&json).unwrap()).unwrap();
    let q = SharedRenderQueue::default();
    q.use_templates(&store);
    let mut q = q.lock();
    assert_eq!(q.format_for(Purpose::PreRender), ExportFormat::Hevc);
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let comp = scene.comp("main", 320, 240, FrameRate::FPS_30, Time::ONE_SECOND).unwrap();
    let info = bae_motion::query::comp_info(&scene.into_stage(), &comp).unwrap();
    let id = q.add_pre_render(&info, Path::new("test.mp4"));
    let item = q.item_mut(id).unwrap();
    assert!(matches!(item.post_render, PostRender::ImportReplace(_)));
    let out = &item.outputs[0];
    assert_eq!(out.format, ExportFormat::Hevc);
    assert_eq!(out.output, "test.mp4");
    assert_eq!(out.bits, 10);
    assert!(out.holds_bit_rate());
    assert_eq!(out.bit_rate_mbps, 21.0);
}
