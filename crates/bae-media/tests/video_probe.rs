mod common;
use bae_media::{FrameRate,FrameCache,FrameRequest,MediaFormats,MediaGpu,MediaLibrary,OpenOptions,timing};
use std::sync::Arc;
use std::time::Instant;

#[test]
fn same_movie() {
    let path=std::env::current_dir().unwrap().join(std::env::var("MOVIE").unwrap());
    let gpu=common::gpu().map(|g|Arc::new(MediaGpu::new(g)));
    eprintln!("USE_GPU {}",gpu.is_some());
    let rate=FrameRate::FPS_30;
    let open=OpenOptions::default();
    let modes:Vec<&str>=if gpu.is_some(){vec!["slice","echo","pixel","force","pair","retime"]}else{vec!["slice","echo","pixel","force"]};
    for mode in modes {
        let cache=Arc::new(FrameCache::new(768<<20));
        let lib=Arc::new(MediaLibrary::new(MediaFormats::builtin(),cache.clone()));
        let mut cpu=if gpu.is_none(){Some(MediaFormats::builtin().open(&path,&open).unwrap())}else{None};
        let mut manual=std::collections::VecDeque::new();
        if gpu.is_some(){lib.info(&path,&open).unwrap();}
        for i in 414..426i64 {
            let ask:Vec<i64>=match mode {
                "slice"=>std::iter::once(i).chain((i-5..i+5).filter(|k|*k!=i)).collect(),
                "echo"=>(i-6..=i).rev().collect(),
                "pixel"=>vec![i,i+1,i-1],
                "force"=>vec![i;8],
                "pair"=>vec![i,i-1],
                _=>vec![i/2,i/2+1],
            };
            let mut given=ask.clone();given.sort_unstable();given.dedup();
            let start=timing::totals();
            let t=Instant::now();
            let mut made=0;
            let mut frame=None;
            if let Some(ref gpu)=gpu {
                let jobs=ask.iter().map(|&k|(path.clone(),open,FrameRequest::new(k),rate.frame_to_time(k)));
                lib.prepare_frame(gpu,jobs,None);
                for k in ask {
                    let pix=lib.frame_at_ahead(&path,&open,&FrameRequest::new(k),rate.frame_to_time(k),gpu).unwrap();
                    if frame.is_none(){frame=Some(pix);}
                }
            }else{
                for k in ask {
                    if manual.contains(&k){continue;}
                    let _=cpu.as_mut().unwrap().decode_cpu(&FrameRequest::new(k)).unwrap();
                    made+=1;
                    manual.push_back(k);
                    if manual.len()>12{manual.pop_front();}
                }
            }
            let wall=t.elapsed().as_secs_f64()*1000.;
            let delta=timing::totals().since(&start);
            let held=cache.stats();
            let count=if gpu.is_none(){made}else{delta.stages[0].count};
            let mut fingerprint=0u64;
            if let (Some(gpu),Some(p))=(&gpu,frame) {
                let px=gpu.read_back(&p).unwrap();
                for y in 0..32 {for x in 0..32 {
                    for v in px.pixel_f32(x*px.width/32,y*px.height/32){
                        fingerprint=fingerprint.wrapping_mul(65599).wrapping_add(v.to_bits() as u64);
                    }
                }}
            }
            eprintln!("MEASURE {mode} {i} {} {count} {} {} {} {:.3} {:.3} {} {} {} {fingerprint}",given.len(),delta.seeks,delta.passed,delta.opened,delta.stages[0].total.as_secs_f64()*1e3,wall,held.frames,held.bytes,lib.decoder_count(&path,&open));
        }
    }
}
