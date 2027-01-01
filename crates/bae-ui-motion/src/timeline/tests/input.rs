//! Mouse input over the timeline (0.2.0): Alt + wheel zooms time around the
//! pointer, a middle-button drag pans, marquees select layers and keyframes
//! with AE's Shift (add) and Cmd/Ctrl (toggle).

use super::*;

#[test]
fn skin_navigator_and_values_follow_the_row_and_header() {
    use crate::timeline::Column;
    use bae_ui::theme;
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    let classic = H::new().bars().last_work_area.unwrap().top();
    let mut style = theme::skin_style();
    style.custom = true;
    style.parts.control_height = Some(25.);
    for pitch in [17., 25., 32.] {
        style.timeline.row_height = pitch;
        theme::with_skin_style(style, || {
            let mut h = H::new();
            h.ctx.all_styles_mut(|s| s.spacing.interact_size.y = 25.);
            h.painted_text = Some(Vec::new());
            h.keys(ROT, &[(1., float(10.)), (3., float(90.))]);
            let mut tl = h.bars();
            let center = tl.last_swept[0].2.center();
            let (cols, at) = tl.last_cols.as_ref().unwrap();
            let values = at.x + cols.x(Column::Switches)..at.x + cols.x(Column::Parent);
            for dx in [-13., 0., 13.] {
                let icon = h.painted_shapes.iter().find_map(|s| {
                    let egui::Shape::Mesh(mesh) = &s.shape else {
                        return None;
                    };
                    let rect = mesh.calc_bounds();
                    let delta = rect.center() - center;
                    (rect.height() == 15.
                        && (delta.x - dx).abs() <= 1.
                        && delta.y.abs() < pitch / 2.)
                        .then_some(rect)
                });
                let icon = icon.expect("navigator arrow or diamond");
                assert!(
                    (icon.center().y - center.y).abs() <= 1.,
                    "{pitch}: {icon:?} at {center:?}"
                );
            }
            let mut count = 0;
            for (_, rect) in h.painted_text.as_ref().unwrap() {
                let delta = (rect.center().y - center.y).abs();
                if values.contains(&rect.center().x) && delta < pitch / 2. {
                    count += 1;
                    assert!(delta <= 1., "{pitch}: {rect:?} at {center:?}");
                }
            }
            assert!(count > 0, "missing rotation value");
            h.click(&mut tl, center + vec2(13., 0.), Modifiers::NONE);
            assert_eq!(h.session().lock().time(&h.comp), Time(SEC));
            let work = tl.last_work_area.unwrap().top();
            assert_eq!(work, classic + 4.);
            let ruler = pos2(x_of(&tl, 3.01), work - 10.);
            h.click(&mut tl, ruler, Modifiers::NONE);
            assert_eq!(h.session().lock().time(&h.comp), Time(3 * SEC));
        });
    }
    assert_eq!(H::new().bars().last_work_area.unwrap().top(), classic);
}

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::NONE
    }
}

fn wheel(lines: f32, modifiers: Modifiers) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, lines),
        phase: egui::TouchPhase::Move,
        modifiers,
    }
}

fn middle(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_wheel_and_precise_zoom_in_timeline_and_graph() {
    for graph in [false, true] {
        let mut h = H::new();
        h.keys(ROT, &[(1., float(0.)), (4., float(300.))]);
        let mut tl = if graph { h.graph() } else { h.bars() };
        let span = |tl: &TimelinePanel| tl.last_axis.unwrap().span.0 as f64;
        let at = pos2(x_of(&tl, 5.), 240.);
        h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
        let full = span(&tl);
        for (event, mods) in crate::zoom_input::pan_then_zoom(alt()) {
            h.frame(&mut tl, vec![event], mods);
        }
        assert_eq!(span(&tl), full);
        let mut turn = |unit, amount, phase| {
            let before = span(&tl);
            h.frame(
                &mut tl,
                vec![Event::MouseWheel {
                    unit,
                    delta: vec2(0., amount),
                    phase,
                    modifiers: alt(),
                }],
                alt(),
            );
            h.frame(&mut tl, vec![], Modifiers::NONE);
            before / span(&tl)
        };
        for (unit, delta, phase, steps) in crate::zoom_input::gestures() {
            let factor = turn(unit, delta, phase);
            assert!(
                (factor - 1.25_f64.powf(f64::from(steps))).abs() < 0.0001,
                "graph={graph}, {delta}: {factor}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_wheel_command_changes_only_the_manual_graph_range() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(0.)), (4., float(300.))]);
    let mut tl = h.graph();
    tl.graph_editor().settings.auto_zoom = false;
    let va = vaxis(&mut tl, ROT);
    let at = pos2(x_of(&tl, 3.), (va.top + va.bottom) / 2.);
    h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
    let time = tl.last_axis.unwrap().span;
    for (unit, delta, phase, steps) in crate::zoom_input::gestures() {
        let before = vaxis(&mut tl, ROT).per_point();
        h.frame(
            &mut tl,
            vec![Event::MouseWheel {
                unit,
                delta: vec2(0., delta),
                phase,
                modifiers: Modifiers::COMMAND,
            }],
            Modifiers::COMMAND,
        );
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let changed = vaxis(&mut tl, ROT).per_point() / before;
        assert!(
            (changed - (1. - 0.12 * f64::from(steps))).abs() < 0.0001,
            "ratio: {changed} for {delta}"
        );
        assert_eq!(time, tl.last_axis.unwrap().span);
    }
}

#[test]
fn alt_wheel_zooms_time_around_the_pointer_and_a_middle_drag_pans() {
    let mut h = H::new();
    let mut tl = h.bars();
    let span = |tl: &TimelinePanel| tl.last_axis.unwrap().span;
    let full = span(&tl);
    let y = bar_rect(&tl, &h.layer.clone()).center().y;
    let at = pos2(x_of(&tl, 5.0), y);
    // A plain wheel turn does not zoom.
    h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
    h.frame(&mut tl, vec![wheel(2.0, Modifiers::NONE)], Modifiers::NONE);
    assert_eq!(span(&tl), full);
    // Alt + wheel up zooms in, keeping 5 s under the pointer.
    h.frame(&mut tl, vec![wheel(3.0, alt())], alt());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(span(&tl) < full, "{:?} !< {full:?}", span(&tl));
    assert!((x_of(&tl, 5.0) - at.x).abs() < 1.5, "anchor moved");
    // Down zooms back out.
    h.frame(&mut tl, vec![wheel(-30.0, alt())], alt());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(span(&tl), full);
    // Zoomed in, a middle drag to the right shows earlier time.
    h.frame(&mut tl, vec![wheel(6.0, alt())], alt());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let start = tl.last_axis.unwrap().start;
    let to = at + vec2(120.0, 0.0);
    h.frame(&mut tl, vec![middle(at, true)], Modifiers::NONE);
    h.frame(&mut tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
    h.frame(&mut tl, vec![middle(to, false)], Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(
        tl.last_axis.unwrap().start < start,
        "{:?} !< {start:?}",
        tl.last_axis.unwrap().start
    );
    // And up and down through many layers.
    let comp = h.comp.clone();
    for _ in 0..60 {
        h.run("layer.create", json!({"comp": comp, "kind": "solid"}));
    }
    for _ in 0..30 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    let before = tl.rows_offset;
    let from = pos2(at.x, 400.0);
    let up = from - vec2(0.0, 150.0);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(&mut tl, vec![middle(from, true)], Modifiers::NONE);
    h.frame(&mut tl, vec![Event::PointerMoved(up)], Modifiers::NONE);
    h.frame(&mut tl, vec![middle(up, false)], Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(
        (tl.rows_offset - before - 150.0).abs() < 2.0,
        "rows from {before} to {}",
        tl.rows_offset
    );
}

/// A middle-button drag from `a` to `b`: the commands every frame asked for.
fn middle_drag(h: &mut H, tl: &mut TimelinePanel, a: Pos2, b: Pos2) -> Vec<String> {
    let mut asked = Vec::new();
    let mut frame = |h: &mut H, tl: &mut TimelinePanel, e: Event| {
        let r = h.frame(tl, vec![e], Modifiers::NONE);
        asked.extend(r.invocations.iter().map(|i| i.id.clone()));
    };
    frame(h, tl, Event::PointerMoved(a));
    frame(h, tl, middle(a, true));
    for i in 1..=6 {
        frame(h, tl, Event::PointerMoved(a + (b - a) * (i as f32 / 6.0)));
    }
    frame(h, tl, middle(b, false));
    let r = h.frame(tl, Vec::new(), Modifiers::NONE);
    asked.extend(r.invocations.iter().map(|i| i.id.clone()));
    asked
}

/// A point 10 pt into the part of `r` the time graph shows.
fn visible_x(tl: &TimelinePanel, r: Rect) -> f32 {
    r.left().max(tl.last_axis.unwrap().left) + 10.0
}

/// A middle-button drag only pans (AE), wherever it starts: over a selected
/// layer's bar or its In edge, a keyframe, the work area or the ruler it
/// moves, trims and scrubs nothing. A primary drag on the bar still moves it.
#[test]
fn a_middle_drag_over_a_layer_bar_pans_and_moves_nothing() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let comp = h.comp.clone();
    let info = query::comp_info(&h.stage, &comp).unwrap();
    h.run(
        "layer.trim",
        json!({"layers": [layer], "in_point": 2 * SEC, "out_point": 6 * SEC}),
    );
    h.run(
        "comp.set_work_area",
        json!({"comp": comp, "start": Time(3 * SEC), "end": Time(7 * SEC)}),
    );
    h.keys(ROT, &[(3.0, float(10.0)), (5.0, float(90.0))]);
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let mut tl = h.bars();
    assert_eq!(h.session().lock().selected_layers, vec![layer.clone()]);
    // Leave room for all five pans. macOS counts one notch per wheel event.
    let over = pos2(x_of(&tl, 4.0), bar_rect(&tl, &layer).center().y);
    h.frame(&mut tl, vec![Event::PointerMoved(over)], Modifiers::NONE);
    h.frame(&mut tl, vec![wheel(1.0, alt()); 6], alt());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let timing = |h: &H| {
        let t = query::layer_timing(&h.stage, &layer);
        (t.start_time, t.in_point, t.out_point)
    };
    let work_area = |h: &H| {
        let wa = query::comp_info(&h.stage, &comp).unwrap().work_area;
        (wa.start, wa.end)
    };
    let before = (timing(&h), h.times(ROT), work_area(&h));
    let now = |h: &H| h.session().lock().time(&comp);
    let time_before = now(&h);
    let key = h.key(ROT, 3.0);
    // Where each drag starts, taken after the pans before it.
    type At = fn(&TimelinePanel, &PrimPath, &KeyRef) -> Pos2;
    let starts: [(&str, At); 5] = [
        ("bar", |tl, l, _| bar_rect(tl, l).center()),
        ("in edge", |tl, l, _| {
            let bar = bar_rect(tl, l);
            pos2(bar.left() + 1.0, bar.center().y)
        }),
        ("keyframe", |tl, _, k| bar_key(tl, k)),
        ("work area", |tl, _, _| {
            let wa = tl.last_work_area.unwrap();
            pos2(visible_x(tl, wa), wa.center().y)
        }),
        ("ruler", |tl, _, _| {
            let wa = tl.last_work_area.unwrap();
            pos2(visible_x(tl, wa), wa.top() - 10.0)
        }),
    ];
    for (what, at) in starts {
        let from = at(&tl, &layer, &key);
        let start = tl.last_axis.unwrap().start;
        let asked = middle_drag(&mut h, &mut tl, from, from + vec2(80.0, 0.0));
        assert!(asked.is_empty(), "{what}: {asked:?}");
        assert_eq!(
            (timing(&h), h.times(ROT), work_area(&h)),
            before,
            "{what} changed"
        );
        assert_eq!(now(&h), time_before, "{what}: the time moved");
        assert!(
            tl.last_axis.unwrap().start < start,
            "{what}: no pan ({:?} !< {start:?})",
            tl.last_axis.unwrap().start
        );
        assert!(tl.drag.is_none(), "{what}: a drag is left: {:?}", tl.drag);
    }
    // The primary button still moves the bar.
    let bar = bar_rect(&tl, &layer);
    let r = h.drag(
        &mut tl,
        bar.center(),
        bar.center() + vec2(40.0, 0.0),
        Modifiers::NONE,
    );
    assert_eq!(r.invocations[0].id, "layer.shift_time");
}

#[test]
fn a_full_layer_stack_reaches_the_footer_and_wheel_zoom_does_not_scroll_it() {
    let mut h = H::new();
    h.width = 2560.0;
    for _ in 0..85 {
        h.run("layer.create", json!({"comp": h.comp, "kind": "solid"}));
    }
    let mut tl = h.bars();
    let bottom = 800.0 - crate::timeline::FOOT_H;
    let fills_body = |tl: &TimelinePanel| {
        let last = tl.last_bars.last().expect("visible layer").1;
        assert!(
            last.bottom() >= bottom - 2.0,
            "last bar {last:?}, footer {bottom}"
        );
    };
    fills_body(&tl);
    for x in [150.0, 1800.0] {
        let at = pos2(x, 220.0);
        let before = tl.rows_offset;
        h.frame(
            &mut tl,
            vec![Event::PointerMoved(at), wheel(-2.0, Modifiers::NONE)],
            Modifiers::NONE,
        );
        let scrolled = tl.rows_offset;
        assert!(scrolled > before, "ordinary wheel over {at:?}");
        fills_body(&tl);
        let span = tl.last_axis.unwrap().span;
        h.frame(&mut tl, vec![wheel(2.0, alt())], alt());
        for _ in 0..24 {
            h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        }
        assert!(tl.last_axis.unwrap().span < span);
        assert_eq!(
            tl.rows_offset, scrolled,
            "zoom moved the rows after release"
        );
        h.frame(&mut tl, vec![wheel(2.0, alt())], alt());
        h.frame(&mut tl, vec![wheel(-1.0, Modifiers::NONE)], Modifiers::NONE);
        assert!(
            tl.rows_offset > scrolled,
            "the first ordinary notch after Alt"
        );
    }
    let before = tl.rows_offset;
    h.frame(
        &mut tl,
        vec![
            Event::PointerMoved(pos2(1800.0, 24.0)),
            wheel(-3.0, Modifiers::NONE),
        ],
        Modifiers::NONE,
    );
    assert!(
        tl.rows_offset > before,
        "wheel over the ruler should scroll the layer stack"
    );
    h.frame(
        &mut tl,
        vec![
            Event::PointerMoved(pos2(150.0, 220.0)),
            wheel(-100.0, Modifiers::NONE),
        ],
        Modifiers::NONE,
    );
    for _ in 0..36 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    fills_body(&tl);
    assert_eq!(tl.last_bars.last().unwrap().0, h.layer);
}

#[test]
fn marquees_select_layers_from_the_empty_outline_and_keys_in_the_graph() {
    let mut h = H::new();
    let comp = h.comp.clone();
    let first = h.layer.clone();
    let second = path(&h.run("layer.create", json!({"comp": comp, "kind": "solid"}))["path"]);
    let third = path(&h.run("layer.create", json!({"comp": comp, "kind": "solid"}))["path"]);
    let (t0, t1) = (1.0, 3.0);
    h.keys(POS, &[(t0, vec3(960.0, 540.0)), (t1, vec3(1500.0, 540.0))]);
    let mut tl = h.bars();
    h.session().lock().selected_layers.clear();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let y = |tl: &TimelinePanel, l: &PrimPath| bar_rect(tl, l).center().y;
    let bottom = [&first, &second, &third]
        .iter()
        .map(|l| bar_rect(&tl, l).bottom())
        .fold(0.0_f32, f32::max);
    // From the empty outline below the layers up to the middle one: the
    // bottom two layers (the newest is on top).
    let below = pos2(60.0, bottom + 60.0);
    let sel = |h: &H| {
        let mut s = h.session().lock().selected_layers.clone();
        s.sort();
        s
    };
    let sorted = |mut v: Vec<PrimPath>| {
        v.sort();
        v
    };
    let lowest = |tl: &TimelinePanel| {
        let mut rows = [&first, &second, &third].map(|l| (y(tl, l), (*l).clone()));
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows
    };
    let rows = lowest(&tl);
    let r = h.drag(&mut tl, below, pos2(60.0, rows[1].0), Modifiers::NONE);
    h.apply(&r);
    assert_eq!(sel(&h), sorted(vec![rows[1].1.clone(), rows[2].1.clone()]));
    // Cmd/Ctrl toggles: the bottom one goes, the rest stays.
    let r = h.drag(&mut tl, below, pos2(60.0, rows[2].0), cmd());
    h.apply(&r);
    assert_eq!(sel(&h), vec![rows[1].1.clone()]);
    // Shift adds: all three.
    let r = h.drag(
        &mut tl,
        below,
        pos2(60.0, rows[0].0),
        Modifiers {
            shift: true,
            ..Modifiers::NONE
        },
    );
    h.apply(&r);
    assert_eq!(
        sel(&h),
        sorted(vec![first.clone(), second.clone(), third.clone()])
    );
    // Keys in the time graph: replace; Shift and Cmd/Ctrl toggle.
    h.session().lock().selected_layers = vec![first.clone()];
    h.session()
        .lock()
        .reveal
        .insert(first.clone(), crate::session::Reveal::Animated);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let keys = [h.key(POS, t0), h.key(POS, t1)];
    let around = |tl: &TimelinePanel, k: &KeyRef| {
        let p = bar_key(tl, k);
        (p - vec2(10.0, 6.0), p + vec2(10.0, 6.0))
    };
    let keys_sel = |h: &H| h.session().lock().selected_keys.clone();
    let (a, b) = around(&tl, &keys[0]);
    let r = h.drag(&mut tl, a, b, Modifiers::NONE);
    h.apply(&r);
    assert_eq!(keys_sel(&h), vec![keys[0].clone()]);
    let (a, b) = around(&tl, &keys[1]);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    let r = h.drag(&mut tl, a, b, shift);
    h.apply(&r);
    assert_eq!(keys_sel(&h), vec![keys[0].clone(), keys[1].clone()]);
    let (a, b) = around(&tl, &keys[0]);
    let r = h.drag(&mut tl, a, b, cmd());
    h.apply(&r);
    assert_eq!(keys_sel(&h), vec![keys[1].clone()]);
    // AE: a Shift-marquee over selected keys deselects them.
    let (a, b) = around(&tl, &keys[1]);
    let r = h.drag(&mut tl, a, b, shift);
    h.apply(&r);
    assert!(keys_sel(&h).is_empty());
}

fn enable_test_actor() {
    let mut skin = bae_ui::skin::Skin::from_toml(
        "custom-1",
        "skin_version=2\n[[actor]]\nwho='agent:*'\nidle={file='actors/rest.png'}",
    )
    .unwrap();
    // A one-pixel RGBA fixture. The checker accepts only bounded static PNGs.
    skin.load_resources(|_, _| {
        Ok(vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 208, 49,
            119, 250, 15, 0, 2, 221, 1, 165, 99, 138, 194, 106, 0, 0, 0, 0, 73, 69, 78, 68, 174,
            66, 96, 130,
        ])
    })
    .unwrap();
    let mut prefs = bae_prefs::Preferences::default();
    prefs.set_custom_skin("custom-1", skin.to_json());
    prefs.set(bae_prefs::keys::MOTION_SKIN, "custom-1");
    bae_ui::settings::apply(&prefs);
    assert!(bae_ui::pointers::actors_active());
}

#[test]
fn low_tier_actor_glides_without_changing_the_collaborator_arrow() {
    use bae_ui::pointers::{Pointer, PointerAt, PointerKind, Trail};
    use std::time::{Duration, Instant};

    enable_test_actor();
    bae_ui::theme::set_skin_low_end(true);
    let agent = Pointer {
        id: "agent".into(),
        name: "Example".into(),
        kind: PointerKind::Agent,
        at: PointerAt::Control {
            panel: "timeline".into(),
            control: "Layer".into(),
        },
        color: egui::Color32::WHITE,
        doing: None,
    };
    let arrow = Pointer {
        id: "peer".into(),
        kind: PointerKind::Collaborator,
        ..agent.clone()
    };
    assert!(agent.has_actor() && !arrow.has_actor());
    let start = Instant::now();
    for still in [false, true] {
        let mut trail = Trail::default();
        let mut baseline = Trail::default();
        let mut samples = Vec::new();
        for frame in 0..=20 {
            let time = start + Duration::from_secs_f64(f64::from(frame) / 60.);
            let target = pos2(if frame == 0 { 0. } else { 100. }, 10.);
            let (shown, busy) = trail.update_with(
                time,
                &[(target, &agent), (target, &arrow)],
                1.5,
                still,
                |_, _| None,
            );
            let (ordinary, _) = baseline.update(time, &[(target, &arrow)]);
            assert_eq!(shown[1], ordinary[0]);
            let x = shown[0].pos.x;
            if frame > 0 && still {
                assert_eq!(x, target.x);
            } else if frame == 1 {
                assert!(
                    x > 0. && x < 100.,
                    "low-end background stopped actor motion"
                );
                assert!(busy);
            }
            samples.push(x);
        }
        assert_eq!(samples.last(), Some(&100.));
        if !still {
            assert!(samples.windows(2).filter(|pair| pair[0] != pair[1]).count() >= 8);
        }
    }
    bae_ui::theme::set_skin_low_end(false);
    bae_ui::settings::apply(&bae_prefs::Preferences::default());
}

/// Pointers on the rows ([`bae_ui::pointers`]): someone's in their Timeline
/// on a layer's row at a time, an agent's on the property it changes (at
/// the current time); this user's over a row goes out as that row and the
/// time under it.
#[test]
fn actors_point_at_bar_edges_and_visible_key_centers() {
    use bae_ui::pointers::{Pointer, PointerAt, PointerKind, Pointers};
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (6.0, float(90.0))]);
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time::from_seconds(2.));
    let pointers = Pointers::default();
    h.resources.insert(pointers.clone());
    enable_test_actor();
    pointers.set(
        "test",
        ["in_point", "out_point", ROT]
            .into_iter()
            .map(|attr| Pointer {
                id: attr.into(),
                name: "Example".into(),
                kind: PointerKind::Agent,
                color: egui::Color32::WHITE,
                at: PointerAt::Property {
                    path: h.layer.clone(),
                    attr: attr.into(),
                },
                doing: None,
            })
            .collect(),
    );
    let mut tl = h.bars();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    bae_ui::settings::apply(&bae_prefs::Preferences::default());
    let bar = bar_rect(&tl, &h.layer);
    let at = |name: &str| {
        tl.last_pointers
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, p)| *p)
    };
    assert_eq!(at("in_point"), Some(bar.left_top()));
    assert_eq!(at("out_point"), Some(bar.right_top()));
    assert_eq!(at(ROT), Some(bar_key(&tl, &h.key(ROT, 1.))));
}

#[test]
fn pointers_show_on_rows_at_their_time() {
    use bae_ui::pointers::{Pointer, PointerAt, PointerKind, Pointers};
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (6.0, float(90.0))]);
    let pointers = Pointers::default();
    h.resources.insert(pointers.clone());
    let layer = h.layer.clone();
    let comp = h.comp.clone();
    let info = query::comp_info(&h.stage, &comp).unwrap();
    h.session().lock().set_time(&info, Time::from_seconds(2.0));
    let pointer = |id: &str, at: PointerAt| Pointer {
        id: id.into(),
        name: id.into(),
        color: egui::Color32::from_rgb(0x40, 0x96, 0xf3),
        kind: PointerKind::Collaborator,
        at,
        doing: None,
    };
    pointers.set(
        "test",
        vec![
            pointer(
                "alex",
                PointerAt::Timeline {
                    comp: comp.clone(),
                    layer: Some(layer.clone()),
                    prop: None,
                    time: Time::from_seconds(4.0),
                },
            ),
            pointer(
                "agent",
                PointerAt::Property {
                    path: layer.clone(),
                    attr: ROT.into(),
                },
            ),
        ],
    );
    let mut tl = h.bars();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let drawn = |tl: &TimelinePanel, id: &str| {
        tl.last_pointers
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, p)| *p)
            .unwrap_or_else(|| panic!("{id} not drawn: {:?}", tl.last_pointers))
    };
    let bar = bar_rect(&tl, &layer);
    let alex = drawn(&tl, "alex");
    assert!((alex.x - x_of(&tl, 4.0)).abs() < 0.5, "{alex:?}");
    // On the row the bar is in (the bar sits inside it).
    assert!(
        bar.top() < alex.y && alex.y < bar.bottom(),
        "{alex:?} vs {bar:?}"
    );
    let rot_row = bar_key(&tl, &h.key(ROT, 1.0)).y;
    let agent = drawn(&tl, "agent");
    assert!((agent.x - x_of(&tl, 2.0)).abs() < 0.5, "{agent:?}");
    assert!(
        (agent.y - rot_row).abs() < 0.5,
        "{agent:?} vs row at {rot_row}"
    );

    // This user's pointer on the layer's row at 5 s.
    let over = pos2(x_of(&tl, 5.0), bar.center().y);
    h.frame(&mut tl, vec![Event::PointerMoved(over)], Modifiers::NONE);
    let Some(PointerAt::Timeline {
        comp: c,
        layer: Some(l),
        prop: None,
        time,
    }) = h.session().lock().my_pointer()
    else {
        panic!("{:?}", h.session().lock().my_pointer());
    };
    assert_eq!((c, l), (comp.clone(), layer.clone()));
    assert!((time.as_seconds() - 5.0).abs() < 0.05, "{time:?}");
    // On the rotation row: that property.
    let over = pos2(x_of(&tl, 5.0), rot_row);
    h.frame(&mut tl, vec![Event::PointerMoved(over)], Modifiers::NONE);
    assert!(matches!(
        h.session().lock().my_pointer(),
        Some(PointerAt::Timeline { prop: Some((p, a)), .. }) if p == layer && a == ROT
    ));
}

/// The indicator is drawn where the hand is in the same picture: a picture later it is
/// behind for as long as the hand moves.
#[test]
fn the_time_indicator_is_under_the_hand_that_drags_it() {
    use bae_ui::theme::color;
    let mut h = H::new();
    let mut tl = h.bars();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let y = tl.last_work_area.unwrap().top() - 10.0;
    let line_of = |tl: &TimelinePanel, frame: i64| {
        x_of(tl, info.frame_rate.frame_to_time(frame).as_seconds())
    };
    // The hand in the middle of a frame: at its edge it may be the one before.
    let at = |tl: &TimelinePanel, frame: i64| {
        pos2((line_of(tl, frame) + line_of(tl, frame + 1)) / 2.0, y)
    };
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let from = at(&tl, 30);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(&mut tl, vec![press(from, true)], Modifiers::NONE);
    h.painted_text = Some(Vec::new());
    for frame in [60, 90, 75] {
        let to = at(&tl, frame);
        h.frame(&mut tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
        let lines = h.painted_lines.iter();
        let drawn: Vec<f32> = lines
            .filter(|(_, c)| *c == color::PLAYHEAD)
            .map(|(r, _)| r.left())
            .collect();
        assert!(
            drawn.len() >= 2,
            "in the ruler and through the rows: {drawn:?}"
        );
        assert!(
            drawn.iter().all(|x| (x - line_of(&tl, frame)).abs() < 0.5),
            "the hand is at {}, in frame {frame}, the indicator at {drawn:?}",
            to.x
        );
    }
    let end = at(&tl, 75);
    h.frame(&mut tl, vec![press(end, false)], Modifiers::NONE);
    assert!(tl.drag.is_none());
}

/// Two of 101 layers dragged down past the last row in sight and up again: the rows go by at the
/// edges and not with the wheel (AE 26.2.1), rows of properties are no places of their own, and
/// the layers land where the line is.
#[test]
fn reorder_scrolls_at_the_edges_and_drops_at_the_visible_slot() {
    let mut h = H::new();
    for _ in 0..100 {
        h.run("layer.create", json!({"comp": h.comp, "kind": "solid"}));
    }
    let original = query::comp_layers(&h.stage, &h.comp);
    let mut tl = h.bars();
    for layer in &original[4..8] {
        h.session().lock().reveal.insert(
            layer.clone(),
            crate::session::Reveal::Attrs(vec![POS.into(), ROT.into()]),
        );
    }
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let from = pos2(182.0, bar_rect(&tl, &original[1]).center().y);
    let bottom = pos2(from.x, 800.0 - crate::timeline::FOOT_H - 2.0);
    let top = pos2(from.x, bar_rect(&tl, &original[0]).top() + 2.0);
    let middle = pos2(from.x, 400.0);
    let mods = Modifiers::NONE;
    h.session().lock().selected_layers = original[1..3].to_vec();
    h.frame(&mut tl, vec![Event::PointerMoved(from)], mods);
    h.frame(&mut tl, vec![button(from, true, mods)], mods);
    h.frame(&mut tl, vec![Event::PointerMoved(middle)], mods);
    assert!(matches!(
        tl.drag,
        Some(crate::timeline::Drag::Reorder { .. })
    ));
    h.frame(&mut tl, vec![wheel(-2.0, mods)], mods);
    h.frame(&mut tl, vec![], mods);
    assert_eq!(tl.rows_offset, 0.0, "the wheel");
    h.frame(&mut tl, vec![Event::PointerMoved(bottom)], mods);
    for _ in 0..26 {
        assert!(h.frame(&mut tl, vec![], mods).invocations.is_empty());
    }
    let down = tl.rows_offset;
    assert!(down > 150.0, "{down}");
    h.frame(&mut tl, vec![Event::PointerMoved(top)], mods);
    for _ in 0..6 {
        h.frame(&mut tl, vec![], mods);
    }
    assert!(tl.rows_offset < down);
    // (Two frames in the middle: the rows stand still.)
    for _ in 0..2 {
        h.frame(&mut tl, vec![Event::PointerMoved(middle)], mods);
    }
    let target = tl.last_bars[10].clone();
    let slot = original.iter().position(|l| l == &target.0).unwrap();
    let at = pos2(from.x, target.1.center().y - 3.0);
    h.frame(&mut tl, vec![Event::PointerMoved(at)], mods);
    let r = h.frame(&mut tl, vec![button(at, false, mods)], mods);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    let reordered = query::comp_layers(&h.stage, &h.comp);
    assert_eq!(reordered[slot - 2..slot], original[1..3]);
    assert_eq!(reordered[slot], target.0);
    h.undo();
    assert_eq!(query::comp_layers(&h.stage, &h.comp), original);
}

#[test]
fn timeline_scrollbar_drag_page_and_wheel_share_the_time_axis() {
    let mut h = H::new();
    let mut tl = h.bars();
    let m = Modifiers::NONE;
    let full = tl.last_axis.unwrap().span;
    assert!(
        !h.labels(&mut tl)
            .iter()
            .any(|label| label == "Scroll Timeline")
    );
    tl.zoom = 0.45;
    h.frame(&mut tl, vec![], m);
    let axis = tl.last_axis.unwrap();
    let big = tl.last_mountains[1];
    let left = big.right() + 8.0;
    let right = axis.left + axis.width - 8.0;
    let at = |x| pos2(x, big.center().y);
    let from = at(left + 3.0);
    h.drag(&mut tl, from, at(right + 30.0), m);
    let end = full - axis.span;
    assert_eq!(tl.last_axis.unwrap().start, end);
    assert!(
        h.labels(&mut tl)
            .iter()
            .any(|label| label == "Scroll Timeline")
    );
    h.click(&mut tl, from, m);
    assert_eq!(tl.last_axis.unwrap().start, end - axis.span);
    h.click(&mut tl, at(right - 5.0), m);
    assert_eq!(tl.last_axis.unwrap().start, end);
    let event = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(6.0, 0.0),
        phase: egui::TouchPhase::Move,
        modifiers: m,
    };
    h.frame(&mut tl, vec![event], m);
    assert!(tl.last_axis.unwrap().start < end);
    assert_eq!(tl.last_axis.unwrap().span, axis.span);
    assert_eq!(h.session().lock().time(&h.comp), Time::ZERO);
}

#[test]
fn timeline_scrollbar_graph_editor_uses_the_same_navigator_and_clamps_the_smallest_thumb() {
    let mut h = H::new();
    let mut tl = h.graph();
    let m = Modifiers::NONE;
    let full = tl.last_axis.unwrap().span;
    tl.zoom = 1.;
    h.frame(&mut tl, vec![], m);
    let nav = tl.last_navigator.unwrap();
    let big = tl.last_mountains[1];
    let from = pos2(big.right() + 12., big.center().y);
    let to = pos2(h.width + 10., from.y);
    h.drag(&mut tl, from, to, m);
    let axis = tl.last_axis.unwrap();
    assert_eq!(axis.start + axis.span, full);
    assert!(tl.last_navigator.unwrap().left() > nav.right());
    let shift = Modifiers { shift: true, ..m };
    let p = pos2(axis.left + 20., from.y - 100.);
    h.frame(
        &mut tl,
        vec![Event::PointerMoved(p), wheel(1., shift)],
        shift,
    );
    assert!(tl.last_axis.unwrap().start < axis.start);
    assert_eq!(tl.last_axis.unwrap().span, axis.span);
    tl.zoom = 0.;
    h.frame(&mut tl, vec![], m);
    assert_eq!(tl.last_axis.unwrap().start, Time::ZERO);
    assert!(tl.drag.is_none());
}

#[test]
fn disclosure_moves_paint_only_and_stops_when_scrolling() {
    let mut h = H::new();
    h.painted_text = Some(Vec::new());
    h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}));
    let mut tl = h.bars();
    let (path, bar) = tl.last_bars[1].clone();
    let hit = pos2(75., tl.last_bars[0].1.center().y);
    h.click(&mut tl, hit, Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = bar_rect(&tl, &path);
    assert!(goal.top() > bar.top());
    let displayed = |h: &H| {
        h.painted_fills.iter().any(|(r, _)| {
            r.width() == goal.width()
                && r.height() == goal.height()
                && r.top() > bar.top()
                && r.top() < goal.top()
        })
    };
    assert!(
        displayed(&h),
        "the first frame must move the paint, not the hit region"
    );
    h.frame(&mut tl, vec![wheel(-2., Modifiers::NONE)], Modifiers::NONE);
    assert!(!displayed(&h));
}

#[test]
fn reorder_tracks_only_the_other_rows_and_cancels_on_undo() {
    let mut h = H::new();
    for _ in 0..5 {
        h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}));
    }
    let mut tl = h.bars();
    h.painted_text = Some(Vec::new());
    let (dragged, bar) = tl.last_bars[1].clone();
    let other = tl.last_bars[2].clone();
    let mods = Modifiers::NONE;
    h.session().lock().selected_layers = vec![dragged.clone()];
    let from = pos2(182., bar.center().y);
    let to = pos2(from.x, tl.last_bars[4].1.center().y - 3.);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], mods);
    h.frame(&mut tl, vec![button(from, true, mods)], mods);
    h.frame(&mut tl, vec![Event::PointerMoved(to)], mods);
    let drop = h.frame(&mut tl, vec![button(to, false, mods)], mods);
    assert_eq!(drop.invocations.len(), 1);
    h.apply(&drop);
    h.frame(&mut tl, vec![], mods);
    let goal = bar_rect(&tl, &other.0);
    assert!(goal.top() < other.1.top());
    assert!(
        h.painted_fills
            .iter()
            .any(|(r, _)| *r == bar_rect(&tl, &dragged))
    );
    assert!(
        h.painted_fills
            .iter()
            .any(|(r, _)| r.width() == goal.width()
                && r.top() > goal.top()
                && r.top() < other.1.top()),
        "neighboring rows must make room"
    );
    h.undo();
    h.frame(&mut tl, vec![], mods);
    assert!(h.painted_fills.iter().any(|(r, _)| *r == other.1));
}

#[test]
fn skin_playhead_handle_and_both_line_segments_follow_scrubbing() {
    use bae_ui::{skin::Playhead, theme};
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    let mut style = theme::skin_style();
    style.timeline.playhead = Playhead::Triangle;
    style.timeline.line = 3.;
    theme::with_skin_style(style, || {
        let mut h = H::new();
        h.painted_text = Some(Vec::new());
        let mut tl = h.bars();
        let y = tl.last_work_area.unwrap().top() - 10.;
        let to = pos2(x_of(&tl, 3.01), y);
        h.click(&mut tl, to, Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let x = x_of(&tl, 3.);
        let color = theme::color::PLAYHEAD;
        assert!(h.painted_shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Path(path) if path.fill == color && path.points.len() == 3
                && path.points.iter().any(|p| (p.x - x).abs() < 0.5)
        )));
        let lines = h.painted_shapes.iter().filter(|s| {
            matches!(&s.shape,
                egui::Shape::LineSegment {points, stroke} if stroke.color == color
                    && stroke.width == 3. && points.iter().all(|p| (p.x - x).abs() < 0.5)
            )
        });
        assert_eq!(lines.count(), 2);
    });
}

#[test]
fn timeline_glide_cost() {
    use bae_ui::pointers::{Pointer, PointerAt, PointerKind, Pointers};
    use std::time::Instant;

    enable_test_actor();
    bae_ui::theme::set_skin_low_end(true);
    assert_eq!(bae_gpu::level::level(), bae_gpu::level::Level::Low);
    let mut h = H::new();
    h.tessellate = true;
    h.width = 1280.;
    let layer = h.layer.clone();
    let comp = h.comp.clone();
    let pointers = Pointers::default();
    h.resources.insert(pointers.clone());
    let mut tl = h.bars();
    let at = |t| {
        pointers.set(
            "agents",
            vec![Pointer {
                id: "agent".into(),
                name: "Example".into(),
                kind: PointerKind::Agent,
                at: PointerAt::Timeline {
                    comp: comp.clone(),
                    layer: Some(layer.clone()),
                    prop: None,
                    time: Time::from_seconds(t),
                },
                color: egui::Color32::WHITE,
                doing: None,
            }],
        )
    };
    at(1.);
    for _ in 0..24 {
        h.raw_frame(&mut tl, Vec::new());
    }
    assert_eq!(tl.last_pointers.len(), 1);
    let mut series = [Vec::new(), Vec::new()];
    for pass in 0..240 {
        for moving in [pass % 2, 1 - pass % 2] {
            h.ctx
                .global_style_mut(|s| s.animation_time = if moving == 1 { 0.15 } else { 0. });
            at(1.);
            for _ in 0..25 {
                h.raw_frame(&mut tl, Vec::new());
            }
            at(6.);
            let mut curve = [0_f32; 18];
            let start = Instant::now();
            for point in &mut curve {
                std::hint::black_box(h.raw_frame(&mut tl, Vec::new()));
                *point = tl.last_pointers[0].1.x;
            }
            series[moving].push(start.elapsed().as_secs_f64() * 1e6 / (curve.len() as f64));
            if pass == 0 {
                eprintln!("TRACE moving={moving} xs={curve:?}");
                assert_eq!(curve[0] != curve[17], moving == 1);
            }
        }
    }
    let median = |v: &mut [f64]| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut diffs = series[0]
        .iter()
        .zip(&series[1])
        .map(|(a, b)| b - a)
        .collect::<Vec<_>>();
    let off = median(&mut series[0]);
    let on = median(&mut series[1]);
    let paired = median(&mut diffs);
    eprintln!(
        "METRIC low static_us={off:.4} glide_us={on:.4} paired_delta_us={paired:.4} pct={:.2}",
        paired * 100. / off
    );
}
