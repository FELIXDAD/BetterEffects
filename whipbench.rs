
#[test]
fn whip_frame_timing(){
    let mut h=H::new();
    h.keys(ROT,&[(0.0,float(0.0)),(1.0,float(90.0))]);
    h.keys(POS,&[(0.0,json!({"type":"vec3","value":[10.0,10.0,0.0]}))]);
    let mut tl=h.bars();
    let a=tl.last_links.iter().find(|e|e.1==POS).unwrap().2;
    let b=tl.last_links.iter().find(|e|e.1==ROT).unwrap().2-vec2(180.,0.);
    let m=Modifiers::NONE;
    for dragging in [false,true] {
        h.frame(&mut tl,vec![Event::PointerMoved(a)],m);
        if dragging { h.frame(&mut tl,vec![button(a,true,m)],m); }
        h.frame(&mut tl,vec![Event::PointerMoved(b)],m);
        let mut times=Vec::new();
        for _ in 0..200 {
            let at=std::time::Instant::now();
            h.frame(&mut tl,vec![Event::PointerMoved(b)],m);
            times.push(at.elapsed());
        }
        times.sort();
        println!("Timeline drag={dragging} median={:?}",times[100]);
    }
}
