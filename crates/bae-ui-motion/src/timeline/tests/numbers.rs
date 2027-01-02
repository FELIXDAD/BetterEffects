//! How values are written and dragged (AE 26.2.1).

use super::*;
use crate::actions::ids;

/// What the row of `attr` writes, from the left, and where. Its layer is selected.
fn row(h: &mut H, tl: &mut TimelinePanel, attr: &str) -> Vec<(String, Rect)> {
    let params = json!({"what": attr, "add": false});
    h.action(tl, Invocation::with_params(ids::REVEAL, params));
    h.painted_text = Some(Vec::new());
    for _ in 0..3 {
        h.frame(tl, vec![], Modifiers::NONE);
    }
    let all = h.painted_text.take().unwrap();
    let name = crate::common::attr_label(None, attr, false);
    let y = all.iter().find(|t| t.0 == name).unwrap().1.center().y;
    let left = all.iter().find(|t| t.0 == name).unwrap().1.right();
    let mut found = all;
    found.retain(|(_, r)| (r.center().y - y).abs() < 5.0 && r.left() > left && r.left() < 700.0);
    found.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    found
}

fn text(row: &[(String, Rect)]) -> String {
    row.iter().map(|t| t.0.as_str()).collect()
}

fn set(h: &mut H, attr: &str, value: Json) {
    let layer = h.layer.clone();
    h.run(
        "attr.set",
        json!({"path": layer, "attr": attr, "value": value}),
    );
}

#[test]
fn an_angle_has_one_sign() {
    let mut h = H::new();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    let mut tl = TimelinePanel::default();
    for (angle, shown) in [
        (0.0, "0x+0.0°"),
        (-30.0, "0x-30.0°"),
        (400.5, "1x+40.5°"),
        (-400.5, "-1x-40.5°"),
        (-360.0, "-1x+0.0°"),
    ] {
        set(&mut h, ROT, json!({"type": "float", "value": angle}));
        assert_eq!(text(&row(&mut h, &mut tl, ROT)), shown);
        h.action(
            &mut tl,
            Invocation::with_params(ids::REVEAL, json!({"what": ROT, "add": false})),
        );
    }
}

#[test]
fn a_comma_stands_between_two_numbers_without_gaps() {
    let mut h = H::new();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    let mut tl = TimelinePanel::default();
    let row = row(&mut h, &mut tl, POS);
    assert_eq!(text(&row), "320.0,180.0");
    let gaps: Vec<f32> = (row.windows(2))
        .map(|w| w[1].1.left() - w[0].1.right())
        .collect();
    assert!(gaps.iter().all(|g| (-0.5..=1.5).contains(g)), "{gaps:?}");
}

#[test]
fn a_point_dragged_is_one_ten_with_shift_and_a_tenth_with_command() {
    let mut h = H::new();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    let mut tl = TimelinePanel::default();
    let at = row(&mut h, &mut tl, POS)[0].1.center();
    let mut dragged = |mods: Modifiers| {
        let r = h.drag(&mut tl, at, at + vec2(10.0, 0.0), mods);
        h.apply(&r);
        let v = query::sample_attr(&h.stage, &h.layer, POS, Time::ZERO).unwrap();
        h.undo();
        h.frame(&mut tl, vec![], Modifiers::NONE);
        v
    };
    assert_eq!(dragged(Modifiers::NONE), Value::Vec3([330.0, 180.0, 0.0]));
    assert_eq!(dragged(Modifiers::SHIFT), Value::Vec3([420.0, 180.0, 0.0]));
    assert_eq!(
        dragged(Modifiers::COMMAND),
        Value::Vec3([321.0, 180.0, 0.0])
    );
}

/// Dragged through 0 both numbers of a Scale go on: they keep the proportion they had as the
/// drag began (0.2.7: the other one stayed at 0, and the layer was not to be seen).
#[test]
fn a_linked_scale_goes_through_zero_together() {
    const SCALE: &str = "transform:scale";
    let mut h = H::new();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    let of = |v: [f64; 3]| json!({"type": "vec3", "value": v});
    set(&mut h, SCALE, of([10.0, 20.0, 100.0]));
    let mut tl = TimelinePanel::default();
    let at = row(&mut h, &mut tl, SCALE)[0].1.center();
    h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(at, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    let shown = |h: &H| {
        let value = h.session().lock().scrub.as_ref().unwrap().value.clone();
        let Value::Vec3([x, y, _]) = value else {
            panic!("{value:?}")
        };
        assert!((y - 2.0 * x).abs() < 1e-9, "{x} {y}");
        x
    };
    // To 0, there for a moment, and on.
    for x in [8.0, 10.0, 10.0, 15.0] {
        let to = at - vec2(x, 0.0);
        h.frame(&mut tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let now = shown(&h);
        assert_eq!(now == 0.0, x == 10.0, "{x}: {now}");
    }
    let last = shown(&h);
    assert!(last < 0.0, "{last}");
    let to = at - vec2(15.0, 0.0);
    let r = h.frame(
        &mut tl,
        vec![button(to, false, Modifiers::NONE)],
        Modifiers::NONE,
    );
    h.apply(&r);
    let v = query::sample_attr(&h.stage, &h.layer, SCALE, Time::ZERO).unwrap();
    let Value::Vec3(v) = v else { panic!("{v:?}") };
    assert_eq!([v[0], v[1]], [last, 2.0 * last]);
}

/// Both numbers of a Scale go together from 0, too; under an expression it is the value under
/// it that is dragged, in proportion to what is shown, and through 0 as well.
#[test]
fn a_linked_scale_goes_together_from_zero_and_under_an_expression() {
    const SCALE: &str = "transform:scale";
    let scale = |own: [f64; 3], source: Option<&str>, by: f32| {
        let mut h = H::new();
        let layer = h.layer.clone();
        h.session().lock().selected_layers = vec![layer.clone()];
        set(&mut h, SCALE, json!({"type": "vec3", "value": own}));
        h.run(
            "attr.set_expression",
            json!({"path": layer, "attr": SCALE, "source": source}),
        );
        let mut tl = TimelinePanel::default();
        let at = row(&mut h, &mut tl, SCALE)[0].1.center();
        // (Slowly: every whole number on the way is there for a frame, 0 as well.)
        h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
        h.frame(
            &mut tl,
            vec![button(at, true, Modifiers::NONE)],
            Modifiers::NONE,
        );
        for step in 1..=by.abs() as i32 {
            let to = at + vec2(step as f32 * by.signum(), 0.0);
            h.frame(&mut tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
        }
        let to = at + vec2(by, 0.0);
        let r = h.frame(
            &mut tl,
            vec![button(to, false, Modifiers::NONE)],
            Modifiers::NONE,
        );
        h.apply(&r);
        let v = query::sample_attr(&h.stage, &h.layer, SCALE, Time::ZERO).unwrap();
        let Value::Vec3(v) = v else { panic!("{v:?}") };
        [v[0], v[1]].map(|v| (v * 1e6).round() / 1e6)
    };
    assert_eq!(scale([0.0, 0.0, 100.0], None, 12.0), [12.0, 12.0]);
    // Shown are 20 and 40; the first goes to -10.
    let doubled = Some("[value[0] * 2, value[1] * 2]");
    assert_eq!(scale([10.0, 20.0, 100.0], doubled, -30.0), [-5.0, -10.0]);
}

#[test]
fn scale_numbers_use_the_same_default_and_explicit_chain() {
    const SCALE: &str = "transform:scale";
    for properties in [false, true] {
        let scrub = |explicit: bool| {
            let mut h = H::new();
            h.session().lock().selected_layers = vec![h.layer.clone()];
            set(&mut h, SCALE, vec3(50., 100.));
            if explicit {
                h.run(
                    "attr.constrain",
                    json!({"paths":[h.layer],"attr":SCALE,"on":true}),
                );
            }
            let mut tl = TimelinePanel::default();
            let mut props = crate::PropertiesPanel::default();
            let (panel, at): (&mut dyn Panel, Pos2) = if properties {
                h.painted_text = Some(Vec::new());
                h.frame(&mut props, vec![], Modifiers::NONE);
                h.frame(&mut props, vec![], Modifiers::NONE);
                let text = h.painted_text.take().unwrap();
                let at = text
                    .iter()
                    .find(|(t, _)| t.trim_end_matches('%').parse::<f64>() == Ok(50.))
                    .unwrap()
                    .1
                    .center();
                (&mut props, at)
            } else {
                let at = row(&mut h, &mut tl, SCALE)[0].1.center();
                (&mut tl, at)
            };
            let r = h.drag(panel, at, at + vec2(15., 0.), Modifiers::NONE);
            h.apply(&r);
            let Value::Vec3([x, y, _]) =
                query::sample_attr(&h.stage, &h.layer, SCALE, Time::ZERO).unwrap()
            else {
                panic!()
            };
            assert!(x > 50.);
            assert_eq!(y, x * 2.);
            h.undo();
            assert_eq!(
                query::sample_attr(&h.stage, &h.layer, SCALE, Time::ZERO),
                Some(Value::Vec3([50., 100., 0.]))
            );
            [x, y]
        };
        assert_eq!(scrub(false), scrub(true));
    }
}

#[test]
fn dragging_degrees_past_a_turn_stops_with_the_pointer() {
    for (from, dx, degrees) in [
        (355., 20., "+15.0°"),
        (-355., -20., "-15.0°"),
        (380., -40., "+340.0°"),
    ] {
        let mut h = H::new();
        h.session().lock().selected_layers = vec![h.layer.clone()];
        set(&mut h, ROT, float(from));
        let mut tl = TimelinePanel::default();
        let at = row(&mut h, &mut tl, ROT)[1].1.center();
        let to = at + vec2(dx, 12.);
        let expected = Value::Float(from + f64::from(dx));
        let mods = Modifiers::NONE;
        h.frame(&mut tl, vec![Event::PointerMoved(at)], mods);
        h.frame(&mut tl, vec![button(at, true, mods)], mods);
        h.frame(&mut tl, vec![Event::PointerMoved(to)], mods);
        for _ in 0..3 {
            h.painted_text = Some(Vec::new());
            assert!(h.frame(&mut tl, vec![], mods).invocations.is_empty());
            assert_eq!(h.session().lock().scrub.as_ref().unwrap().value, expected);
            let shown = h.painted_text.take().unwrap();
            assert!(shown.iter().any(|(t, _)| t == degrees), "{shown:?}");
        }
        let r = h.frame(&mut tl, vec![button(to, false, mods)], mods);
        h.apply(&r);
        assert_eq!(
            query::sample_attr(&h.stage, &h.layer, ROT, Time::ZERO),
            Some(expected)
        );
        h.undo();
        assert_eq!(
            query::sample_attr(&h.stage, &h.layer, ROT, Time::ZERO),
            Some(Value::Float(from))
        );
    }
}

#[test]
fn the_properties_angle_crosses_a_turn_once() {
    let mut h = H::new();
    h.session().lock().selected_layers = vec![h.layer.clone()];
    set(&mut h, ROT, float(355.));
    let mut panel = crate::PropertiesPanel::default();
    h.painted_text = Some(Vec::new());
    h.frame(&mut panel, vec![], Modifiers::NONE);
    h.frame(&mut panel, vec![], Modifiers::NONE);
    let shown = h.painted_text.take().unwrap();
    let at = shown.iter().find(|(t, _)| t == "+355°").unwrap().1.center();
    let r = h.drag(&mut panel, at, at + vec2(30., 0.), Modifiers::NONE);
    h.apply(&r);
    assert_eq!(
        query::sample_attr(&h.stage, &h.layer, ROT, Time::ZERO),
        Some(Value::Float(385.))
    );
}

#[test]
fn angle_input_keeps_the_two_fields_separate_and_commits_the_sign_once() {
    // Measured with a 30 degree rotation in AE 26.2.1, including the x
    // typed inside a field. In the turns field "1x-45" evaluates to -44.
    for (part, first, rest, expected) in [
        (1, "-", "45", -45.),
        (1, "－", "４５．５", -45.5),
        (1, "＋", "４００", 400.),
        (1, "1x-45", "", -44.),
        (0, "-45", "", -16170.),
        (0, "400", "", 144030.),
        (0, "1x-45", "", -15810.),
    ] {
        let mut h = H::new();
        h.session().lock().selected_layers = vec![h.layer.clone()];
        set(&mut h, ROT, float(30.));
        let mut tl = TimelinePanel::default();
        let at = row(&mut h, &mut tl, ROT)[part].1.center();
        h.click(&mut tl, at, Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let input = if rest.is_empty() {
            Event::Text(first.into())
        } else {
            Event::Ime(egui::ImeEvent::Commit(first.into()))
        };
        h.frame(&mut tl, vec![input], Modifiers::NONE);
        if !rest.is_empty() {
            h.frame(&mut tl, vec![Event::Text(rest.into())], Modifiers::NONE);
        }
        let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
        h.apply(&r);
        assert_eq!(
            query::sample_attr(&h.stage, &h.layer, ROT, Time::ZERO),
            Some(Value::Float(expected)),
            "{part}: {first}{rest}"
        );
        h.undo();
        assert_eq!(
            query::sample_attr(&h.stage, &h.layer, ROT, Time::ZERO),
            Some(Value::Float(30.))
        );
    }
}
