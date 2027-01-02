//! Diagnostic only. Two fixed-capacity libraries and mirrored pairs;
//! no asynchronous pressure watcher or speculative decode between samples.
use bae_gpu::{GpuContext, GpuContextDescriptor, transfer::read_texture};
use bae_media::{
    DecoderLimits, FrameCache, FrameRate, FrameRequest, MediaFormats, MediaGpu, MediaLibrary,
    OpenOptions, check_counts::PREVIOUS,
};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

fn library() -> MediaLibrary {
    let formats = MediaFormats::from_formats(
        bae_media::builtin_formats()
            .into_iter()
            .filter(|f| f.id() != "ffmpeg"),
    );
    let limits = DecoderLimits {
        budget: 0,
        idle: Duration::from_secs(600),
        extra_idle: Duration::from_secs(600),
    };
    MediaLibrary::new(formats, Arc::new(FrameCache::new(0).at_most(0))).with_decoder_limits(limits)
}

fn paired(ctx: &Arc<GpuContext>, file: &Path, frames: i64) {
    let mg = MediaGpu::new(ctx.clone());
    let libs = [library(), library()];
    let mut total = [0u128; 2];
    let mut latencies = [Vec::new(), Vec::new()];
    let mut seeks = [0u64; 2];
    let mut rng = 575483u32;
    let count: usize = 96;
    let mut prev = 0;
    let file = file.canonicalize().unwrap();
    let mut req = FrameRequest::new(0);
    if file.ends_with("strip.png") {
        req.downscale = 2;
    }
    for i in 0..count + 8 {
        rng = rng.wrapping_mul(1103515245).wrapping_add(12345);
        let mut frame = if i % 3 == 1 {
            (prev + 1) % frames
        } else {
            i64::from(rng >> 8) % frames
        };
        if prev == frame {
            frame = (prev + 2) % frames;
        }
        prev = frame;
        let time = FrameRate::FPS_30.frame_to_time(frame);
        let mut first = None;
        for side in [i % 2, 1 - i % 2] {
            let lib = &libs[side];
            PREVIOUS.store(side == 0, Ordering::Relaxed);
            lib.cache().clear();
            let start = bae_media::timing::totals();
            let began = Instant::now();
            let result = lib
                .frame_at(&file, &OpenOptions::default(), &req, time, &mg)
                .unwrap();
            ctx.queue().submit([]);
            ctx.wait_idle().unwrap();
            let ns = began.elapsed().as_nanos();
            let seen = bae_media::timing::totals().since(&start);
            if i >= 8 {
                total[side] += ns;
                seeks[side] += seen.seeks;
                latencies[side].push(ns);
            }
            // Readback is deliberately outside the timed interval.
            let data = read_texture(ctx, &result.texture).unwrap();
            if let Some(other) = first.take() {
                assert!(data.data == other, "frame {frame} differs");
            } else {
                first = Some(data.data);
            }
        }
        if i >= 8 {
            println!(
                "PAIR {:?} i={} n={frame} before={} after={}",
                file.file_name().unwrap(),
                i - 8,
                latencies[0].last().unwrap(),
                latencies[1].last().unwrap()
            );
        }
    }
    let med = latencies.each_mut().map(|l| {
        l.sort_unstable();
        (l[count / 2 - 1] + l[count / 2]) / 2
    });
    println!(
        "RESULT {:?} {count} pairs median_ns={med:?} sum_ns={total:?} seeks={seeks:?} caches={:?} errors={} decoders={:?}",
        file.file_name().unwrap(),
        libs.each_ref().map(|l| l.cache().stats()),
        ctx.uncaptured_error_count(),
        bae_media::timing::decoders()
    );
    assert_eq!(seeks[0], seeks[1]);
    assert_eq!(ctx.uncaptured_error_count(), 0);
}

fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(680));
        std::process::exit(42)
    });
    let ctx = GpuContext::new_headless(GpuContextDescriptor::default().with_env()).unwrap();
    println!(
        "GPU {:?} stamp={}",
        ctx.adapter_info(),
        option_env!("BAE_CHECK_ID").unwrap_or("local")
    );

    std::fs::create_dir_all("cache").unwrap();
    let (main_image, big_image) = stills();
    paired(&ctx, &main_image, 1);
    paired(&ctx, &big_image, 1);
}
use std::path::PathBuf;
fn stills() -> (PathBuf, PathBuf) {
    let mut files = Vec::new();
    for (name, w, h) in [("plate.png", 4256, 2160), ("strip.png", 16832, 768)] {
        let file = PathBuf::from("cache").join(name);
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (50 + (x / 16 + 2 * (y / 28)) % 190) as u8,
                (15 + (y / 8 + x / 32) % 165) as u8,
                (140 + (y / 22 + x / 11) % 99) as u8,
                255,
            ])
        });
        img.save(&file).unwrap();
        files.push(file.canonicalize().unwrap());
    }
    (files.remove(0), files.remove(0))
}
