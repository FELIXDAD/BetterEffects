//! The graphics device is lost while a project is open: the panels go on with the next one.
use super::*;
use bae_gpu::viewport::ViewportTextureRegistry;
use bae_gpu::{GpuContext, GpuContextDescriptor};
use std::time::{Duration, Instant};

/// The pixels of the largest viewer's picture on the screen.
fn picture(h: &Ui, registry: &ViewportTextureRegistry, gpu: &GpuContext) -> Option<Vec<u8>> {
    let pictures = h.output().shapes.iter().filter_map(|s| {
        let egui::TextureId::User(handle) = s.shape.texture_id() else {
            return None;
        };
        Some((s.shape.visual_bounding_rect().area(), handle))
    });
    let (_, handle) = pictures.max_by(|a, b| a.0.total_cmp(&b.0))?;
    let entry = (registry.snapshot().into_iter()).find(|e| e.display_handle == Some(handle))?;
    let texture = entry.texture?.view.texture().clone();
    Some(
        bae_gpu::transfer::read_texture(gpu, &texture)
            .expect("a picture of this device")
            .data,
    )
}

/// Frames until the picture is `wanted`.
fn until(h: &mut Ui, what: &str, mut wanted: impl FnMut(&Ui) -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !wanted(h) {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
        frame(h);
    }
}

/// What was shown on a device that was lost is shown again on the next: in the Composition
/// panel, also when it was playing, and in the others that keep pictures of their own.
#[test]
fn the_panels_go_on_with_another_device() {
    const TEST: &str = "acceptance::lost_card::the_panels_go_on_with_another_device";
    // (With devices of its own.)
    if !in_child(TEST, &[]) {
        return;
    }
    let desc = GpuContextDescriptor::default().with_env();
    let Ok(mut gpu) = GpuContext::new_headless(desc) else {
        return;
    };
    let mut gui = Gui::new();
    let registry = gui.app.resource::<Arc<ViewportTextureRegistry>>();
    let registry = registry.expect("the registry of the app").clone();
    gui.app.insert_resource(gpu.clone());
    let mut h = gui_with(gui);
    comp_with(&mut h, &["motion.layer.new.solid", "shape:ellipse"]);
    for panel in ["lumetri_scopes", "layer", "footage", "composition"] {
        to_front(&mut h, panel);
    }
    // The picture that stays the same for a while.
    let mut last = (None, Instant::now());
    until(&mut h, "no picture", |h| {
        let now = picture(h, &registry, &gpu);
        if now != last.0 {
            last = (now, Instant::now());
        }
        last.0.is_some() && last.1.elapsed() > Duration::from_secs(1)
    });
    let before = last.0.expect("a picture");
    assert!(
        (before.as_chunks::<16>().0.iter()).any(|p| p != &before[..16]),
        "one colour"
    );

    for playing in [false, true] {
        if playing {
            key(&mut h, Modifiers::NONE, Key::Space);
            assert!(h.state().is_playing());
            for _ in 0..20 {
                frame(&mut h);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        gpu.simulate_device_loss();
        assert!(gpu.is_lost());
        // As `Shell::recover_device`.
        crate::shell::let_go_of_device(&mut h.state_mut().app);
        gpu = gpu.recreate().expect("another device");
        h.state_mut().app.insert_resource(gpu.clone());
        frame(&mut h);
        if playing {
            until(&mut h, "it plays nothing", |h| {
                picture(h, &registry, &gpu).is_some()
            });
            key(&mut h, Modifiers::NONE, Key::Space);
            assert!(!h.state().is_playing());
            key(&mut h, Modifiers::NONE, Key::Home);
        }
        until(&mut h, "another picture than before", |h| {
            picture(h, &registry, &gpu).as_ref() == Some(&before)
        });
        for panel in ["lumetri_scopes", "layer", "footage", "composition"] {
            to_front(&mut h, panel);
        }
        assert_eq!(gpu.uncaptured_error_count(), 0, "playing: {playing}");
    }
}
