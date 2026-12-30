fn main() {
    use std::time::Instant;
    let mut doc = example();
    let layers = &mut doc.prims[1].children[0].children[0].children;
    let mut layer = layers.remove(0);
    let source = "var p = value + [10, 0]; p + [time * 3, 0]";
    let mut rotation = AttrSpec::with_value(Value::Float(12.));
    rotation.expression = Some(bae_model::Expression::new("value + time * 5"));
    layer.spec.attrs.insert("ae:ADBE_Transform_Group:ADBE_Rotate_Z".into(), rotation);
    for i in 0..500 {
        layer.name = format!("Example{i}");
        layers.push(layer.clone());
    }
    let bytes = aep::encode(&doc,&CONTROLS).unwrap();
    let start=Instant::now();
    for _ in 0..5 {
        let back = aep::read_aep(std::hint::black_box(&bytes),"example.aep").unwrap();
        assert_eq!(back.prims.iter().find(|x|x.name=="comps").unwrap().children[0].children[0].children.len(),500);
    }
    println!("aep-2500 {}",start.elapsed().as_micros());
    let start=Instant::now();
    for _ in 0..20000 {
        assert!(bae_anim::expression_syntax_error(std::hint::black_box(source)).is_none());
    }
    println!("rewrite-20000 {}",start.elapsed().as_micros());
}
