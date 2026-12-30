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
        let reference=std::fs::read(dir.join(format!("{n}.raw"))).unwrap();
        assert_eq!(reference.len(),f.data.len());
        let delta=f.data.iter().zip(&reference).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();
        eprintln!("WebP {n} max {delta}");
        assert!(delta<=1);
        std::fs::write(dir.join(format!("{n}.bae")),&f.data).unwrap();
        for _ in 0..6{encoder.push_frame(&f).unwrap();}
    }
    let rewound=source.decode_cpu(&FrameRequest::new(0)).unwrap();
    assert!(rewound.data==std::fs::read(dir.join("0.bae")).unwrap());
    let report=encoder.finish().unwrap();
    eprintln!("GIF 96x64 x24 + 4 WebP frames {:?} {} bytes",now.elapsed(),report.stats.bytes);
    let settings=EncodeSettings::new(dir.join("ramp.gif"),VideoCodec::Gif{plays:1,dither:true},256,256,FrameRate::FPS_24);
    let mut encoder=MediaEncoders::builtin().create(&settings).unwrap();
    let data:Vec<u8>=(0..65536).flat_map(|i|[(i/256) as u8,i as u8,128,255]).collect();
    encoder.push_frame(&CpuFrame{width:256,height:256,format:PixelFormat::Rgba8,alpha:AlphaMode::Opaque,data,color:ColorInfo::srgb(),pixel_aspect:PixelAspect::SQUARE}).unwrap();
    encoder.finish().unwrap();
}
#[test]
fn gif_size(){
    let root=std::env::var("ANIMATION_DIR").unwrap();
    let dir=std::path::Path::new(&root);
    std::fs::create_dir_all(dir).unwrap();
    let old=std::env::var_os("WHOLE_FRAMES").is_some();
    let name=if old{"whole.gif"}else{"patches.gif"};
    let fps=if old{30}else{60};
    let codec=VideoCodec::Gif{plays:0,dither:true};
    let mut settings=EncodeSettings::new(dir.join(name),codec,384,216,FrameRate::new(fps,1));
    settings.frames=Some(fps.into());
    let mut encoder=MediaEncoders::builtin().create(&settings).unwrap();
    let mut frame=CpuFrame{width:384,height:216,format:PixelFormat::Rgba8,alpha:AlphaMode::Opaque,data:vec![0;384*216*4],color:ColorInfo::srgb(),pixel_aspect:PixelAspect::SQUARE};
    let start=std::time::Instant::now();
    for f in 0..fps{
        for (i,p) in frame.data.as_chunks_mut::<4>().0.iter_mut().enumerate(){
            let (x,y)=(i%384,i/384);
            let left=f as usize*300/fps as usize;
            *p=if (left..left+16).contains(&x)&&(64..80).contains(&y){[255,0,0,255]}else{[(x%16*16) as u8,(y%8*32) as u8,30,255]};
        }
        encoder.push_frame(&frame).unwrap();
    }
    let report=encoder.finish().unwrap();
    eprintln!("{name} from {fps} fps, {} frames, {} bytes, elapsed {:?}",report.frames,report.stats.bytes,start.elapsed());
    assert_eq!(report.frames,30);
}