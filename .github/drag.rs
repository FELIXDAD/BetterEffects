
/// CI-only camera probe for a single orbit with the pointer held down.
#[test]
fn three_camera_queries_with_the_pointer_still_down() {
    let mut h = H::new();
    let path = h.layer("camera");
    h.tools().lock().set(Tool::OrbitPoi);
    h.frame(Vec::new(), Modifiers::NONE);
    let revision = h.stage.revision();
    let mut previous = None;
    for (x, y) in [(348.0, 195.0), (384.0, 212.0), (421.0, 225.0)] {
        if previous.is_none() {
            h.drag_to((320.0, 180.0), (x, y), Modifiers::NONE);
        } else {
            let at = h.screen(x, y);
            let change = h.move_to(at, Modifiers::NONE, Vec::new());
            assert!(change.invocations.is_empty());
        }
        let preview = h.viewer.camera_drag.as_ref().unwrap().project_camera();
        let comp = h.viewer.last_comp.as_ref().unwrap();
        let mut eval = bae_render::AnimEvaluator::new(None);
        let rc = eval.convert(&h.stage, comp, 0).unwrap();
        let shown = crate::live_preview::with_camera(rc, preview.as_ref());
        let layers = bae_render::graph::scene_layers(
            &shown,
            None,
            bae_render::effect::LayerDetail::Placement,
        );
        let camera = shown.view_camera();
        let queried = layers.iter().find(|l| l.path == path).unwrap().world;
        let probe = bae_render::Camera::new(queried, camera.zoom);
        let point = bae_anim::glam::DVec3::new(233.0, 98.0, 94.0);
        let size = bae_anim::glam::DVec2::new(640.0, 360.0);
        let pixel = probe.project(point, size).unwrap();
        println!(
            "Orbit\t{x}\t{y}\t{}\t{}\t{}\t{:?}\t{:?}",
            pixel.x, pixel.y, camera.zoom, queried.to_cols_array(), camera.world.to_cols_array()
        );
        assert_eq!(queried, camera.world);
        assert_eq!(Some(pixel), camera.project(point, size));
        assert_ne!(Some(queried), previous);
        assert_eq!(revision, h.stage.revision());
        previous = Some(queried);
    }
    let release = h.release((421.0, 225.0), Modifiers::NONE);
    assert_eq!(release.invocations.len(), 1);
    assert_eq!(release.invocations[0].id, "attr.set_many");
}
