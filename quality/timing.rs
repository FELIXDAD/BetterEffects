use bae_media::*;
use bae_media::export::AudioEncodeSettings;
use std::time::Instant;

#[test]
fn export_timing() {
    let dir = std::path::PathBuf::from(std::env::var_os("CHART").unwrap());
    let tag = std::env::var("TAG").unwrap();
    let encoders = MediaEncoders::builtin();
    for (width, height, sound) in [(3840,2160,false),(1920,1080,true)] {
        let path=dir.join(format!("{tag}-{height}.mp4"));
        assert!(!path.exists());
        let mut settings=EncodeSettings::new(&path,VideoCodec::H264,width,height,FrameRate::new(25,1));
        settings.frames=Some(50);
        settings.bit_rate=Some(15_000_000);
        if sound { settings.audio=Some(AudioEncodeSettings::aac_stereo()); }
        let mut seed=12345678u32;
        let mut source=Vec::new();
        for n in 0..8 {
            let mut data=Vec::with_capacity(width as usize*height as usize*4);
            for y in 0..height {
                for x in 0..width {
                    seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let grain = if y<height/2 {0} else {seed>>28};
                    let l=(x*200/width+grain+8) as u8;
                    let pixel=if sound && y<128 && x<128 {
                        [16,16,16,255]
                    } else if x.abs_diff(n*100+100)<96 && y.abs_diff(height/2)<96 {
                        [66,103,180,255]
                    } else {[l,l,l,255]};
                    data.extend_from_slice(&pixel);
                }
            }
            source.push(CpuFrame{width,height,format:PixelFormat::Bgra8,data,pixel_aspect:settings.pixel_aspect,alpha:AlphaMode::Opaque,color:ColorInfo::default()});
        }
        let mut flash=source[0].clone();
        for y in 0..128 {
            let start=y*width as usize*4;
            flash.data[start..start+128*4].fill(255);
        }
        let mut pulse=Vec::new();
        for _ in 0..480 {
            seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);
            pulse.push((seed as i32 as f32)*0.7/(i32::MAX as f32));
        }
        if sound { std::fs::write(dir.join(format!("{tag}.f32")),pulse.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>()).unwrap(); }
        let start=Instant::now();
        let mut enc=encoders.create(&settings).unwrap();
        let opened=start.elapsed();
        for f in 0..50usize {
            let mark=sound && (f==1 || f==48);
            if sound {
                let mut samples=vec![0.0;1920*2];
                if mark {
                    for (i,&sample) in pulse.iter().enumerate() {
                        samples[i*2..i*2+2].fill(sample);
                    }
                }
                enc.push_audio(&AudioBuffer{sample_rate:48000,channels:2,samples}).unwrap();
            }
            enc.push_frame(if mark { &flash } else { &source[f%8] }).unwrap();
        }
        let done=enc.finish().unwrap();
        let total=start.elapsed();
        eprintln!("TIMING {tag} {width}x{height} sound={sound} frames={} open={opened:?} export={:?} total={total:?} bytes={}",done.frames,total-opened,path.metadata().unwrap().len());
        assert_eq!(done.frames,50);
    }
}
