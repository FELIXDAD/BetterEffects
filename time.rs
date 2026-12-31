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
