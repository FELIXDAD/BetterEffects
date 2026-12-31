
#[test]
fn reset_camera_and_spot_position_and_target_independently() {
    const POI: &str = "transform:point_of_interest";
    let mut h = H::new();
    let mut failures = vec![];
    for (kind, expected) in [
        ("camera", [320., 180., -1700.]),
        ("light", [346.666667, 153.333333, -222.222222]),
    ] {
        let l = path(&h.run("layer.create",json!({
            "comp":h.comp, "kind":kind,
            "position_3d":[93.,84.,-610.], "point_of_interest":[260.,170.,54.]
        }))["path"]);
        if kind=="camera" {
            h.run("attr.set_at",json!({"path":l, "attr":"camera:zoom", "time":SEC,
                "value":Value::Float(1700.),"auto_key":true}));
        }
        for (attr,other,want) in [(POS,POI,expected),(POI,POS,[320.,180.,0.])] {
            let at = Time(SEC);
            let get = |h:&H,a:&str| query::sample_attr(&h.stage,&l,a,at).unwrap();
            let original = get(&h,other);
            let mut r = PanelRequests::default();
            let id = PanelId::new("timeline");
            let mut cx = PanelContext::new(&id,"timeline",&h.stage,&h.author,&h.resources,&mut r);
            crate::timeline::menus::run_property_entry(&mut cx,&h.session(),&l,attr,at,at,"Reset");
            assert_eq!(r.invocations.len(),1);
            h.apply(&r);
            assert_eq!(get(&h,other),original);
            let Value::Vec3(actual)=get(&h,attr) else { panic!("expected 3D coordinates") };
            if actual.iter().zip(want).any(|(a,b)| (a-b).abs()>1e-6) {
                failures.push((kind,attr,actual,want));
            }
            h.undo();
        }
    }
    assert!(failures.is_empty(),"{failures:?}");
}
