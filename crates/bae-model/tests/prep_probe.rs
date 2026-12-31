// Fixture from the format team, tmp/formats-join-owner-1, path_key.
use std::sync::Arc;
use bae_model::{BezierPath,Keyframe,Value};
fn path_key(seed: usize) -> Keyframe {
    let mut x = (seed as u64 + 1) * 33713;
    let mut noise = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        ((x as i32 as f32) / i32::MAX as f32) as f64
    };
    let mut p = BezierPath {
        closed: true,
        ..Default::default()
    };
    for i in 0..96 {
        let a = std::f64::consts::TAU * (i as f64) / 96.;
        let v = |f: f64| f as f32 as f64;
        p.vertices.push([
            v(960. + 400. * a.cos() + noise()),
            v(540. + 250. * a.sin() + noise()),
        ]);
        p.in_tangents.push([v(6. * noise()), v(6. * noise())]);
        p.out_tangents.push([v(6. * noise()), v(6. * noise())]);
    }
    Keyframe::linear(Value::Bezier(Arc::new(p)))
}
use loro::LoroDoc;
use loro_internal::loro::ExportFlushStep;
use std::time::{Instant,Duration};
fn measure(d:&LoroDoc, label:&str) {
    let v=d.oplog_vv();
    let t0=Instant::now();
    std::thread::scope(|s|{
        let worker=s.spawn(||{
            // PREFETCH
            let mut steps=0;
            let mut longest=Duration::ZERO;
            loop {
                let t=Instant::now();
                let result=d.inner().prepare_to_merge_step(1,256);
                let dt=t.elapsed();
                longest=longest.max(dt);
                steps+=1;
                if steps==1 || dt.as_millis()>50 {println!("STEP {label} {steps} {dt:?}");}
                if matches!(result, ExportFlushStep::Done) {break;}
                std::thread::sleep(Duration::from_micros(50));
            }
            println!("PREP {label} total={:?} longest={longest:?} steps={steps}",t0.elapsed());
        });
        let mut max=Duration::ZERO;
        let mut reads=0;
        while !worker.is_finished() {
            std::thread::sleep(Duration::from_micros(500));
            let t=Instant::now();
            let ver=d.oplog_vv();
            max=max.max(t.elapsed());
            assert_eq!(v,ver);
            reads+=1;
        }
        worker.join().unwrap();
        println!("READ {label} worst={max:?} n={reads}");
    });
}
#[test]
fn wait_after_compact() {
    let d=LoroDoc::new();
    let m=d.get_map("frames");
    for i in 0..2900 {
        m.insert(&format!("frame{i}"),serde_json::to_string(&path_key(i)).unwrap()).unwrap();
        if i%5==4 {d.commit();}
    }
    let (b,v)=bae_model::export_in_steps(&d).unwrap();
    println!("SNAP {}",b.len());
    measure(&d,"hot");
    let cold=LoroDoc::new();
    cold.import(&b).unwrap();
    assert_eq!(cold.oplog_vv(),v);
    measure(&cold,"cold");
    assert_eq!(d.get_deep_value(),cold.get_deep_value());
}
