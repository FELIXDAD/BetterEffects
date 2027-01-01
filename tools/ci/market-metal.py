"""Measure warm input and presentation on a Metal device. This file is used only on the runner."""
from pathlib import Path
import sys
import os

assert os.getenv('GITHUB_ACTIONS') and sys.platform == 'darwin'
graph = Path("crates/bae-effects/tests/adjustment_edges.rs")
with graph.open('a') as f:
    f.write(r"""
#[test]
fn feedback_timing_4k_graph() {
    use bae_render::graph::{self, NoSources};
    use std::{hint::black_box, time::Instant};
    let size = [3840, 2160];
    let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), size[0], size[1]);
    let mut library = bae_render::EffectLibrary::default();
    bae_effects::register(&mut bae_model::EffectRegistry::new(), &mut library);
    let mut picture = solid("plate", [0.1, 0.2, 0.6, 1.], size, [0.; 2]);
    picture.effects.push(instance("ADBE Tile",vec![(4, Value::Float(400.)), (5, Value::Float(400.))]));
    let mut top = solid("turn", [1.; 4], size, [0.; 2]);
    top.adjustment = true;
    top.effects.push(instance("CC Scale Wipe", vec![(1, Value::Float(2.)),(2,Value::Vec2([36.,15.])),(3, Value::Float(130.))]));
    for (name,layers) in [
        ("16 layers",(0..16).map(|i|solid(&format!("p{i}"),[0.1,0.2,0.6,0.7],size,[0.;2])).collect::<Vec<_>>()),
        ("tile",vec![picture.clone()]),
        ("tile + adjustment",vec![top,picture]),
    ] {
        comp.layers=layers;
        let build=||{black_box(graph::build(black_box(&comp), &RenderRequest::full(), &mut NoSources, &library).unwrap());};
        for _ in 0..100 { build(); }
        let mut micros=Vec::new();
        for _ in 0..31 {
            let start=Instant::now();
            for _ in 0..200 {build();}
            micros.push(start.elapsed().as_secs_f64()*5000.0);
        }
        micros.sort_by(f64::total_cmp);
        eprintln!("4K plan {name} median {:.3} us p90 {:.3} us",micros[15],micros[27]);
    }
}
""")

if sys.argv[1]=='current':
    p = Path("crates/bae-ui-motion/src/tests/layer_panel.rs")
    src=p.read_text()
    pre,tail=src.split('fn paint_preview_at_4k_reaches_the_texture_before_release()',1)
    tail=tail.replace("let mut h = Harness::new();",'eprintln!("4K adapter {:?}",gpu.adapter_info()); let mut h = Harness::new();',1)
    mark='let mut events = Vec::new();\n        super::pointer(&mut events, pos2(740., 320.), Some(false));'
    assert mark in tail
    extra=r"""
        let frames=panel.gpu.as_ref().unwrap().live_frames();
        let mut timings=Vec::new();
        let mut intervals=Vec::new();
        let mut prior = frames;
        let mut last_time=Instant::now();
        let group=Instant::now();
        for i in 0..120 {
            let mut events=vec![];
            let x = 740.-3.*i as f32;
            super::pointer(&mut events,pos2(x, 320.+65.*(i as f32/10.).sin()),None);
            let start=Instant::now();
            let req=h.frame("layer",&mut panel,events);
            timings.push(start.elapsed().as_secs_f64()*1000.);
            let fresh=panel.gpu.as_ref().unwrap().live_frames();
            if fresh>prior {
                intervals.push(last_time.elapsed().as_secs_f64()*1000.);
                prior=fresh;
                last_time=Instant::now();
            }
            assert!(req.invocations.iter().all(|i|i.id!="paint.add_stroke"));
            std::thread::sleep(std::time::Duration::from_secs_f64((i+1) as f64/60.).saturating_sub(group.elapsed()));
        }
        let duration=group.elapsed().as_secs_f64();
        timings.sort_by(f64::total_cmp);
        intervals.sort_by(f64::total_cmp);
        let fresh=prior-frames;
        eprintln!("4K {tool:?} 120 moves in {duration:.3}s, input median {:.3} ms p95 {:.3} ms, textures {fresh}, {:.2}/s, interval median {:?} ms", timings[60],timings[113], fresh as f64/duration,intervals.get(intervals.len()/2));
        assert!(fresh>1);
"""
    p.write_text(pre+"fn feedback_timing_4k_held()"+tail.replace(mark,extra+mark,1))
