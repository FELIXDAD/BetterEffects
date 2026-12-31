
#[test]
fn reset_position_on_an_animated_layer_writes_only_the_current_key() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let before = Value::Vec3([18., 36., 0.]);
    h.keys(POS, &[(0., json!(before)), (2., json!(before))]);
    h.run("layer.shift_time", json!({"layers": [layer], "delta": SEC}));
    let mut tl = h.bars();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time(2 * SEC));
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let at = |h: &H, title: &str| h.painted_text.as_ref().unwrap().iter().rev()
        .find(|(t, _)| t == bae_ui::tr(title)).unwrap_or_else(|| panic!("missing {title}")).1.center();
    let p = at(&h, "Position");
    let right = |pressed| Event::PointerButton {
        pos:p, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE,
    };
    h.frame(&mut tl, vec![Event::PointerMoved(p), right(true)], Modifiers::NONE);
    h.frame(&mut tl, vec![right(false)], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let reset = at(&h, "Reset");
    let r = h.click(&mut tl, reset, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    let value = |t| query::sample_attr(&h.stage, &layer, POS, Time(t * SEC)).unwrap();
    assert_eq!(value(1), Value::Vec3([320.,180.,0.]));
    assert_eq!(value(0), before);
    assert_eq!(value(2), before);
    assert_eq!(h.spec(POS).keyframes.len(), 3);
    h.undo();
    assert_eq!(h.spec(POS).keyframes.len(), 2);
}
