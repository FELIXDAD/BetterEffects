use super::*;
use bae_ui::presence::{Collaborator, Collaborators};

fn shared() -> (H, TimelinePanel) {
    let mut h = H::new();
    h.resources.insert(bae_gpu::level::Level::High);
    h.run(
        "layer.trim",
        json!({"layers":[h.layer],"in_point":SEC,"out_point":5*SEC}),
    );
    let peers = Collaborators::default();
    peers.set(vec![Collaborator {
        id: "peer".into(),
        name: "Chris".into(),
        color: egui::Color32::LIGHT_RED,
        editing: vec![(h.layer.clone(), "transform:position".into())],
        ..Default::default()
    }]);
    h.resources.insert(peers);
    h.painted_text = Some(Vec::new());
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    (h, tl)
}

fn remote(h: &mut H, cmd: &str, params: Json) {
    let mut peer = h.stage.snapshot_reader()().unwrap();
    let author = AuthorId::new("user:peer").unwrap();
    let id = h.stage.layer_stack()[0].clone();
    let since = h.stage.sublayer(&id).unwrap().version();
    h.reg.execute(&mut peer, &author, cmd, params).unwrap();
    let bytes = peer.sublayer(&id).unwrap().export_updates(&since).unwrap();
    h.stage.import_updates(&id, &bytes).unwrap();
}

#[test]
fn remote_bar_slides_but_the_stage_and_hits_are_final() {
    let (mut h, mut tl) = shared();
    let old = tl.last_bars[0].1;
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer],"delta":SEC}),
    );
    let revision = h.stage.revision();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = tl.last_bars[0].1;
    assert!(goal.left() > old.left() + 10.);
    let painted = |h: &H| {
        h.painted_fills
            .iter()
            .find(|(r, _)| (r.width() - old.width()).abs() < 1. && (r.top() - old.top()).abs() < 1.)
            .unwrap()
            .0
            .left()
    };
    let distance = goal.left() - old.left();
    let fraction = |h: &H| (painted(h) - old.left()) / distance;
    assert!(
        (0.01..0.4).contains(&fraction(&h)),
        "no motion in the first frame"
    );
    for _ in 0..2 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    assert!(
        (0.45..0.60).contains(&fraction(&h)),
        "50ms: {}",
        fraction(&h)
    );
    h.time += 0.051;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!((painted(&h) - goal.left()).abs() < 1.);
    assert_eq!(h.stage.revision(), revision);
}

#[test]
fn local_moves_undo_and_playback_never_interpolate() {
    let (mut h, mut tl) = shared();
    let layer = h.layer.clone();
    let params = json!({"layers":[layer],"delta":SEC});
    let final_bar =
        |h: &H, tl: &TimelinePanel| h.painted_fills.iter().any(|(r, _)| *r == tl.last_bars[0].1);
    h.run("layer.shift_time", params.clone());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(final_bar(&h, &tl));
    h.undo();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(final_bar(&h, &tl));
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().play(&info);
    remote(&mut h, "layer.shift_time", params);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(final_bar(&h, &tl));
}

#[test]
fn key_halves_follow_the_bar_without_moving_the_hit_target() {
    let (mut h, _) = shared();
    h.keys(ROT, &[(2.0, float(5.0)), (4.0, float(9.0))]);
    let key = h.key(ROT, 2.);
    let mut tl = h.bars();
    let at = bar_key(&tl, &key);
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer],"delta":SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.last_keys[0].1.x > at.x + 10.);
    let dx = (tl.last_keys[0].1.x - at.x)
        * (1. - (1. + std::f32::consts::TAU / 10.8) * (-std::f32::consts::TAU / 10.8).exp());
    let grip = tl
        .motion_anchor(&layer, Some(ROT), tl.last_keys[0].1)
        .unwrap();
    assert!(grip.distance(at + vec2(dx, 0.)) < 0.1);
    // Each end key has two textured halves, with optional peer tint
    // overlays. Both halves must share the same moving anchor.
    let faces = h
        .painted_shapes
        .iter()
        .find_map(|s| {
            let egui::Shape::Mesh(mesh) = &s.shape else {
                return None;
            };
            let faces: Vec<_> = mesh
                .vertices
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|q| q[0].color == egui::Color32::WHITE)
                .map(|q| Rect::from_min_max(q[0].pos, q[3].pos))
                .collect();
            (faces.len() == 4 && faces[0].union(faces[1]).contains(grip)).then_some(faces)
        })
        .expect("two halves on each of the two keys");
    assert_eq!(faces[0].right(), faces[1].left());
    let first = faces[0].union(faces[1]);
    assert_eq!(first.size(), vec2(15., 15.));
    assert!(first.center().distance(grip) < 0.75);
}

#[test]
fn new_bar_expands_and_a_removed_bar_has_no_hit_box() {
    let (mut h, mut tl) = shared();
    let comp = h.comp.clone();
    remote(
        &mut h,
        "layer.create",
        json!({"comp":comp,"kind":"solid","name":"New"}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let (layer, bar) = tl
        .last_bars
        .iter()
        .find(|(l, _)| l != &h.layer)
        .unwrap()
        .clone();
    assert!(!h.painted_fills.iter().any(|(r, _)| *r == bar));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let short = |h: &H| {
        h.painted_fills.iter().any(|(r, _)| {
            r.width() == bar.width()
                && r.height() > 1.
                && r.height() < bar.height()
                && r.center().y == bar.center().y
        })
    };
    assert!(short(&h));
    h.time += 0.31;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    remote(&mut h, "layer.delete", json!({"layers":[layer]}));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(short(&h));
    assert!(tl.last_bars.iter().all(|(l, _)| l != &layer));
    let grip = tl.motion_anchor(&layer, None, bar.center()).unwrap();
    assert!(
        h.painted_fills
            .iter()
            .any(|(r, _)| r.center_top().distance(grip) < 0.01)
    );
    for _ in 0..10 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    assert!(tl.motion_anchor(&layer, None, bar.center()).is_none());
}

#[test]
fn typing_holds_the_bar_until_release() {
    let (mut h, mut tl) = shared();
    let before = tl.last_bars[0].1;
    let layer = h.layer.clone();
    tl.rename = Some((layer.clone(), "draft".to_owned()));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer],"delta":SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.time += 0.4;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(h.painted_fills.iter().any(|(r, _)| *r == before));
    assert_ne!(tl.last_bars[0].1, before);
    tl.rename = None;
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.time += 0.2;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(h.painted_fills.iter().any(|(r, _)| *r == tl.last_bars[0].1));
}

#[test]
fn bulk_changes_across_the_viewport_fade_once() {
    let (mut h, _) = shared();
    let layers = vec![json!({"comp":h.comp,"kind":"solid"}); 200];
    h.run("layer.create_many", json!({"layers":layers}));
    let all = query::comp_layers(&h.stage, &h.comp);
    assert_eq!(all.len(), 201);
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.last_bars.len() < all.len());
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":all,"delta":SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let fade_count = |h: &H| {
        h.painted_fills
            .iter()
            .filter(|(r, c)| {
                r.height() > 300. && *c == bae_ui::theme::color::PANEL.gamma_multiply(0.5)
            })
            .count()
    };
    assert_eq!(fade_count(&h), 1);
    h.time += 0.31;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(fade_count(&h), 0);
}

#[test]
fn low_level_skips_remote_motion_even_when_animation_time_is_positive() {
    let (mut h, mut tl) = shared();
    assert!(tl.peer_motion.is_some());
    h.resources.insert(bae_gpu::level::Level::Low);
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer], "delta":SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.peer_motion.is_none());
    assert!(h.painted_fills.iter().any(|(r, _)| *r == tl.last_bars[0].1));
}

#[test]
fn zero_animation_time_shows_remote_changes_immediately() {
    let (mut h, mut tl) = shared();
    h.ctx.global_style_mut(|style| style.animation_time = 0.);
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer],"delta":SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(h.painted_fills.iter().any(|(r, _)| *r == tl.last_bars[0].1));
}

#[test]
fn numbered_keys_keep_their_own_centers_after_clipping_and_retargeting() {
    let (mut h, _) = shared();
    h.keys(ROT, &[(1., float(5.)), (4., float(9.))]);
    let mut tl = h.bars();
    tl.display.indices = true;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let at = bar_key(&tl, &h.key(ROT, 4.));
    let painted = |h: &H| {
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .find(|(s, r)| s == "2" && (r.center().y - at.y).abs() < 1.)
            .unwrap()
            .1
            .center()
            .x
    };
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer], "delta":-2*SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(tl.last_keys.len(), 1);
    let end = tl.last_keys[0].1.x;
    assert!(
        (painted(&h) - (at.x + 0.116 * (end - at.x))).abs() < 1.,
        "a clipped key displaced its neighbor"
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let mid = painted(&h);
    assert!(mid < at.x && mid > tl.last_keys[0].1.x);
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer], "delta":2*SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    // It continues briefly in the old direction while decelerating.
    assert!(painted(&h) < mid);
    h.time += 0.20;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!((painted(&h) - at.x).abs() < 1.);
    h.resources.get::<Collaborators>().unwrap().set(vec![]);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.peer_motion.is_none());
}

#[test]
fn local_agent_using_the_undo_author_does_not_capture_the_next_human_edit() {
    let (mut h, mut tl) = shared();
    h.resources.get::<Collaborators>().unwrap().set(vec![]);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.peer_motion.is_none());
    let layer = h.layer.clone();
    let before = tl.last_bars[0].1;
    let revision = h.stage.revision();
    let params = json!({"layers":[layer], "delta":SEC});
    h.run("layer.shift_time", params.clone());
    h.session().lock().agent_batch(revision, h.stage.revision());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = tl.last_bars[0].1;
    let grip = tl.motion_anchor(&layer, None, goal.center()).unwrap();
    assert!(before.center().x < grip.x && grip.x < goal.center().x);
    assert!(
        h.painted_fills
            .iter()
            .any(|(r, _)| r.center_top().distance(grip) < 0.01)
    );
    h.run("layer.shift_time", params);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let final_rect = tl.last_bars[0].1;
    assert!(
        tl.motion_anchor(&layer, None, final_rect.center())
            .is_none()
    );
    assert!(h.painted_fills.iter().any(|(r, _)| *r == final_rect));
    h.undo();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(h.painted_fills.iter().any(|(r, _)| *r == goal));
}

#[test]
fn continuous_edits_make_progress_without_restarting_or_repainting_forever() {
    let (mut h, mut tl) = shared();
    let layer = h.layer.clone();
    let mut previous = tl.last_bars[0].1.center().x;
    for _ in 0..6 {
        remote(
            &mut h,
            "layer.shift_time",
            json!({"layers":[layer],"delta":SEC/4}),
        );
        h.raw_frame(&mut tl, vec![]);
        let target = tl.last_bars[0].1.center();
        let grip = tl.motion_anchor(&layer, None, target).unwrap();
        assert!(grip.x > previous && grip.x < target.x);
        assert!(h.ctx.has_requested_repaint());
        previous = grip.x;
    }
    for _ in 0..24 {
        h.raw_frame(&mut tl, vec![]);
    }
    assert!(
        tl.motion_anchor(&layer, None, tl.last_bars[0].1.center())
            .is_none()
    );
    assert!(
        !h.ctx.has_requested_repaint(),
        "{:?}",
        h.ctx.repaint_causes()
    );
}

#[test]
fn a_local_agent_author_animates_without_a_user_alias() {
    let (mut h, mut tl) = shared();
    let layer = h.layer.clone();
    h.reg
        .execute(
            &mut h.stage,
            &AuthorId::new("agent:example").unwrap(),
            "layer.shift_time",
            json!({"layers":[layer],"delta":SEC}),
        )
        .unwrap();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = tl.last_bars[0].1.center();
    assert!(tl.motion_anchor(&layer, None, goal).unwrap().x < goal.x);
}

fn after_idle(local_agent: bool) {
    let (mut h, mut tl) = shared();
    if local_agent {
        h.resources.get::<Collaborators>().unwrap().set(vec![]);
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    let layer = h.layer.clone();
    let from = tl.last_bars[0].1.center();
    let params = json!({"layers":[layer], "delta":SEC});
    h.time += 2.;
    if local_agent {
        let before = h.stage.revision();
        let _ = h.stage.changes_since(before);
        h.run("layer.shift_time", params);
        h.session().lock().agent_batch(before, h.stage.revision());
    } else {
        remote(&mut h, "layer.shift_time", params);
    }
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = tl.last_bars[0].1.center();
    let fraction = |tl: &TimelinePanel| {
        let at = tl.motion_anchor(&layer, None, goal).unwrap_or(goal);
        (at.x - from.x) / (goal.x - from.x)
    };
    assert!(
        (0.05..0.2).contains(&fraction(&tl)),
        "idle start: {}",
        fraction(&tl)
    );
    for _ in 0..2 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    assert!(
        (0.45..0.60).contains(&fraction(&tl)),
        "50ms: {}",
        fraction(&tl)
    );
    h.time += 0.08 - 1. / 60.;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.motion_anchor(&layer, None, goal).is_none());
    assert!(h.painted_fills.iter().any(|(r, _)| *r == tl.last_bars[0].1));
}

#[test]
fn first_remote_edit_after_idle_uses_one_frame_then_honors_stalls() {
    after_idle(false);
}

#[test]
fn first_agent_edit_after_idle_uses_one_frame_then_honors_stalls() {
    after_idle(true);
}
