mod common;
use bae_media::{FrameRate, FrameCache, FrameRequest, MediaFormats, MediaGpu, MediaLibrary, OpenOptions, timing};
use std::sync::Arc;
use std::time::Instant;
use std::hash::{Hasher,DefaultHasher};

#[test]
fn same_movie() {
    let path=std::env::current_dir().unwrap().join(std::env::var("MOVIE").unwrap());
    let gpu=common::gpu().map(|g|Arc::new(MediaGpu::new(g)));
    eprintln!("USE_GPU {}",gpu.is_some());
    if cfg!(windows){assert!(gpu.is_some());}
    let rate=FrameRate::FPS_30;
    let open=OpenOptions::default();
    for mode in ["slice","echo","pixel","force","pair","retime"] {
        let cache=Arc::new(FrameCache::new(768<<20));
        let lib=Arc::new(MediaLibrary::new(MediaFormats::builtin(),cache.clone()));
        let mut cpu=if gpu.is_none(){Some(MediaFormats::builtin().open(&path,&open).unwrap())}else{None};
        let mut manual=std::collections::VecDeque::new();
        if gpu.is_some(){lib.info(&path,&open).unwrap();}
        let mut seen=std::collections::BTreeSet::new();
        let first=timing::totals();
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
            let mut frames=vec![];
            if let Some(ref gpu)=gpu {
                let jobs=ask.iter().map(|&k|(path.clone(),open,FrameRequest::new(k),rate.frame_to_time(k)));
                lib.prepare_frame(gpu,jobs,None);
                for k in ask {
                    let pix=lib.frame_at_ahead(&path,&open,&FrameRequest::new(k),rate.frame_to_time(k),gpu).unwrap();
                    if seen.insert(k) {frames.push((k,pix));}
                }
            }else{
                let sorted=std::env::var("ORDER").unwrap()=="fixed";
                let jobs=if sorted{&given}else{&ask};
                for &k in jobs {
                    if manual.iter().any(|(idx,_)|*idx==k){continue;}
                    let pix=cpu.as_mut().unwrap().decode_cpu(&FrameRequest::new(k)).unwrap();
                    made+=1;
                    manual.push_back((k,pix));
                    if manual.len()>12{manual.pop_front();}
                }
            }
            let wall=t.elapsed().as_secs_f64()*1000.;
            let delta=timing::totals().since(&start);
            let held=cache.stats();
            let count=if gpu.is_none(){made}else{delta.stages[0].count};
            let (n,used,budget,sessions)=if gpu.is_none(){
                (manual.len(),manual.iter().map(|(_,pix)|pix.data.len() as u64).sum::<u64>(),0,1)
            }else{(held.frames,held.bytes,held.budget,lib.decoder_count(&path,&open))};
            eprintln!("MEASURE {mode} {i} {} {count} {} {} {} {:.3} {:.3} {} {} {} {}",given.len(),delta.seeks,delta.passed,delta.opened,delta.stages[0].total.as_secs_f64()*1e3,wall,n,used,sessions,budget);
            let check=|k,data:&[u8]|{
                let mut h=DefaultHasher::new();h.write(data);
                eprintln!("CHECK {mode} {k} {} {}",data.len(),h.finish());
            };
            if let Some(gpu)=&gpu{
                for (k,p) in frames {check(k,&gpu.read_back(&p).unwrap().data);}
            }else{
                for (k,px) in &manual {if seen.insert(*k){check(*k,&px.data);}}
            }
        }
        let all=timing::totals().since(&first);
        eprintln!("ALL {mode} {} {} {} {:.3} {}",all.stages[0].count,all.seeks,all.passed,all.stages[0].total.as_secs_f64()*1e3,seen.len());
    }
}
