use bae_gpu::wgpu::TextureFormat;
use bae_plugin::native::pixels::{from_working, to_working};
use bae_plugin_sdk::abi::BAE_PIXEL_FORMAT_RGBA_F32_PREMUL;
use bae_render::ImageAlpha;
use std::time::Instant;

fn main() {
    let (w,h) = (1920usize,1080usize);
    let extent = [w as u32,h as u32];
    let tex = TextureFormat::Rgba16Float;
    let format = BAE_PIXEL_FORMAT_RGBA_F32_PREMUL;
    let mut input = vec![0u8;w*h*8];
    for (i,p) in input.chunks_exact_mut(8).enumerate() {
        let v = (0x3400_u16 + (i % 1024) as u16).to_le_bytes();
        p.copy_from_slice(&[v[0],v[1],0,0x38,0,0x34,0,0x3c]);
    }
    let mut cpu = vec![0u8;w*h*16];
    let mut out = Vec::with_capacity(input.len());
    let _ = rayon::current_num_threads();
    for _ in 0..3 {
        let start = Instant::now();
        from_working(&input,w*8,tex,ImageAlpha::Straight,extent,format,&mut cpu,w*16);
        to_working(&cpu,w*16,format,extent,tex,&mut out);
        let micros = start.elapsed().as_micros();
        assert_eq!(out.as_slice(),input.as_slice());
        println!("PIXELS 1920x1080 f16-f32-f16 {micros} us");
    }
}
