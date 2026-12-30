use bae_media::{*, pcm::Pcm, wav::WavWriter, export::AudioEncodeSettings};
use std::path::PathBuf;
#[test]
fn avi_native() {
    let dir = PathBuf::from(std::env::var("AVI_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("long",1280,720,790u64,25,1,2u16),
        ("ntsc",96,64,127,30000,1001,2),
        ("mono",96,64,61,25,1,1),
    ];
    for (name,width,height,count,num,den,channels) in cases {
        let path=dir.join(format!("{name}.avi"));
        let mut settings=EncodeSettings::new(&path,VideoCodec::Avi,width,height,FrameRate::new(num,den));
        settings.audio=Some(AudioEncodeSettings{sample_rate:48000,channels,codec:"pcm_s16le".into()});
        let mut enc=MediaEncoders::builtin().create(&settings).unwrap();
        let mut wav=WavWriter::create_with(&path.with_extension("wav"),48000,channels,Pcm::Int16).unwrap();
        let mut frame=CpuFrame {width,height,format:PixelFormat::Rgba8,alpha:AlphaMode::Opaque,color:ColorInfo::srgb(),pixel_aspect:PixelAspect::SQUARE,data:vec![0;(width*height*4) as usize]};
        let pos=|n:u64| (n*48000*den as u64/num as u64)*channels as u64;
        for i in 0..count {
            let samples:Vec<_>=(pos(i)..pos(i+1)).map(|j|((j*71%1901) as f32-950.)/1024.).collect();
            wav.write_interleaved(&samples).unwrap();
            enc.push_audio(&AudioBuffer{sample_rate:48000,channels,samples}).unwrap();
            frame.data.fill((i%251) as u8);
            enc.push_frame(&frame).unwrap();
        }
        wav.finish().unwrap();
        assert_eq!(enc.finish().unwrap().frames as u64,count);
        let len=path.metadata().unwrap().len();
        eprintln!("{name}: {len} bytes, {count} frames, {} samples/ch", pos(count)/channels as u64);
        assert!(name!="long" || len>2147483648);
    }
    for (name,width,height,count,num,den,channels) in cases {
        let path=dir.join(format!("{name}.avi"));
        let mut src=MediaFormats::builtin().open(&path,&OpenOptions::default()).unwrap();
        let info=src.info();
        eprintln!("{name}: {:?} {:?}",info.video,info.audio);
        assert_eq!(info.format,"ffmpeg");
        let v=info.video.as_ref().unwrap();
        assert_eq!((v.width,v.height,v.frame_count,v.frame_rate),(width,height,Some(count),Some(FrameRate::new(num,den))));
        assert_eq!(info.audio[0].channels as u16,channels);
        for i in [0,count/2,count-1] {
            let frame=src.decode_cpu(&FrameRequest::new(i as i64)).unwrap();
            let rgb=frame.pixel_f32(width/2,height/2);
            eprintln!("{name} component frame {i}: {rgb:?}");
            assert!(rgb[..3].iter().all(|v| (v*255.-(i%251) as f32).abs()<0.5));
        }
    }
}
