use bae_media::*;
#[test]
fn film_output_chart() {
    let dir = std::path::Path::new("ae-test");
    std::fs::create_dir_all(dir).unwrap();
    let colors = [[0.18_f32;3],[0.5;3],[0.9;3],[0.125,0.375,0.75]];
    let mut data = Vec::new();
    for _ in 0..64 {
        for [r,g,b] in colors {
            for _ in 0..64 {
                for v in [r,g,b,1.0] { data.extend_from_slice(&v.to_ne_bytes()); }
            }
        }
    }
    let frame=CpuFrame {width:256,height:64,format:PixelFormat::Rgba32Float,alpha:AlphaMode::Opaque,color:ColorInfo::srgb(),pixel_aspect:PixelAspect::SQUARE,data};
    for cineon in [false,true] {
        let path=dir.join(if cineon {"chart.cin"} else {"chart.dpx"});
        let s=EncodeSettings::new(&path, VideoCodec::Film{cineon}, 256,64,FrameRate::FPS_24);
        bae_media::export::write_image_file(&s,&path,&frame).unwrap();
    }
}
