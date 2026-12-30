use bae_media::{AlphaMode,ColorInfo,FrameRate,FrameRequest,CpuFrame,VideoCodec,PixelFormat,PixelAspect,EncodeSettings,MediaEncoders,MediaFormats,OpenOptions,Time};
#[test]
fn animation_reference(){
    let root=std::env::var("ANIMATION_DIR").unwrap();
    let dir=std::path::Path::new(&root);
    let path=dir.join("check.gif");
    let settings=EncodeSettings::new(&path,VideoCodec::Gif{plays:3,dither:true},96,64,FrameRate::FPS_24).with_alpha(AlphaMode::Straight);
    let mut encoder=MediaEncoders::builtin().create(&settings).unwrap();
    let mut source=MediaFormats::builtin().open(&dir.join("motion.webp"),&OpenOptions::default()).unwrap();
    let now=std::time::Instant::now();
    for (n,ms) in [0,40,120,240].into_iter().enumerate(){
        let index=source.frame_at(Time::from_seconds(ms as f64/1000.0));
        let f=source.decode_cpu(&FrameRequest::new(index)).unwrap();
        assert_eq!(f.data,std::fs::read(dir.join(format!("{n}.raw"))).unwrap());
        for _ in 0..6{encoder.push_frame(&f).unwrap();}
    }
    let report=encoder.finish().unwrap();
    eprintln!("GIF 96x64 x24 + 4 WebP frames {:?} {} bytes",now.elapsed(),report.stats.bytes);
    let settings=EncodeSettings::new(dir.join("ramp.gif"),VideoCodec::Gif{plays:1,dither:true},256,256,FrameRate::FPS_24);
    let mut encoder=MediaEncoders::builtin().create(&settings).unwrap();
    let data:Vec<u8>=(0..65536).flat_map(|i|[(i/256) as u8,i as u8,128,255]).collect();
    encoder.push_frame(&CpuFrame{width:256,height:256,format:PixelFormat::Rgba8,alpha:AlphaMode::Opaque,data,color:ColorInfo::srgb(),pixel_aspect:PixelAspect::SQUARE}).unwrap();
    encoder.finish().unwrap();
}