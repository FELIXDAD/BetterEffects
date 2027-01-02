//! The Timeline while no comp is open (AE 26.2.1, issue #3005).

use super::*;
use bae_ui::theme::color;

/// The line between the layers and the time graph.
fn divider(h: &H) -> Vec<Rect> {
    let dark = h.painted_fills.iter().filter(|(_, c)| *c == color::APP_BG);
    let dark = dark.filter(|(r, _)| r.width() < 2.0 && r.height() > 100.0);
    dark.map(|(r, _)| *r).collect()
}

/// From where to where the ground of the time graph is painted, below the ruler.
fn grounds(h: &H) -> Vec<(f32, f32)> {
    let fills = h.painted_fills.iter();
    let ground = fills.filter(|(r, c)| *c == color::TIMELINE_BG && r.top() >= 51.0);
    ground.map(|(r, _)| (r.left(), r.right())).collect()
}

/// Everything of the panel is there but numbers and layers.
#[test]
fn the_timeline_without_a_comp_has_its_titles_and_ruler() {
    let mut h = H::new();
    h.stage = Stage::new();
    let mut tl = TimelinePanel::default();
    h.painted_text = Some(Vec::new());
    for _ in 0..2 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    let texts: Vec<&str> = {
        let all = h.painted_text.as_ref().unwrap();
        all.iter().map(|(text, _)| text.as_str()).collect()
    };
    for title in ["#", "Source Name", "Parent & Link", "Frame Render Time:"] {
        assert!(texts.contains(&title), "{title}: {texts:?}");
    }
    let digits = texts
        .iter()
        .filter(|t| t.contains(|c: char| c.is_ascii_digit()));
    let digits: Vec<_> = digits.collect();
    assert_eq!(digits.len(), 1, "only the time a frame took: {digits:?}");
    // 16 ticks in equal steps, the first and the last below the navigator's ends.
    let lines = h.painted_lines.iter();
    let ticks: Vec<f32> = lines
        .filter(|(r, c)| *c == color::TEXT && r.height() == 6.0)
        .map(|(r, _)| r.left())
        .collect();
    assert_eq!(ticks.len(), 16, "{:?}", h.painted_lines);
    let step = (ticks[15] - ticks[0]) / 15.0;
    for (i, x) in ticks.iter().enumerate() {
        assert!((x - ticks[0] - step * i as f32).abs() < 0.01);
    }
    let [line] = divider(&h)[..] else {
        panic!("{:?}", h.painted_fills);
    };
    assert_eq!((line.top(), line.bottom()), (51.0, 781.0));
    assert!(line.left() < ticks[0] && ticks[0] - line.left() < 10.0);
    assert_eq!(grounds(&h), [(ticks[0], ticks[15])]);
    // There is nothing to zoom, and the buttons of the columns work.
    let zoom = pos2(line.left() + 60.0, 790.5);
    h.click(&mut tl, zoom, Modifiers::NONE);
    let shown = |tl: &TimelinePanel| tl.columns.visible(super::super::Column::Switches);
    let before = shown(&tl);
    let pane = tl.last_panes[0].unwrap().center();
    h.click(&mut tl, pane, Modifiers::NONE);
    assert_ne!(shown(&tl), before);
}

/// With one it goes down past the layers, too, right beside the time graph, and the ground of the time graph is as wide as
/// the comp lasts, under the rows and below them.
#[test]
fn a_line_parts_the_layers_from_the_time_graph() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let axis = tl.last_axis.unwrap();
    let [line] = divider(&h)[..] else {
        panic!("{:?}", h.painted_lines);
    };
    assert_eq!((line.top(), line.bottom()), (51.0, 781.0));
    assert_eq!((line.left(), line.right()), (axis.left - 1.0, axis.left));
    let comp = (axis.x(Time::ZERO), axis.x(Time::from_seconds(10.0)));
    assert!(comp.0 > axis.left && comp.1 < axis.left + axis.width);
    assert_eq!(grounds(&h), [comp; 2]);
}

/// Zoomed in at the comp's start 7 pt stay free before the first frame; scrolled on, the bars
/// begin right at the line, which is black over the row of a selected layer, too (AE 26.2.1).
#[test]
fn a_zoomed_time_graph_begins_at_the_line() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    h.painted_text = Some(Vec::new());
    tl.zoom = 0.5;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let axis = tl.last_axis.unwrap();
    assert_eq!(axis.x(Time::ZERO), axis.left + 7.0);
    assert_eq!(tl.last_bars[0].1.left(), axis.left + 7.0);
    tl.scroll = Time::from_seconds(4.0);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let axis = tl.last_axis.unwrap();
    let [line] = divider(&h)[..] else {
        panic!("{:?}", h.painted_fills);
    };
    let bar = tl.last_bars[0].1;
    assert!(bar.left() <= line.right() && line.right() == axis.left);
    let at = |fill| (h.painted_fills.iter()).rposition(|(r, c)| (*r, *c) == fill);
    let row = h.painted_fills.iter().rposition(|(r, c)| {
        *c == color::ROW_SELECTED && r.left() < line.left() && r.right() > line.right()
    });
    assert!(row.is_some() && at((line, color::APP_BG)) > row);
}

/// #3037: the time indicator dragged past an end of what is shown takes the time graph along,
/// the faster the farther, and stays in sight. It ends with the comp, or the hand.
#[test]
fn the_time_graph_follows_the_time_indicator() {
    let mut h = H::new();
    let mut tl = TimelinePanel {
        zoom: 0.7,
        scroll: Time::from_seconds(4.0),
        ..Default::default()
    };
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let axis = |tl: &TimelinePanel| tl.last_axis.unwrap();
    let now = |h: &H| h.session().lock().time(&h.comp);
    let (first, last) = (axis(&tl).left + 7.0, axis(&tl).left + axis(&tl).width - 7.0);
    let from = pos2((first + last) / 2.0, 20.0);
    let to = |x: f32| vec![Event::PointerMoved(pos2(x, 20.0))];
    h.frame(&mut tl, to(from.x), Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(from, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    // Up to the end nothing goes.
    let start = axis(&tl).start;
    for x in [from.x + 50.0, last - 1.0, last - 1.0] {
        h.frame(&mut tl, to(x), Modifiers::NONE);
    }
    assert_eq!(axis(&tl).start, start);
    // Points of the time graph that go by in twelve pictures (a fifth of a second).
    let pulled = |h: &mut H, tl: &mut TimelinePanel, x: f32| {
        h.frame(tl, to(x), Modifiers::NONE);
        let before = axis(tl);
        for _ in 0..12 {
            h.frame(tl, Vec::new(), Modifiers::NONE);
        }
        let (after, frame) = (axis(tl), Time::from_seconds(1.0 / 30.0));
        let end = if x > last {
            after.start + after.span
        } else {
            after.start
        };
        let shown = after.start..=after.start + after.span;
        assert!(shown.contains(&now(h)), "{:?}, not in {shown:?}", now(h));
        assert!((now(h) - end).0.abs() <= frame.0, "{:?}", now(h));
        (after.start - before.start).0 as f64 / before.per_point()
    };
    for (x, points) in [
        (last + 5.0, 280.0),
        (last + 17.0, 340.0),
        (first - 5.0, -280.0),
    ] {
        let went = pulled(&mut h, &mut tl, x);
        assert!((went - points).abs() < 12.0, "{x}: {went}, not {points}");
    }
    // At the comp's first frame it is over.
    for _ in 0..300 {
        h.frame(&mut tl, to(first - 17.0), Modifiers::NONE);
    }
    assert_eq!((axis(&tl).start, now(&h)), (Time::ZERO, Time::ZERO));
    let away = pos2(last + 17.0, 20.0);
    h.frame(
        &mut tl,
        vec![
            Event::PointerMoved(away),
            button(away, false, Modifiers::NONE),
        ],
        Modifiers::NONE,
    );
    let start = axis(&tl).start;
    for _ in 0..3 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    assert_eq!(axis(&tl).start, start, "let go");
}

/// The zoom slider's ring goes with the press and every point after it, caught anywhere on the
/// slider (AE 26.2.1: from 22 to 82 pt right of the time graph's left edge, 14 pt high).
#[test]
fn the_zoom_slider_answers_the_press() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let left = tl.last_axis.unwrap().left;
    let at = |x: f32, y: f32| pos2(left + x, 790.5 + y);
    let ring = |tl: &TimelinePanel| 28.0 + 45.0 * tl.zoom;
    let none = Modifiers::NONE;
    for (x, y) in [(32.0, -6.0), (24.0, 6.0), (50.0, 0.0), (81.0, 0.0)] {
        h.frame(&mut tl, vec![Event::PointerMoved(at(x, y))], none);
        h.frame(&mut tl, vec![button(at(x, y), true, none)], none);
        assert!(
            (ring(&tl) - x.clamp(28.0, 73.0)).abs() < 0.01,
            "pressed at {x}"
        );
        let next = (x + 2.0).clamp(28.0, 73.0);
        h.frame(&mut tl, vec![Event::PointerMoved(at(x + 2.0, y))], none);
        assert!((ring(&tl) - next).abs() < 0.01, "2 pt on from {x}");
        h.frame(&mut tl, vec![button(at(x + 2.0, y), false, none)], none);
    }
    for (x, y) in [(50.0, -9.0), (110.0, 0.0)] {
        let zoom = tl.zoom;
        h.click(&mut tl, at(x, y), none);
        assert_eq!(tl.zoom, zoom, "beside it, at {x} {y}");
    }
}

#[test]
fn feedback019_timeline_restores_scroll_zoom_and_outline_by_comp() {
    let a = PrimPath::new("/comps/A").unwrap();
    let b = PrimPath::new("/comps/B").unwrap();
    let session = SharedSession::default();
    let mut s = session.lock();
    let mut tl = TimelinePanel::default();
    s.open_comp(&a);
    tl.switch_tab(&s);
    tl.zoom = 0.6;
    tl.scroll = Time(SEC);
    tl.rows_offset = 100.0;
    tl.expanded.insert("/comps/A/layer".into());
    tl.remember_tab(&mut s);
    s.open_from(&a, &b);
    tl.switch_tab(&s);
    assert_eq!((tl.zoom, tl.scroll, tl.rows_offset), (0., Time::ZERO, 0.));
    assert!(tl.expanded.is_empty());
    tl.zoom = 0.2;
    tl.remember_tab(&mut s);
    s.open_comp(&a);
    tl.switch_tab(&s);
    assert_eq!(
        (tl.zoom, tl.scroll, tl.pan_rows),
        (0.6, Time(SEC), Some(100.))
    );
    assert!(tl.expanded.contains("/comps/A/layer"));
    drop(s);
    session.replace_project();
    let mut s = session.lock();
    s.open_comp(&a);
    tl.switch_tab(&s);
    assert!(tl.expanded.is_empty());
    assert_eq!(tl.zoom, 0.);
}

#[test]
fn feedback019_saved_outline_keeps_filtered_folds_and_only_its_own_selection() {
    let h = H::new();
    let session = h.session();
    let mut s = session.lock();
    let mut tl = TimelinePanel::default();
    tl.switch_tab(&s);
    let shown = crate::session::Reveal::Attrs(vec![POS.into()]);
    let group = format!("{}#transform", h.layer);
    s.reveal.insert(h.layer.clone(), shown.clone());
    s.selected_props.push((h.layer.clone(), POS.into()));
    s.graph_set.push((h.layer.clone(), POS.into()));
    s.graph_editor = true;
    s.selected_layers.push(h.layer.clone());
    s.selected_layers
        .push(PrimPath::new("/other/layer").unwrap());
    tl.expanded.insert(h.layer.to_string());
    tl.closed.insert(group.clone(), shown.clone());
    tl.folded.insert(h.layer.clone(), shown.clone());
    tl.scroll = Time(SEC);
    tl.rows_offset = 60.;
    tl.zoom = 0.25;
    tl.remember_tab(&mut s);
    let record = s.tab_state();
    drop(s);
    session.replace_project();
    let mut s = session.lock();
    s.open_comp(&h.comp);
    s.restore_tabs(&h.stage, &record);
    let mut tl = TimelinePanel::default();
    tl.switch_tab(&s);
    assert_eq!(
        (tl.zoom, tl.scroll, tl.pan_rows),
        (0.25, Time(SEC), Some(60.))
    );
    assert!(s.graph_editor && tl.is_folded(&h.layer, &s));
    assert_eq!(s.graph_set, s.selected_props);
    assert_eq!(s.graph_set, [(h.layer.clone(), POS.to_owned())]);
    assert!(tl.expanded.contains(h.layer.as_str()));
    assert_eq!(tl.closed.get(&group), Some(&shown));
    assert_eq!(s.selected_layers, [h.layer]);
}
