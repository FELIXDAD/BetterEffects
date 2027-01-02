//! Columns.

use super::*;

#[test]
fn saved_pane_switches_survive_column_layout_upgrade() {
    use crate::timeline::Column::{Modes, Parent, Switches};
    let old = json!({"switches": false, "modes": true, "parent": false, "zoom": 0.75});
    let upgraded = TimelinePanel::from_state(Some(&old));
    let visibility = |tl: &TimelinePanel| [Switches, Modes, Parent].map(|c| tl.column_visible(c));
    assert_eq!(visibility(&upgraded), [false, true, false]);
    let saved = upgraded.save_state().unwrap();
    assert_eq!(saved["zoom"], 0.75);
    assert!(saved.get("switches").is_none());
    let mut mixed = json!({"switches": true, "modes": false, "parent": true, "zoom": 0.75});
    mixed["columns"] = saved["columns"].clone();
    let restored = TimelinePanel::from_state(Some(&mixed));
    assert_eq!(visibility(&restored), visibility(&upgraded));
    assert_eq!(restored.save_state(), Some(saved));
}

#[test]
fn resizing_the_outline_preserves_rename_focus_and_only_requests_visible_timings() {
    use crate::timeline::Column;
    let mut h = H::new();
    let layer = h.layer.clone();
    let name = query::display_name_of(&h.stage, &layer);
    let mut state = TimelinePanel::default().save_state().unwrap();
    state["columns"]["layer_names"] = json!(true);
    for column in [Column::Stretch, Column::RenderTime] {
        state["columns"]["shown"][column as usize] = json!(true);
    }
    let mut tl = TimelinePanel::from_state(Some(&state));
    h.painted_text = Some(Vec::new());
    h.session()
        .lock()
        .layer_times
        .insert(layer.clone(), std::time::Duration::from_micros(1250));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let painted = |h: &H, text: &str| {
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .any(|(s, _)| s == text)
    };
    assert!(painted(&h, &format!("[{name}]")));
    assert!(painted(&h, "100.0%"));
    assert!(painted(&h, &format!("1.25 {}", bae_ui::tr("ms"))));
    assert!(h.session().lock().timing_column_frame.is_some());

    tl.start_rename(layer.clone(), &name);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let focus = h.ctx.memory(|m| m.focused()).expect("rename field");
    h.width = 540.0;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(focus));
    assert!(h.session().lock().timing_column_frame.is_none());
    h.width = 1280.0;
    h.frame(&mut tl, vec![Event::Text("Title".into())], Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    h.apply(&r);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(painted(&h, "Title"));
    assert_eq!(query::display_name_of(&h.stage, &layer), "Title");
}

#[test]
fn column_menu_shows_the_actual_out_frame_and_header_drag_changes_layout() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.run(
        "layer.trim",
        json!({"layers":[layer],"out_point":Time::from_seconds(3.0)}),
    );
    let mut tl = h.bars();
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let locate = |h: &H, label: &str| {
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .rev()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("missing {label} in {:?}", h.painted_text))
            .1
            .center()
    };
    let header = locate(&h, bae_ui::tr("Source Name"));
    let right = |down| Event::PointerButton {
        pos: header,
        button: PointerButton::Secondary,
        pressed: down,
        modifiers: Modifiers::NONE,
    };
    h.frame(
        &mut tl,
        vec![Event::PointerMoved(header), right(true)],
        Modifiers::NONE,
    );
    h.frame(&mut tl, vec![right(false)], Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let menu = locate(&h, bae_ui::tr("Columns"));
    h.frame(&mut tl, vec![Event::PointerMoved(menu)], Modifiers::NONE);
    for _ in 0..22 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    let out = locate(&h, bae_ui::tr("Out"));
    h.click(&mut tl, out, Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(tl.column_visible(crate::timeline::Column::Out));
    let cell = locate(&h, "0:00:02:29");
    let prev = tl.last_axis.unwrap().left;
    let divider = pos2(prev - 2.0, header.y);
    h.drag(&mut tl, divider, divider + vec2(36.0, 0.0), Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!((tl.last_axis.unwrap().left - prev - 36.0).abs() < 1.0);
    assert!((locate(&h, "0:00:02:29").x - cell.x).abs() < 1.0);
    // Narrow just the outline, then move its scrollbar: the ruler and bars stay put.
    let boundary = tl.last_axis.unwrap().left;
    let split = pos2(boundary - 1.0, header.y);
    h.drag(&mut tl, split, split - vec2(190.0, 0.0), Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let axis = tl.last_axis.unwrap();
    assert!((axis.left - boundary + 190.0).abs() < 1.0);
    let bar = tl.last_bars.clone();
    let before = locate(&h, bae_ui::tr("Source Name")).x;
    let thumb = pos2(36.0, 796.0);
    h.drag(&mut tl, thumb, thumb + vec2(52.0, 0.0), Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(tl.last_axis.unwrap().left, axis.left);
    assert_eq!(tl.last_bars, bar);
    assert!(locate(&h, bae_ui::tr("Source Name")).x < before - 40.0);
    let saved = tl.save_state().unwrap();
    let restored = TimelinePanel::from_state(Some(&saved));
    assert_eq!(restored.save_state(), Some(saved));
}

/// #459: the bottom-left buttons show and hide the Layer Switches, Transfer
/// Controls, In/Out/Duration/Stretch and Render Time panes (AE).
#[test]
fn bottom_left_pane_buttons_toggle_their_columns() {
    use crate::timeline::Column::{Duration, In, Modes, Out, RenderTime, Stretch, Switches};
    let mut h = H::new();
    let mut tl = h.bars();
    let panes: [&[crate::timeline::Column]; 4] = [
        &[Switches],
        &[Modes],
        &[In, Out, Duration, Stretch],
        &[RenderTime],
    ];
    for (i, cols) in panes.into_iter().enumerate() {
        let before: Vec<bool> = cols.iter().map(|c| tl.column_visible(*c)).collect();
        let at = tl.last_panes[i].expect("pane button drawn").center();
        h.click(&mut tl, at, Modifiers::NONE);
        let after: Vec<bool> = cols.iter().map(|c| tl.column_visible(*c)).collect();
        let shown = !before.iter().any(|v| *v);
        assert!(
            after.iter().all(|v| *v == shown),
            "pane {i}: {before:?} -> {after:?}"
        );
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        let at = tl.last_panes[i].expect("pane button drawn").center();
        h.click(&mut tl, at, Modifiers::NONE);
        assert!(
            cols.iter().all(|c| tl.column_visible(*c) == !shown),
            "pane {i} toggles back"
        );
    }
}

/// AE: Alt-click the In or Out number moves the layer there; Cmd/Ctrl-click
/// stretches it so that point lands on the current time.
#[test]
fn alt_and_cmd_click_on_in_out_move_and_stretch_to_the_current_time() {
    let mut h = H::new();
    let mut tl = h.bars();
    let at = tl.last_panes[2].expect("In/Out pane button").center();
    h.click(&mut tl, at, Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let layer = h.layer.clone();
    let info = bae_motion::query::comp_info(&h.stage, &h.comp).unwrap();
    let frame = info.frame_duration();
    let timing = |h: &H| bae_motion::query::layer_timing(&h.stage, &layer);
    let before = timing(&h);
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let cells = |tl: &TimelinePanel| {
        let (_, i, o) = tl
            .last_in_out
            .iter()
            .find(|(p, ..)| *p == layer)
            .cloned()
            .unwrap();
        (i.center(), o.center())
    };
    let (in_cell, _) = cells(&tl);
    let r = h.click(&mut tl, in_cell, Modifiers::ALT);
    h.apply(&r);
    let moved = timing(&h);
    assert_eq!(moved.in_point, Time::from_seconds(1.0));
    assert_eq!(moved.stretch, before.stretch);

    h.session().lock().set_time(&info, Time::from_seconds(2.0));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let (_, out_cell) = cells(&tl);
    let r = h.click(&mut tl, out_cell, Modifiers::COMMAND);
    h.apply(&r);
    let stretched = timing(&h);
    assert_eq!(stretched.in_point, Time::from_seconds(1.0));
    assert_eq!(stretched.out_point, Time::from_seconds(2.0) + frame);
    assert_ne!(stretched.stretch, before.stretch);
}

/// AE: click the current time, type "+20" (frames on) or "300" (3:00), Enter.
#[test]
fn clicking_the_current_time_lets_you_type_a_time() {
    let mut h = H::new();
    let mut tl = h.bars();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let now = |h: &H| h.session().lock().time(&h.comp);
    let display = pos2(40.0, 12.0);
    for (typed, want) in [
        ("+20", info.frame_rate.frame_to_time(20)),
        ("300", Time::from_seconds(3.0)),
        ("-1", Time::from_seconds(3.0) - info.frame_duration()),
    ] {
        h.click(&mut tl, display, Modifiers::NONE);
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        assert!(
            h.ctx.memory(|m| m.focused()).is_some(),
            "the time is a field"
        );
        h.frame(&mut tl, vec![Event::Text(typed.into())], Modifiers::NONE);
        h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
        assert_eq!(now(&h), want, "{typed}");
    }
    // Esc leaves the time as it was.
    h.click(&mut tl, display, Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    h.frame(&mut tl, vec![Event::Text("0".into())], Modifiers::NONE);
    h.frame(&mut tl, vec![press(egui::Key::Escape)], Modifiers::NONE);
    assert_eq!(now(&h), Time::from_seconds(3.0) - info.frame_duration());
}

/// AE: the values keep their place, a name that is too long for the room before them is cut
/// off: also of groups in groups, and with the name column as narrow as it gets.
#[test]
fn names_never_reach_into_the_values() {
    let mut h = H::new();
    let comp = h.comp.clone();
    let shape = path(&h.run("layer.create", json!({"comp": comp, "kind": "shape"}))["path"]);
    let mut tl = TimelinePanel::default();
    let mut open = |id: String| tl.expanded.insert(id);
    open(shape.to_string());
    open(format!("{shape}#contents"));
    let mut target = shape;
    for item in ["group"; 8].into_iter().chain(["gradient_fill"]) {
        h.run("shape.add_item", json!({"targets": [target], "item": item}));
        let made = h.stage.children(&target.child("contents").unwrap());
        target = made[0].clone();
        open(crate::session::group_id(&target).unwrap());
    }
    h.width = 1600.0;
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let text = |h: &H, what: &str| {
        let all = h.painted_text.as_ref().unwrap().iter();
        let found = all.filter(|(s, _)| s == bae_ui::tr(what)).map(|(_, r)| *r);
        found.collect::<Vec<Rect>>()
    };
    // (The values of the fill, eight groups deep.)
    let end = text(&h, "Edit Gradient...")[0].left();
    let check = |h: &H, end: f32, when: &str| {
        let all = h.painted_text.as_ref().unwrap();
        let fill = text(h, "Edit Gradient...")[0].center().y;
        let footer = text(h, "Frame Render Time:")[0].top();
        let rows = (all.iter()).filter(|(_, r)| (fill - 200.0..footer).contains(&r.center().y));
        let names: Vec<_> = rows.filter(|(_, r)| r.left() < end - 4.0).collect();
        assert!(names.len() > 12, "{when}: {names:?}");
        for (name, r) in names {
            assert!(r.right() <= end, "{when}: {name:?} to {}, {end}", r.right());
        }
    };
    check(&h, end, "as wide as it comes");
    // As narrow as it gets: the divider after the name column.
    let header = text(&h, "Source Name")[0];
    let divider = pos2(end - 2.0, header.center().y);
    for x in [divider.x, divider.x - 1.0, divider.x + 1.0, divider.x + 2.0] {
        let from = pos2(x, divider.y);
        h.drag(&mut tl, from, from - vec2(300.0, 0.0), Modifiers::NONE);
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        let now = text(&h, "Edit Gradient...")[0].left();
        if now < end - 50.0 {
            return check(&h, now, "as narrow as it gets");
        }
    }
    panic!("the name column did not get narrower");
}

/// AE: a click on a layer's Duration or Stretch opens Time Stretch, one on its In or Out the
/// dialog for that time.
#[test]
fn a_click_on_a_layers_times_opens_their_dialogs() {
    use crate::timeline::Column;
    let mut h = H::new();
    let mut tl = h.bars();
    let at = tl.last_panes[2].expect("In/Out pane button").center();
    h.click(&mut tl, at, Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let layer = h.layer.clone();
    let row = tl.last_in_out.iter().find(|(p, ..)| *p == layer).unwrap();
    let (cell, cols) = (row.1, tl.last_cols.clone().unwrap().0);
    let to = |c: Column| cell.center() + vec2(cols.x(c) - cols.x(Column::In), 0.0);
    let dialogs = crate::dialogs::shared(&h.resources);
    for column in [Column::In, Column::Out, Column::Duration, Column::Stretch] {
        let r = h.click(&mut tl, to(column), Modifiers::NONE);
        assert!(r.invocations.is_empty());
        let open = format!("{:?}", dialogs.lock().open.take());
        let wanted = match column {
            Column::In => "GoToTime(GoToTime { of: In(",
            Column::Out => "GoToTime(GoToTime { of: Out(",
            _ => "TimeStretch(",
        };
        assert!(open.contains(wanted), "{column:?}: {open}");
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
}

/// Left of the line to the time graph a press in a layer's row does nothing, right of it a layer
/// that begins there is trimmed: the width of the columns is not in the way (AE 26.2.1).
#[test]
fn the_line_is_not_in_the_way_of_an_in_point() {
    let mut h = H::new();
    let mut tl = TimelinePanel {
        zoom: 0.5,
        ..Default::default()
    };
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let (axis, first) = (tl.last_axis.unwrap(), Time::from_seconds(4.0));
    let span = json!({"layers": [h.layer.clone()], "in_point": first});
    h.run("layer.trim", span);
    tl.scroll = first + Time((7.0 * axis.per_point()) as i64);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!((tl.last_bars[0].1.left() - axis.left).abs() < 0.1);
    let row = tl.last_bars[0].1.center().y;
    for (x, trims) in [(-3.0, false), (0.5, true), (3.0, true)] {
        let from = pos2(axis.left + x, row);
        let made = h.drag(&mut tl, from, from + vec2(60.0, 0.0), Modifiers::NONE);
        assert_eq!(tl.last_axis.unwrap().left, axis.left, "at {x}");
        assert_eq!(
            !made.invocations.is_empty(),
            trims,
            "at {x}: {:?}",
            made.invocations
        );
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
}

#[test]
fn mode_and_matte_share_the_divider_and_survive_reopening() {
    use crate::timeline::{Column, SW};
    let mut h = H::new();
    let layer = h.layer.clone();
    let mut tl = h.bars();
    h.painted_text = Some(Vec::new());
    show_modes(&mut h, &mut tl);
    let read = |tl: &TimelinePanel| {
        let (cols, at) = tl.last_cols.as_ref().unwrap();
        let start = at.x + cols.x(Column::Modes);
        let (t, _, toggle) = modes_cell(tl, &layer);
        let divider = t.center().x - 4.0 - SW / 2.0;
        (
            divider - start,
            toggle.x - divider,
            at.x + cols.right(Column::Modes),
            cols.width(Column::Name),
        )
    };
    let y = h
        .painted_text
        .as_ref()
        .unwrap()
        .iter()
        .find(|(s, _)| s == bae_ui::tr("Mode"))
        .unwrap()
        .1
        .center()
        .y;
    let (a, b, x, name) = read(&tl);
    let p = pos2(x, y);
    h.drag(&mut tl, p, p + vec2(60., 0.), Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let (c, d, ..) = read(&tl);
    assert!(
        (c - a - 30.).abs() < 1. && (d - b - 30.).abs() < 1.,
        "shared divider {a} {b} -> {c} {d}"
    );
    let state = tl.save_state().unwrap();
    let mut tl = TimelinePanel::from_state(Some(&state));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!((read(&tl).0, read(&tl).1), (c, d));
    h.width = tl.last_axis.unwrap().left + 230.;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(read(&tl).3, name);
    h.width = 560.;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let (g, k, _, narrow) = read(&tl);
    assert_eq!((g, k), (c, d));
    assert_eq!(narrow, 100.);
    h.width = 1280.;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(read(&tl).3, name);
}

#[test]
fn graph_type_and_filters_survive_reopening_switching_and_a_restart() {
    use crate::graph::GraphType;
    let mut h = H::new();
    let other = path(
        &h.run(
            "comp.create",
            json!({"width": 640, "height": 360, "fps": 30}),
        )["path"],
    );
    let mut tl = TimelinePanel::from_state(Some(&json!({"zoom": 0.75})));
    assert_eq!(tl.graph_editor().settings.graph_type, GraphType::Auto);
    for kind in [GraphType::Speed, GraphType::Value, GraphType::Auto] {
        let s = &mut tl.graph_editor().settings;
        s.graph_type = kind;
        s.show_selected = false;
        s.show_animated = true;
        s.show_set = false;
        for comp in [&other, &h.comp.clone()] {
            h.session().lock().graph_editor = false;
            h.frame(&mut tl, vec![], Modifiers::NONE);
            h.session().lock().open_comp(comp);
            h.session().lock().graph_editor = true;
            h.frame(&mut tl, vec![], Modifiers::NONE);
            assert_eq!(tl.graph_editor().settings.graph_type, kind);
        }
        let saved = tl.save_state().unwrap();
        tl = TimelinePanel::from_state(Some(&saved));
        let s = &tl.graph_editor().settings;
        assert_eq!(s.graph_type, kind);
        assert!(s.show_animated && !s.show_selected && !s.show_set);
    }
}

#[test]
fn time_cells_drag_like_the_layer_time_columns() {
    use crate::timeline::Column;
    let mut h = H::new();
    h.width = 1800.0;
    h.comp = path(
        &h.run(
            "comp.create",
            json!({"width":640,"height":360,"duration":20*SEC,"fps":25}),
        )["path"],
    );
    h.layer = h.layer("solid");
    h.session().lock().open_comp(&h.comp);
    h.run(
        "layer.trim",
        json!({"layers":[h.layer],"in_point":4*SEC,"out_point":12*SEC}),
    );
    let mut tl = h.bars();
    let at = tl.last_panes[2].unwrap().center();
    h.click(&mut tl, at, Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let cell = tl.last_in_out.iter().find(|r| r.0 == h.layer).unwrap().1;
    let cols = &tl.last_cols.clone().unwrap().0;
    let frame = query::comp_info(&h.stage, &h.comp)
        .unwrap()
        .frame_duration()
        .0;
    for (column, dx, mods, start, end, factor) in [
        (Column::Stretch, 20., Modifiers::NONE, 100, 340, 120.),
        (Column::Stretch, 10., Modifiers::SHIFT, 100, 320, 110.),
        (Column::Stretch, -20., Modifiers::NONE, 100, 260, 80.),
        (Column::In, 20., Modifiers::NONE, 120, 300, 100.),
        (Column::Out, 20., Modifiers::NONE, 100, 320, 100.),
        (Column::Duration, 20., Modifiers::NONE, 100, 321, 110.5),
        (Column::Duration, 10., Modifiers::SHIFT, 100, 311, 105.5),
        (Column::Duration, -20., Modifiers::NONE, 100, 281, 90.5),
        (Column::Duration, -20., Modifiers::SHIFT, 100, 281, 90.5),
        (Column::In, -20., Modifiers::NONE, 80, 300, 100.),
        (Column::Out, -20., Modifiers::NONE, 100, 280, 100.),
    ] {
        let a = cell.center() + vec2(cols.x(column) - cols.x(Column::In), 0.);
        let r = h.drag(&mut tl, a, a + vec2(dx, 0.), mods);
        assert!(crate::dialogs::shared(&h.resources).lock().open.is_none());
        assert_eq!(r.invocations.len(), 1, "{column:?} {dx}");
        h.apply(&r);
        let t = query::layer_timing(&h.stage, &h.layer);
        assert_eq!(
            (t.in_point.0, t.out_point.0),
            (start * frame, end * frame),
            "{column:?}"
        );
        assert!((t.stretch - factor).abs() < 0.0001);
        h.undo();
        assert_eq!(query::layer_timing(&h.stage, &h.layer).stretch, 100.);
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
}

#[test]
fn time_cells_preview_selected_layers_and_cancel_on_focus_loss() {
    use crate::timeline::Column;
    let mut h = H::new();
    h.width = 1800.;
    let other = h.layer("solid");
    let mut tl = h.bars();
    let m = Modifiers::NONE;
    let pane = tl.last_panes[2].unwrap().center();
    h.click(&mut tl, pane, m);
    h.session().lock().selected_layers = vec![h.layer.clone(), other.clone()];
    h.frame(&mut tl, vec![], m);
    let cell = tl.last_in_out.iter().find(|r| r.0 == h.layer).unwrap().1;
    let cols = &tl.last_cols.as_ref().unwrap().0;
    let a = cell.center() + vec2(cols.x(Column::Stretch) - cols.x(Column::In), 0.);
    let b = a + vec2(20., 0.);
    let edits = h.drag(&mut tl, a, b, m);
    assert_eq!(edits.invocations.len(), 2);
    bae_ui::testing::assert_one_undo_step(&edits.invocations);
    h.frame(&mut tl, vec![Event::PointerMoved(a)], m);
    h.frame(&mut tl, vec![button(a, true, m)], m);
    h.frame(&mut tl, vec![Event::PointerMoved(b)], m);
    h.frame(&mut tl, vec![], m);
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    for l in [&h.layer, &other] {
        assert_eq!(tl.cell_timing(&h.stage, &info, l).stretch, 120.);
        assert_eq!(query::layer_timing(&h.stage, l).stretch, 100.);
    }
    let lost = h.frame(&mut tl, vec![Event::WindowFocused(false)], m);
    assert!(lost.invocations.is_empty());
    assert!(tl.drag.is_none());
    let release = h.frame(&mut tl, vec![button(b, false, m)], m);
    assert!(release.invocations.is_empty());
}
