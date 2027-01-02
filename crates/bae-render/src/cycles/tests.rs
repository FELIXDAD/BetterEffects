use super::*;
use crate::{AssetFiles, Camera, LayerSwitchUse, anim::active_camera};
use bae_anim::EvaluatedComp;
use bae_model::{PrimType, Project, Stage, Time};

pub(super) fn walkthrough() -> (Stage, EvaluatedComp, Camera) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/trial/demo/演示.bae");
    let stage = Project::open(path).unwrap().stage;
    let comp = stage
        .prims_of(&PrimType::COMP)
        .iter()
        .find(|p| enabled(&stage, p))
        .cloned()
        .unwrap();
    let ec = bae_anim::evaluate_comp(&stage, &comp, Time::from_seconds(2.)).unwrap();
    let camera = active_camera(&ec, LayerSwitchUse::CURRENT).unwrap();
    (stage, ec, camera)
}

fn scene(stage: &Stage, ec: &EvaluatedComp, camera: Camera) -> Arc<Scene> {
    Scene::evaluate(stage, ec, camera, &AssetFiles::open(None), true).unwrap()
}

fn flags(current: &Scene, prev: Option<&Scene>) -> u32 {
    let packet = current.packet(prev, 77, Settings::preview(current, false), 127);
    let word = |i: usize| u32::from_le_bytes(packet[i..i + 4].try_into().unwrap());
    assert_eq!(word(0) as usize, packet.len() - 4);
    assert_eq!(word(8), 77);
    word(4) & 63
}

#[test]
fn walkthrough_updates_are_incremental() {
    let (stage, mut ec, mut camera) = walkthrough();
    let initial = scene(&stage, &ec, camera);
    assert_eq!(initial.layers.len(), 4);
    assert_eq!(initial.frame, 50);
    assert_eq!(flags(&initial, None), 63);
    assert_eq!(flags(&initial, Some(&initial)), 0);
    camera.zoom *= 1.1;
    let zoom = scene(&stage, &ec, camera);
    assert_eq!(flags(&zoom, Some(&initial)), 1);
    let at = initial.layers[0];
    ec.layers[at].world_matrix.w_axis.x += 5.;
    let moved = scene(&stage, &ec, camera);
    assert_eq!(flags(&moved, Some(&zoom)), 16);
    ec.layers[at].mesh.as_mut().unwrap().base_color = [0.89, 0.12, 0.57, 1.];
    let painted = scene(&stage, &ec, camera);
    assert_eq!(flags(&painted, Some(&moved)), 4);
    ec.layers
        .iter_mut()
        .find_map(|v| v.light.as_mut())
        .unwrap()
        .intensity *= 1.5;
    let relit = scene(&stage, &ec, camera);
    assert_eq!(flags(&relit, Some(&painted)), 32);
    let mut keys = [initial.key, zoom.key, moved.key, painted.key, relit.key];
    keys.sort_unstable();
    assert!(keys.windows(2).all(|p| p[0] != p[1]));
}

#[test]
fn instances_share_geometry_and_scrubs_use_low_resolution() {
    let (stage, mut ec, camera) = walkthrough();
    let a = scene(&stage, &ec, camera);
    let mut twin = ec.layers[a.layers[0]].clone();
    twin.world_matrix.w_axis.x += 20.;
    ec.layers.push(twin);
    let b = scene(&stage, &ec, camera);
    assert_eq!(b.layers.len(), 5);
    let full = Settings::preview(&b, false);
    let fast = Settings::preview(&b, true);
    assert_eq!((fast.width, fast.height, fast.samples), (1280, 720, 1));
    assert_eq!((full.width, full.height), (1920, 1080));
    assert_eq!(
        b.packet(None, 1, full, 127).len(),
        a.packet(None, 1, full, 127).len() + 52
    );
}

#[test]
fn animated_camera_and_objects_change_the_final_frame() {
    let (stage, ec, camera) = walkthrough();
    let first = scene(&stage, &ec, camera);
    let next = bae_anim::evaluate_comp(&stage, &ec.path, Time::from_seconds(2.04)).unwrap();
    let second = scene(
        &stage,
        &next,
        active_camera(&next, LayerSwitchUse::CURRENT).unwrap(),
    );
    assert_ne!(second.key, first.key);
    assert_eq!(second.frame, 51);
    assert_eq!(flags(&second, Some(&first)), 1 | 16);
}

#[test]
fn transparent_preview_uses_straight_alpha() {
    let frame = Image {
        size: [2, 1],
        samples: 1,
        done: true,
        device: "CPU".into(),
        half: Vec::new(),
        pixels: vec![[0., 0., 0., 0.], [0.125, 0., 0., 0.5]],
    };
    assert_eq!(frame.display(), [0, 0, 0, 0, 137, 0, 0, 128]);
}

#[test]
fn interactive_mailbox_presents_finished_frames_and_cancels_only_queued_motion() {
    let mut m = Mailbox::default();
    let frame = || {
        Ok(PreviewFrame {
            size: [1, 1],
            rgba: vec![1, 2, 3, 255],
            samples: 1,
            done: true,
            device: "test".into(),
        })
    };
    let (a, stream) = m.advance(false);
    m.publish(a, stream, frame());
    // Request B arrived between completion of A and polling the view.
    let (b, next) = m.advance(true);
    assert_eq!(stream, next);
    assert!(!m.reply.take().unwrap().unwrap().done);
    // B was running when C came in. C has not started yet and will be coalesced.
    let (c, _) = m.advance(true);
    m.publish(b, stream, frame());
    assert!(!m.reply.take().unwrap().unwrap().done);
    let (d, _) = m.advance(true);
    assert_ne!(m.generation, c);
    m.publish(d, stream, frame());
    assert!(m.reply.take().unwrap().unwrap().done);
    // A seek, an undo or a final-quality request must cut off that stream.
    let (e, final_stream) = m.advance(false);
    assert_ne!(stream, final_stream);
    m.publish(d, stream, frame());
    assert!(m.reply.is_none());
    m.publish(e, final_stream, frame());
    assert!(m.reply.unwrap().unwrap().done);
}

#[test]
fn interactive_display_delivers_while_moving_and_clears_queued_images_on_seek() {
    let (wake, ready) = std::sync::mpsc::channel();
    let preview = Preview::spawn_with_wake(move || {
        let _ = wake.send(());
    })
    .unwrap();
    let readback = |generation, stream| Readback {
        generation,
        stream,
        image: Ok(Image {
            size: [2, 1],
            samples: 1,
            done: true,
            device: "test".to_owned(),
            pixels: Vec::new(),
            half: [0_u16, 0, 0, 0, 0x3800, 0, 0, 0x3c00]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect(),
        }),
    };
    let mut m = preview.mailbox.lock();
    let (a, stream) = m.advance(false);
    m.pending = Some(readback(a, stream));
    let (b, _) = m.advance(true);
    let convert = preview.convert.as_ref().unwrap();
    convert.send(()).unwrap();
    drop(m);
    ready
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let frame = preview.take().unwrap().unwrap();
    assert!(!frame.done);
    assert_eq!(frame.rgba, [0, 0, 0, 0, 188, 0, 0, 255]);
    let mut m = preview.mailbox.lock();
    m.pending = Some(readback(b, stream));
    m.advance(false);
    drop(m);
    assert!(!Mailbox::convert(&preview.mailbox));
    assert!(preview.take().is_none());
}
