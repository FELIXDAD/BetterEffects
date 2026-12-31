
#[test]
fn timing_cell_frame_cost() {
    let mut h = H::new();
    h.width = 1800.;
    for _ in 1..50 { h.layer("solid"); }
    let mut tl = h.bars();
    let at = tl.last_panes[2].unwrap().center();
    h.click(&mut tl, at, Modifiers::NONE);
    for _ in 0..15 { h.frame(&mut tl, vec![], Modifiers::NONE); }
    let mut times = Vec::new();
    for _ in 0..200 {
        let start=std::time::Instant::now();
        h.frame(&mut tl, vec![], Modifiers::NONE);
        times.push(start.elapsed().as_micros());
    }
    times.sort();
    println!("timing cell 50 layers, {} visible, 200 samples, p50={} us p95={} us",tl.last_in_out.len(),times[100],times[190]);
}
