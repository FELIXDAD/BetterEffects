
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
    use std::io::{Read,Write};
    let now=|| std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split_whitespace().next().unwrap().parse::<u64>().unwrap();
    println!("PAIR_READY");
    std::io::stdout().flush().unwrap();
    for _ in 0..100 {
        std::io::stdin().read_exact(&mut [0u8;1]).unwrap();
        let cpu=now();
        let start=std::time::Instant::now();
        for _ in 0..24 { h.frame(&mut tl, vec![], Modifiers::NONE); }
        let wall=start.elapsed().as_nanos();
        println!("DURATION {} {}",wall/24,(now()-cpu)/24);
        std::io::stdout().flush().unwrap();
    }
}
