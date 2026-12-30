use std::{env,fs,io::{Read, Write}, time::{Duration,Instant}};
use flate2::{write::DeflateEncoder, read::DeflateDecoder};

#[path = "build_js.rs"]
mod build_js;

fn plain(text: &[u8]) -> Vec<u8> {
    let mut out=DeflateEncoder::new(Vec::new(),flate2::Compression::best());
    out.write_all(text).unwrap();
    out.finish().unwrap()
}

fn restore(blob:&[u8])->Vec<u8> {
    let mut out=Vec::new();
    DeflateDecoder::new(blob).read_to_end(&mut out).unwrap();
    out
}

fn main() {
    let dir = env::var("PROBE_OUT").unwrap();
    let mut total=String::new();
    let mut groups=Vec::new();
    for row in include_str!("groups").lines() {
        let mut fields=row.split('\t');
        let name=fields.next().unwrap();
        let sources:Vec<_>=fields.map(|p|fs::read_to_string(p).unwrap()).collect();
        let before=plain(sources.join("\n").as_bytes());
        let text=sources.iter().map(|s|build_js::compact(s)).collect::<Vec<_>>().join("\n");
        let start=Instant::now();
        let blob=plain(text.as_bytes());
        let elapsed=start.elapsed();
        assert_eq!(restore(&blob), text.as_bytes());
        total+=&format!("{name} source={} compact={} us={}\n",before.len(),blob.len(),elapsed.as_micros());
        groups.push((name,text,blob));
    }
    fs::write(format!("{dir}/flate.txt"),total).unwrap();
    #[cfg(feature="dense")]
    for count in [10, 5, 2] {
        let mut report=String::new();
        let mut old_len=0;
        let mut new_len=0;
        let mut duration=Duration::ZERO;
        let mut compressed=Vec::new();
        for (name,text,blob) in &groups {
            let options=zopfli::Options {iteration_count:std::num::NonZeroU64::new(count).unwrap(), ..Default::default()};
            let start=Instant::now();
            let mut dense=Vec::new();
            zopfli::compress(options, zopfli::Format::Deflate, text.as_bytes(), &mut dense).unwrap();
            let elapsed=start.elapsed();
            assert_eq!(restore(&dense),restore(blob),"{name}");
            duration+=elapsed;
            old_len+=blob.len();
            new_len+=dense.len();
            report+=&format!("{name} flate={} dense={} us={} same bytes\n",blob.len(),dense.len(),elapsed.as_micros());
            compressed.push(dense);
        }
        report+=&format!("iterations={count} total={old_len} dense={new_len} saved={} compress_us={}\n",old_len-new_len,duration.as_micros());
        if duration.as_secs_f64()<15. || count==2 {
            for dense in [false,true,true,false,false,true] {
                let t=Instant::now();
                for _ in 0..100 {
                    for ((_,_,old),new) in groups.iter().zip(&compressed) {
                        std::hint::black_box(restore(if dense {new} else {old}));
                    }
                }
                report+=&format!("dense={dense} inflate_us_per_suite={:.2}\n",t.elapsed().as_secs_f64()*10000.);
            }
        }
        fs::write(format!("{dir}/zopfli-{count}.txt"),report).unwrap();
        if duration.as_secs_f64()<15. {break}
    }
}
