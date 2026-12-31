//! Exercise the real mailbox, RAM budget and published bar with deterministic
//! completion order. No background worker may race the simulated completions.
use super::super::*;
use super::{ImageData, Pixels};

use crate::session::SharedSession;

fn bar(p: &mut PlaybackPreview, session: &SharedSession) -> Vec<i64> {
    let target = Some([session.lock().preview_options().resolution.unwrap_or(1); 2]);
    p.publish_at(session, RATE, target, None);
    let s = session.lock();
    let (path, _, _) = s.cached_preview.as_ref().unwrap();
    let spans = s.preview_marks(path);
    spans
        .iter()
        .flat_map(|r| RATE.time_to_frame(r.start)..RATE.time_to_frame(r.end))
        .collect()
}

#[test]
fn no_green_from_another_resolution() {
    let Some(mut p) = parked(3, [10]) else { return };
    let session = SharedSession::default();
    assert_eq!(bar(&mut p, &session), [10]);
    p.publish_at(&session, RATE, Some([2; 2]), None);
    assert!(session.lock().cached_preview.as_ref().unwrap().2.is_empty());
    session.lock().preview.profiles[0].resolution = Some(4);
    assert!(bar(&mut p, &session).is_empty());
    session.lock().preview.profiles[0].resolution = None;
    assert_eq!(bar(&mut p, &session), [10]);
}

#[test]
fn pending_frames_only_keep_their_previous_marks() {
    let Some(mut p) = parked(3, [10]) else { return };
    let session = SharedSession::default();
    assert_eq!(bar(&mut p, &session), [10]);
    let shared = p.shared.clone();
    let change = |f: fn(&mut kept::RamFrames, &SceneKey)| {
        let mut state = shared.state.lock().unwrap();
        let cache = &mut state.cache;
        f(&mut cache.ram, cache.scene.as_ref().unwrap());
        cache.revision += 1;
    };
    change(|ram, scene| {
        ram.insert(scene.frame(at(11)), pixels(), BYTES, vec![], 2);
        ram.suspect_all();
        assert!(!ram.contains(&scene.frame(at(10))));
    });
    assert_eq!(bar(&mut p, &session), [10]);
    assert!(session.lock().cached_preview.as_ref().unwrap().1.is_none());
    change(|ram, scene| {
        ram.remove(&scene.frame(at(10)));
        ram.confirm(&scene.frame(at(11)));
    });
    assert_eq!(bar(&mut p, &session), [11]);
}

const RATE: FrameRate = FrameRate::FPS_30;
const BYTES: u64 = 64;
fn at(frame: i64) -> Time {
    RATE.frame_to_time(frame)
}

fn pixels() -> Arc<RamFrame> {
    Arc::new(RamFrame {
        pixels: Pixels::new(ImageData {
            width: 4,
            height: 4,
            format: wgpu::TextureFormat::Rgba8Unorm,
            bytes_per_row: 16,
            data: vec![42; BYTES as usize],
        }),
        rect: IRect::from_size(4, 4),
        errors: Vec::new(),
        channels: None,
        working: None,
    })
}

fn parked(capacity: u64, frames: impl IntoIterator<Item = i64>) -> Option<PlaybackPreview> {
    let gpu = bae_gpu::testing::shared_context()?;
    let mut p = PlaybackPreview::new(gpu, Arc::new(ViewportTextureRegistry::new()));
    p.running = true;
    p.set_ram_budget(capacity * BYTES);
    let path = PrimPath::new("/comps/bar").unwrap();
    let _ = p.poll(
        &Stage::new(),
        &Resources::new(),
        &path,
        at(10),
        RATE,
        TimeRange::new(at(10), at(11)),
        false,
        0,
        [1; 2],
        false,
        &egui::Context::default(),
    );
    let mut state = p.shared.state.lock().unwrap();
    let scene = state.cache.scene.clone().unwrap();
    let frame = pixels();
    for i in frames {
        state
            .cache
            .ram
            .insert(scene.frame(at(i)), frame.clone(), BYTES, vec![], 1);
    }
    drop(state);
    Some(p)
}
