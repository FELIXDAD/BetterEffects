//! The shared runner stores top-down ARGB. OFX short is full range, and
//! coordinates increase upwards. Hand out the bottom row with a negative step.
use crate::native::Plane;
use bae_aex_host::ipc::Depth;
use half::f16;

fn decode(pixel: &[u8], kind: i32) -> f32 {
    match kind {
        0 => pixel[0] as f32 / 255.,
        1 => u16::from_ne_bytes(pixel.try_into().unwrap()) as f32 / 65535.,
        2 => f16::from_ne_bytes(pixel.try_into().unwrap()).to_f32(),
        3 => f32::from_ne_bytes(pixel.try_into().unwrap()),
        _ => u16::from_ne_bytes(pixel.try_into().unwrap()) as f32 / 32768.,
    }
}
fn encode(v: f32, pixel: &mut [u8], kind: i32) {
    let u = v.clamp(0., 1.);
    match kind {
        0 => pixel[0] = (u * 255.).round() as u8,
        1 => pixel.copy_from_slice(&((u * 65535.).round() as u16).to_ne_bytes()),
        2 => pixel.copy_from_slice(&f16::from_f32(v).to_ne_bytes()),
        3 => pixel.copy_from_slice(&v.to_ne_bytes()),
        _ => pixel.copy_from_slice(&((u * 32768.).round() as u16).to_ne_bytes()),
    }
}

pub struct Image {
    pub plane: Plane,
    block: Vec<u32>,
    depth: i32,
    channels: usize,
}
impl Image {
    pub fn new(
        depth: i32,
        channels: usize,
        port: u32,
        time: f64,
        origin: [i32; 2],
        size: [u32; 2],
    ) -> Result<Self, String> {
        let [w, h] = size;
        let step = [1, 2, 2, 4][depth as usize] * channels;
        let stride = w as usize * step;
        let len = stride
            .checked_mul(h as usize)
            .filter(|n| *n <= 2 << 30)
            .ok_or("Invalid OpenFX image")?;
        if len == 0 || stride > i32::MAX as usize {
            return Err("Empty OpenFX image".into());
        }
        let mut block = vec![0u32; len.div_ceil(4)];
        let data = block.as_mut_ptr().cast::<u8>().wrapping_add(len - stride);
        Ok(Self {
            plane: Plane {
                port,
                time,
                x: origin[0],
                y: origin[1],
                w: w as i32,
                h: h as i32,
                stride: -(stride as i32),
                data,
            },
            block,
            depth,
            channels,
        })
    }

    pub fn transfer(&mut self, shared: &mut [u8], depth: Depth, writing: bool) {
        let host = match depth {
            Depth::Eight => 0,
            Depth::Sixteen => 4,
            Depth::Float => 3,
        };
        let m = depth.pixel_bytes() / 4;
        let n = [1, 2, 2, 4][self.depth as usize];
        let stride = depth.row_bytes(self.plane.w as u32);
        let width = self.plane.w as usize;
        let channels = self.channels;
        let step = n * channels;
        // SAFETY: u32 words have no padding, are initialized, and are exclusively borrowed.
        let data = unsafe {
            std::slice::from_raw_parts_mut(
                self.block.as_mut_ptr().cast::<u8>(),
                self.block.len() * 4,
            )
        };
        for (src, dst) in shared
            .chunks_exact_mut(stride)
            .zip(data.chunks_exact_mut(width * step))
        {
            for (argb, rgba) in src.chunks_exact_mut(4 * m).zip(dst.chunks_exact_mut(step)) {
                if writing {
                    argb.fill(0);
                    if channels == 3 {
                        encode(1., &mut argb[..m], host);
                    }
                }
                for (j, p) in rgba.chunks_exact_mut(n).enumerate() {
                    let at = if channels == 1 { 0 } else { (j + 1) % 4 * m };
                    let q = &mut argb[at..at + m];
                    if writing {
                        encode(decode(p, self.depth), q, host)
                    } else {
                        encode(decode(q, host), p, self.depth)
                    }
                }
            }
        }
    }
}
