
#[test]
#[ignore = "CI-only CPU timing"]
fn measure_timeline_steady_frames() {
    let mut h = H::new();
    let comp=h.comp.clone();
    let inner=path(&h.run("comp.create", json!({"width":64,"height":64,"fps":30}))["path"]);
    h.session().lock().open_comp(&comp);
    for _ in 0..6 {
        h.layer=path(&h.run("layer.create", json!({"comp":comp,"kind":"pre_comp","source":inner}))["path"]);
        h.run("marker.add",json!({"owner":h.layer,"time":SEC,"comment":"Cut"}));
    }
    let mut tl=h.bars();
    h.tessellate=true;
    for _ in 0..20 { h.frame(&mut tl, vec![], Modifiers::NONE); }
    let mut samples=Vec::new();
    for _ in 0..25 {
        let start=std::time::Instant::now();
        for _ in 0..16 { h.frame(&mut tl, vec![], Modifiers::NONE); }
        samples.push(start.elapsed().as_nanos()/16);
    }
    samples.sort_unstable();
    println!("timeline steady frame ns median={} p95={} {:?}",samples[12],samples[23],samples);
}
