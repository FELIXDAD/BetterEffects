use super::*;
use bae_ui::presence::{Collaborator, Collaborators};

fn shared() -> (H, TimelinePanel) {
    let mut h = H::new();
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
    assert!(
        (painted(&h) - old.left()).abs() < 1.,
        "remote edit snapped to its end"
    );
    h.time += 0.07;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(painted(&h) > old.left() && painted(&h) < goal.left());
    h.time += 0.23;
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
    let halves = h
        .painted_shapes
        .iter()
        .filter(|s| {
            matches!(&s.shape, egui::Shape::Path(p)
        if p.points.first().is_some_and(|pt| pt.distance(at - vec2(0.,6.5))<0.1))
        })
        .count();
    assert_eq!(halves, 4);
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
    h.time += 0.08;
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
    h.time += 0.08;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(short(&h));
    assert!(tl.last_bars.iter().all(|(l, _)| l != &layer));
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
    assert!(
        (painted(&h) - at.x).abs() < 1.,
        "a clipped key displaced its neighbor"
    );
    h.time += 0.06;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let mid = painted(&h);
    assert!(mid < at.x && mid > tl.last_keys[0].1.x);
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer], "delta":2*SEC}),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!((painted(&h) - mid).abs() < 1.);
    h.time += 0.20;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!((painted(&h) - at.x).abs() < 1.);
    h.resources.get::<Collaborators>().unwrap().set(vec![]);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(tl.peer_motion.is_none());
}
#[test]
fn remote_skin_geometry_uses_the_same_centers_as_the_painters() {
    use bae_ui::{
        skin::{Bar, Key},
        theme,
    };
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    for (glyph, size, bar) in [
        (Key::Dot, 15., Bar::Outline),
        (Key::Diamond, 7., Bar::Bevel),
    ] {
        let mut style = theme::skin_style();
        style.timeline.key = glyph;
        style.timeline.key_size = size;
        style.timeline.row_height = 25.;
        style.timeline.bar_radius = 3.;
        style.timeline.bar = bar;
        theme::with_skin_style(style, || {
            let (mut h, _) = shared();
            h.keys(ROT, &[(2., float(10.)), (4., float(90.))]);
            let mut tl = h.bars();
            let start = bar_key(&tl, &h.key(ROT, 2.));
            let original = tl.last_bars[0].1;
            let layer = h.layer.clone();
            remote(
                &mut h,
                "layer.shift_time",
                json!({"layers":[layer], "delta":SEC}),
            );
            h.frame(&mut tl, vec![], Modifiers::NONE);
            let goal = tl.last_keys[0].1;
            assert!(goal.x > start.x + 10.);
            for step in 0..3 {
                let current = h
                    .painted_shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Circle(c)
                            if c.radius == size / 2. && (c.center.y - start.y).abs() < 0.1 =>
                        {
                            Some(c.center)
                        }
                        egui::Shape::Path(p)
                            if p.closed
                                && p.points.len() == 4
                                && (p.points[0].y - start.y + size / 2.).abs() < 0.1 =>
                        {
                            Some(p.points[0] + vec2(0., size / 2.))
                        }
                        _ => None,
                    })
                    .expect("missing custom key");
                let painted = h
                    .painted_shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.corner_radius.nw == 3
                                && r.rect.height() == original.height()
                                && r.rect.width() > 25.
                                && r.rect.top() == original.top() =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .expect("missing custom bar");
                assert!(
                    ((current.x - start.x) - (painted.left() - original.left())).abs() < 0.1,
                    "skin detached the key"
                );
                if step == 0 {
                    assert!((current.x - start.x).abs() < 0.1);
                }
                if step == 1 {
                    assert!(current.x > start.x && current.x < goal.x);
                }
                if step == 2 {
                    assert!((current.x - goal.x).abs() < 0.1);
                }
                h.time += 0.08;
                h.frame(&mut tl, vec![], Modifiers::NONE);
            }
        });
    }
}
