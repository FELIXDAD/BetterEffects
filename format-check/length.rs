use bae_media::{pcm::Pcm,wav::SoundWriter};
#[test]
fn mp3_tail() {
    let dir = std::path::Path::new("mp3-out");
    std::fs::create_dir_all(dir).unwrap();
    let mut seed=9876543u32;
    let mut prev=0.0;
    let samples:Vec<f32>=(0..96001).map(|_|{
        seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);
        prev = prev * 0.68 + 0.2 * (seed as i32 as f32 / i32::MAX as f32);
        prev
    }).collect();
    std::fs::write(dir.join("expected.raw"),samples.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>()).unwrap();
    for rate in [44100,48000] {
        for n in [2047,rate as usize,rate as usize+1,96001] {
            for block in [512,1024,1152,1600,2304,3200,4096,4608,8192,16384,32768,96001] {
                if block>n && block!=96001 {continue;}
                let path=dir.join(format!("{rate}-{n}-{block}.mp3"));
                let mut writer=SoundWriter::create(&path,"mp3",rate,1,Pcm::Int16,None).unwrap();
                for b in samples[..n].chunks(block) { writer.write_interleaved(b).unwrap(); }
                writer.finish().unwrap();
            }
        }
    }
}