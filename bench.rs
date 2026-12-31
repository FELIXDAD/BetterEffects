
#[test]
fn marker_timeline_frame_cost() {
    let mut h = H::new();
    for _ in 0..40 {
        let layer = h.layer("solid");
        for t in 1..=4 {
            h.run("marker.add", json!({"owner":layer,"time":2*t*SEC,"duration":SEC,"comment":"Cue"}));
        }
    }
    let mut tl=h.bars();
    let m=Modifiers::NONE;
    for _ in 0..10 { h.frame(&mut tl,vec![],m); }
    let mut times=vec![];
    for _ in 0..150 {
        let now=std::time::Instant::now();
        h.frame(&mut tl,vec![],m);
        times.push(now.elapsed().as_micros());
    }
    times.sort();
    println!("markers={} samples=150 p50={}us p95={}us",tl.last_markers.len(),times[75],times[142]);
}
