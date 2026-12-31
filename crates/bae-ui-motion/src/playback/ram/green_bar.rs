//! Exercise the real mailbox, RAM budget and published bar with deterministic
//! completion order. No background worker may race the simulated completions.
use super::super::*;
use super::{ImageData, Pixels};
use crate::session::SharedSession;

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

fn bar(p: &mut PlaybackPreview, session: &SharedSession) -> Vec<i64> {
    let target = Some([session.lock().preview_options().resolution.unwrap_or(1); 2]);
    p.publish_at(session, RATE, target);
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
    p.publish_at(&session, RATE, Some([2; 2]));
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

fn next(p: &PlaybackPreview) -> (Arc<Scene>, Time, u64) {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut m = p.shared.state.lock().unwrap();
        if let Work::Render(scene, t, _) = m.next_frame() {
            m.queued.push(t);
            return (scene, t, m.epoch);
        }
        drop(m);
        assert!(Instant::now() < until, "idle scan left a hole");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn filling_n_minus_one_does_not_evict_n_plus_one() {
    let Some(mut p) = parked(3, [11, 2, 10]) else {
        return;
    };
    p.prefetch(Some(idle::around(
        TimeRange::new(at(0), at(20)),
        at(10),
        RATE,
    )));
    let (scene, time, epoch) = next(&p);
    assert_eq!(time, at(9));
    let frame = pixels();
    let slot = frame
        .upload(&p.gpu, &p.registry, &Arc::default(), time)
        .unwrap();
    deliver(
        &p.shared,
        epoch,
        &scene,
        slot,
        vec![],
        Arc::new(FrameReads::untracked()),
        Some(frame),
    );
    assert_eq!(bar(&mut p, &SharedSession::default()), [9, 10, 11]);
}

#[test]
fn idle_revisits_a_transient_miss_without_input() {
    let Some(p) = parked(3, [10]) else { return };
    p.prefetch(Some(idle::around(
        TimeRange::new(at(10), at(13)),
        at(10),
        RATE,
    )));
    let (_, time, _) = next(&p);
    assert_eq!(time, at(11));
    // A cold source retired the request without a picture or a hard failure.
    p.shared.state.lock().unwrap().queued.clear();
    let (scene, later, epoch) = next(&p);
    assert_eq!(later, at(12));
    failed(&p.shared, epoch, &scene, later, "permanent");
    let mut m = p.shared.state.lock().unwrap();
    // Advance only the retry deadline. A hard failure must never reappear.
    for delay in [100, 200] {
        if delay == 200 {
            assert!(
                matches!(m.next_frame(), Work::Later(left) if left == Duration::from_millis(delay))
            );
        }
        let pending = &mut m.demand.as_mut().unwrap().idle_pending[0];
        assert_eq!(pending.time, at(11));
        assert!(pending.after.is_some());
        pending.after = Some(Instant::now());
        assert!(matches!(m.next_frame(), Work::Render(_, t, _) if t == at(11)));
    }
    assert!(matches!(m.next_frame(), Work::Wait));
    assert!(m.demand.as_ref().unwrap().idle_pending.is_empty());
}

/// Measure unchanged UI passes separately from a full rebuild on the same
/// 10,000 frames. Time only publishing and issuing the timeline paint commands.
#[test]
#[ignore = "same-machine preview comparison"]
fn parked_bar_cost() {
    let Some(mut p) = parked(10_000, 0..10_000) else {
        return;
    };
    let session = SharedSession::default();
    let ctx = egui::Context::default();
    let axis = crate::timeline::TimeAxis {
        left: 0.,
        width: 1920.,
        start: at(0),
        span: at(10_000),
    };
    assert_eq!(bar(&mut p, &session).len(), 10_000);
    for rebuild in [false, true] {
        let mut samples = Vec::new();
        for _ in 0..101 {
            if rebuild {
                p.shared.state.lock().unwrap().cache.revision += 1;
            }
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let now = Instant::now();
                p.publish_at(&session, RATE, Some([1; 2]));
                let s = session.lock();
                let (path, _, _) = s.cached_preview.as_ref().unwrap();
                for r in s.preview_marks(path) {
                    ui.painter().hline(
                        axis.x(r.start)..=axis.x(r.end),
                        10.,
                        egui::Stroke::new(3., egui::Color32::GREEN),
                    );
                }
                samples.push(now.elapsed());
            });
            out.textures_delta.clear();
        }
        samples.sort_unstable();
        eprintln!(
            "bar frames=10000 rebuild={rebuild} median={:?} p95={:?}",
            samples[50], samples[95]
        );
    }
}

#[test]
fn shrinking_while_parked_keeps_near_frames_and_breaks_ties() {
    let Some(mut p) = parked(5, [9, 10, 11, 0, 15]) else {
        return;
    };
    let session = SharedSession::default();
    for (count, expected) in [(3, vec![9, 10, 11]), (2, vec![9, 10]), (1, vec![10])] {
        let mut m = p.shared.state.lock().unwrap();
        let order = m.demand.as_ref().map(PlayOrder::of);
        m.cache.fit(0, count * BYTES, order);
        drop(m);
        assert_eq!(bar(&mut p, &session), expected);
    }
}

#[test]
fn adjacent_rounded_frame_starts_still_describe_a_parked_view() {
    let rate = FrameRate::new(27_123, 1_000);
    let range = TimeRange::new(Time::ZERO, rate.frame_to_time(1));
    assert!(range.duration() > rate.frame_duration());
    assert!(single_frame(range, rate));
    assert!(!single_frame(
        TimeRange::new(Time::ZERO, rate.frame_to_time(2)),
        rate
    ));
}
