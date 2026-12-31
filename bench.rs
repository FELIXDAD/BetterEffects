
#[test]
fn time_matte_selection() {
    let mut h = H::new();
    for _ in 1..200 {
        h.run("layer.create", json!({"comp":h.comp, "kind":"solid"}));
    }
    let mut tl = h.bars();
    let layers = query::comp_layers(&h.stage, &h.comp);
    h.session().lock().selected_layers = layers.clone();
    show_modes(&mut h,&mut tl);
    let at = std::time::Instant::now();
    let r = h.action(&mut tl,Invocation::with_params(crate::actions::ids::TRACK_MATTE,json!({"matte":"alpha","source":"above"})));
    h.apply(&r);
    println!("200 layers above {:?}, {} commands", at.elapsed(), r.invocations.len());
    h.undo();
    h.session().lock().selected_layers = layers.clone();
    h.frame(&mut tl,Vec::new(),Modifiers::NONE);
    let (_,a,_) = modes_cell(&tl,&layers[1]);
    let b = modes_cell(&tl,&layers[0]).0.center();
    h.frame(&mut tl,vec![Event::PointerMoved(a)],Modifiers::NONE);
    h.frame(&mut tl,vec![button(a,true,Modifiers::NONE)],Modifiers::NONE);
    h.frame(&mut tl,vec![Event::PointerMoved(b)],Modifiers::NONE);
    let at = std::time::Instant::now();
    let r=h.frame(&mut tl,vec![button(b,false,Modifiers::NONE)],Modifiers::NONE);
    h.apply(&r);
    let dur=at.elapsed();
    let count=layers.iter().filter(|l| row_value(&h,l,"track_matte_layer")==Some(Value::PrimRef(layers[0].clone()))).count();
    println!("200 layers common release {:?}, {} commands, {} changed",dur,r.invocations.len(),count);
}
