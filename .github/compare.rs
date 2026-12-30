use super::reference::{processor,render};
use std::fs;

#[test]
fn compare_stereo() {
    let dir = std::env::var("OUTPUT").unwrap();
    let data = fs::read(std::env::var("INPUT").unwrap()).unwrap();
    let input:Vec<[f32;2]>=data.as_chunks::<4>().0.iter().map(|&[a,b,c,d]| [i16::from_le_bytes([a,b]) as f32/32768.,i16::from_le_bytes([c,d]) as f32/32768.]).collect();
    let effects:Vec<(String, Vec<Vec<f64>>)>=serde_json::from_slice(&fs::read(std::env::var("VALUES").unwrap()).unwrap()).unwrap();
    let mut timings=String::new();
    for (i,(name,cases)) in effects.iter().enumerate(){
        if i!=1 && i!=6 {continue;}
        let mut bytes=Vec::new();
        for (j,p) in cases.iter().enumerate() {
            if dir.ends_with("/old") && j!=0 {continue;}
            let a=render(processor(name,p),&input,4096);
            if dir.ends_with("/new") {for n in [64,512]{
                let b=render(processor(name,p),&input,n);
                assert!(a==b,"block mismatch {i} {j} {n}");
            }
            }
            if j == [0,0,0,5,0,9,0,0,0][i]{
                let stack=processor(name,p);
                let start=std::time::Instant::now();
                let y=render(stack,&input[..48000],4096);
                std::hint::black_box(&y);
                let us=start.elapsed().as_secs_f64()*1e6;
                timings.push_str(&format!("{i} {j} {us}\n"));
                println!("SPEED {dir} {name} {j} {us}");
            }
            println!("BLOCKS {name} {j}");
            bytes.extend_from_slice(bytemuck::cast_slice::<[f32;2],u8>(&a));
        }
        if dir.ends_with("/new") {fs::write(format!("{dir}/{i}.bin"),bytes).unwrap();}
    }
    fs::write(format!("{dir}/time.txt"),timings).unwrap();
}
