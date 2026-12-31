use loro::LoroDoc;
use loro_internal::loro::ExportFlushStep;
use std::time::{Instant,Duration};
fn measure(d:&LoroDoc, label:&str) {
    let v=d.oplog_vv();
    let t0=Instant::now();
    std::thread::scope(|s|{
        let worker=s.spawn(||{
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
    let mut x=17u32;
    for i in 0..8192 {
        let v:String=(0..4096).map(|_| {
            x^=x<<13; x^=x>>17; x^=x<<5; (32+(x%95) as u8) as char
        }).collect();
        m.insert(&format!("frame{i}"),v).unwrap();
        if i%16==15 {d.commit();}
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
