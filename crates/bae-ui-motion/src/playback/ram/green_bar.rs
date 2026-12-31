//! Exercise the real mailbox, RAM budget and published bar with deterministic
//! completion order. No background worker may race the simulated completions.
use super::super::*;
use super::{ImageData, Pixels};

const RATE: FrameRate = FrameRate::FPS_30;
const BYTES: u64 = 64;
fn at(frame: i64) -> Time {
    RATE.frame_to_time(frame)
}

fn pixels() -> Arc<RamFrame> {
    Arc::new(RamFrame {
        pixels: Pixels::new(ImageData {
            width: 4,
            height: 4,
            format: wgpu::TextureFormat::Rgba8Unorm,
            bytes_per_row: 16,
            data: vec![42; BYTES as usize],
        }),
        rect: IRect::from_size(4, 4),
        errors: Vec::new(),
        channels: None,
        working: None,
    })
}

fn parked(capacity: u64, frames: impl IntoIterator<Item = i64>) -> Option<PlaybackPreview> {
    let gpu = bae_gpu::testing::shared_context()?;
    let mut p = PlaybackPreview::new(gpu, Arc::new(ViewportTextureRegistry::new()));
    p.running = true;
    p.set_ram_budget(capacity * BYTES);
    let path = PrimPath::new("/comps/bar").unwrap();
    let _ = p.poll(
        &Stage::new(),
        &Resources::new(),
        &path,
        at(10),
        RATE,
        TimeRange::new(at(10), at(11)),
        false,
        0,
        [1; 2],
        false,
        &egui::Context::default(),
    );
    let mut state = p.shared.state.lock().unwrap();
    let scene = state.cache.scene.clone().unwrap();
    let frame = pixels();
    for i in frames {
        state
            .cache
            .ram
            .insert(scene.frame(at(i)), frame.clone(), BYTES, vec![], 1);
    }
    drop(state);
    Some(p)
}
