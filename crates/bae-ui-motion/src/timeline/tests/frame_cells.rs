//! Actual meshes and labels painted under the ruler.

use super::*;
use egui::Color32;

fn grid(h: &mut H, tl: &mut TimelinePanel) -> Vec<(Rect, Color32)> {
    h.painted_meshes = Some(Vec::new());
    h.painted_text = Some(Vec::new());
    h.frame(tl, vec![], Modifiers::NONE);
    let mut meshes = h
        .painted_meshes
        .take()
        .unwrap()
        .into_iter()
        .filter(|(_, m)| m.calc_bounds().height() > 400.);
    let Some((_, mesh)) = meshes.next() else {
        return vec![];
    };
    assert!(meshes.next().is_none(), "one mesh for the visible span");
    mesh.vertices
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| (Rect::from_two_pos(v[0].pos, v[3].pos), v[0].color))
        .collect()
}

#[test]
fn the_current_frame_and_its_neighbors_use_comp_boundaries() {
    for fps in [23.976, 60.] {
        let mut h = H::new();
        h.width = 1700.;
        let rate = bae_model::FrameRate::from_fps(fps);
        let at = |n| rate.frame_to_time(n);
        h.run(
            "comp.set_settings",
            json!({"comp":h.comp,"fps":fps,"start_timecode":at(3)}),
        );
        h.run(
            "comp.set_work_area",
            json!({"comp":h.comp,"start":at(11),"end":at(66)}),
        );
        h.run(
            "layer.trim",
            json!({"layers":[h.layer],"in_point":at(28)+Time(at(1).0/2)}),
        );
        h.keys(ROT, &[(at(30).as_seconds(), float(5.))]);
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        h.session().lock().set_time(&info, at(30));
        let mut tl = h.bars();
        tl.zoom = 1.;
        tl.scroll = at(25) + Time(at(1).0 / 3);
        let cells = grid(&mut h, &mut tl);
        assert!((10..=13).contains(&cells.len()), "{cells:?}");
        let axis = tl.last_axis.unwrap();
        let cell = |i| {
            cells
                .iter()
                .find(|(r, _)| (r.left() - axis.x(at(i))).abs() < 0.1)
                .unwrap()
        };
        let (here, color) = cell(30);
        assert!((here.right() - axis.x(at(31))).abs() < 0.1);
        assert_eq!(*color, Color32::from_gray(77));
        assert_ne!(cell(31).1, cell(32).1);
        assert_eq!(cell(29).1, cell(31).1);
        assert!((bar_key(&tl, &h.key(ROT, at(30).as_seconds())).x - here.left()).abs() < 0.1);
        let frame = 33 % fps.round() as i64;
        let expected = format!("{frame:02}f");
        assert!(
            h.painted_text
                .as_ref()
                .unwrap()
                .iter()
                .any(|(s, r)| s == &expected && (r.center().x - here.left()).abs() < 1.)
        );
    }
}

#[test]
fn overview_has_no_cells_and_graph_has_only_rules() {
    let mut h = H::new();
    let mut tl = h.bars();
    assert!(grid(&mut h, &mut tl).is_empty());
    h.session().lock().graph_editor = true;
    tl.zoom = 1.;
    let rules = grid(&mut h, &mut tl);
    assert!(
        rules.len() >= 10 && rules.iter().all(|(r, _)| r.width() <= 1.1),
        "{rules:?}"
    );
}

#[test]
fn the_band_precedes_the_alternating_rows_and_single_frame_labels() {
    use crate::timeline::{PAD, TimeAxis};
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let rate = info.frame_rate;
    for (width, step) in [(9.81, 30), (10., 5), (25., 5), (49.47, 5), (49.53, 1)] {
        let axis = TimeAxis {
            left: 0.,
            width: width * 10. + PAD * 2.,
            start: Time::ZERO,
            span: rate.frame_to_time(10),
        };
        assert_eq!(axis.label_step(&info), step);
    }
    let mut tl = h.bars();
    let axis = tl.last_axis.unwrap();
    for width in [10., 25.] {
        tl.zoom = super::super::zoom_showing(
            &info,
            Time(((axis.width - 2. * PAD) as f64 / width * info.frame_duration().0 as f64) as i64),
        );
        let bands = grid(&mut h, &mut tl);
        assert_eq!(bands.len(), 1);
        assert!((bands[0].0.width() - width as f32).abs() < 0.1);
    }
}

#[test]
fn skin_ruler_spacing_and_compact_labels_track_the_same_clock() {
    use crate::timeline::{PAD, TimeAxis};
    use bae_ui::{skin::Ruler, theme};
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let axis = TimeAxis {
        left: 0.,
        width: 600. + PAD * 2.,
        start: Time::ZERO,
        span: info.frame_rate.frame_to_time(10),
    };
    assert_eq!(axis.label_step(&info), 1);
    let mut style = theme::skin_style();
    style.timeline.ruler = Ruler::Compact;
    style.timeline.label_spacing = 100.;
    theme::with_skin_style(style, || {
        assert_eq!(axis.label_step(&info), 5);
        assert_eq!(crate::timeline::header::empty_ticks(653.), (6, 4.));
        h.painted_text = Some(Vec::new());
        h.width = 1900.;
        let tl = h.bars();
        let x = x_of(&tl, 1.);
        assert!(
            h.painted_text
                .as_ref()
                .unwrap()
                .iter()
                .any(|(s, r)| s == "1s" && (r.center().x - x).abs() < 1.)
        );
    });
    assert_eq!(axis.label_step(&info), 1);
    assert_eq!(crate::timeline::header::empty_ticks(653.), (15, 6.));
}

#[test]
fn the_first_ruler_label_is_readable_away_from_the_playhead() {
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session()
        .lock()
        .set_time(&info, info.frame_rate.frame_to_time(4));
    let mut tl = h.bars();
    tl.zoom = 1.;
    grid(&mut h, &mut tl);
    let axis = tl.last_axis.unwrap();
    let labels = h.painted_text.as_ref().unwrap();
    let rect = |name| labels.iter().find(|(t, _)| t == name).unwrap().1;
    assert!(rect("00:00f").left() >= axis.left + 0.5);
    assert!((rect("01f").center().x - axis.x(info.frame_duration())).abs() < 1.);
}
