
#[test]
fn avif_component_as_a_picture() {
    let path=std::env::var("PHOTO_FIXTURE").unwrap();
    let mut source=open(Path::new(&path));
    let info=source.info();
    assert_eq!(info.kind, MediaKind::Still);
    let v=info.video.as_ref().unwrap();
    assert_eq!((v.width,v.height,v.frame_rate,v.frame_count),(32,24,None,None));
    let f=source.decode_cpu(&FrameRequest::new(0)).unwrap();
    let later=source.decode_cpu(&FrameRequest::new(80)).unwrap();
    assert_eq!(later.data,f.data);
    let rgb=std::fs::read(Path::new(&path).with_file_name("rgb.raw")).unwrap();
    let err=f.data.chunks_exact(4).flat_map(|p| &p[..3]).zip(rgb).map(|(a,b)|a.abs_diff(b)).max().unwrap();
    eprintln!("AVIF 768 pixels vs reference max error {err}/255");
    assert!(err<=2);
}
