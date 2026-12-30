use bae_media::*;
use std::time::Instant;

#[test]
fn full_photo_preserves_each_native_pixel() {
    let dir = std::path::PathBuf::from(std::env::var_os("PHOTO_DIR").unwrap());
    let formats = MediaFormats::builtin();
    let mut reference = Vec::new();
    let mut failures = Vec::new();
    for tag in 1..=8 {
        let path = dir.join(format!("{tag}.heic"));
        let mut reader = formats.open(&path, &OpenOptions::default()).unwrap();
        let info = reader.info().video.as_ref().unwrap();
        let (w,h) = if tag<=4 {(96,64)} else {(64,96)};
        assert_eq!((info.width,info.height),(w,h));
        let icc = info.color.icc_profile.as_ref().unwrap().len();
        let preview = small::of(&path,[24,24]).unwrap();
        assert_eq!(preview.size,[w/4,h/4]);
        let frame = reader.decode_cpu(&FrameRequest::new(0)).unwrap();
        assert_eq!((frame.width,frame.height),(w,h));
        assert_eq!(frame.format,PixelFormat::Rgba8);
        let mut normalized = Vec::new();
        for y in 0..64 {
            for x in 0..96 {
                let (u,v)=match tag {
                    1 => (x,y),
                    2 => (95-x,y),
                    3 => (95-x,63-y),
                    4 => (x,63-y),
                    5 => (y,x),
                    6 => (63-y,x),
                    7 => (63-y,95-x),
                    8 => (y,95-x),
                    _ => unreachable!(),
                };
                let k=((v*w+u)*4) as usize;
                normalized.extend_from_slice(&frame.data[k..k+4]);
            }
        }
        if tag==1 {reference=normalized.clone();}
        let max=normalized.iter().zip(&reference).map(|(a,b)|a.abs_diff(*b)).max().unwrap();
        let count=normalized.chunks_exact(4).zip(reference.chunks_exact(4)).filter(|(a,b)| a!=b).count();
        eprintln!("EXIF {tag} max {max} mismatched {count} of 6144, ICC {icc}");
        if max!=0 {failures.push(tag);}
    }
    for n in [12,48] {
        let path=dir.join(format!("{n}MP.heic"));
        let mut reader=formats.open(&path,&OpenOptions::default()).unwrap();
        let now=Instant::now();
        let f=reader.decode_cpu(&FrameRequest::new(0)).unwrap();
        eprintln!("NATIVE {n}MP {}x{} {:?}", f.width,f.height,now.elapsed());
        assert_eq!(f.width*f.height,n*1_000_000);
        assert!(f.width<f.height);
    }
    assert!(failures.is_empty(),"Unexpected interpolated pixels for EXIF {failures:?}");
}
