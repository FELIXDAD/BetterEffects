//! Headless media and display check. No app startup or external readers.
use bae_gpu::{
    GpuContext, GpuContextDescriptor,
    transfer::{ImageData, read_texture},
};
use bae_media::{
    DecoderLimits, FrameCache, FrameRate, FrameRequest, MediaFormats, MediaGpu, MediaLibrary,
    OpenOptions,
};
use bae_model::PrimPath;
use bae_render::{
    FootageRef, LayerContent, OutputAlpha, OutputTarget, RenderComp, RenderLayer, RenderRequest,
    Renderer, RendererConfig, Resolution,
    footage::{Reading, with_reading},
    png_out,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const RATE: FrameRate = FrameRate::FPS_30;
fn path(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}
fn formats_for_log() -> Vec<String> {
    bae_media::builtin_formats()
        .into_iter()
        .filter(|f| f.id() != "ffmpeg")
        .map(|f| f.id().to_owned())
        .collect()
}
fn formats() -> MediaFormats {
    MediaFormats::from_formats(
        bae_media::builtin_formats()
            .into_iter()
            .filter(|f| f.id() != "ffmpeg"),
    )
}

fn scene(movie: &Path, still: &Path, frame: usize, video: bool) -> RenderComp {
    let mut comp = RenderComp::new(path("/comps/check"), 3840, 2160);
    comp.time = RATE.frame_to_time(frame as i64);
    for (i, (file, due, alpha)) in [
        (movie, frame, 1.0),
        (movie, frame + 7, 0.42),
        (still, 0, 0.26),
    ]
    .into_iter()
    .enumerate()
    {
        let mut layer = RenderLayer::new(
            path(&format!("/comps/check/layers/l{i}")),
            LayerContent::Footage(FootageRef {
                asset: path(if i < 2 {
                    "/assets/movie"
                } else {
                    "/assets/still"
                }),
                name: format!("layer-{i}"),
                file: Some(file.into()),
                source_time: RATE.frame_to_time(due as i64),
                size: None,
                psd_layer: None,
                file_revision: 0,
                alphabetical: false,
                range: None,
                sequence: None,
                blend: None,
                pass: None,
                proxy_of: None,
                color: Default::default(),
            }),
        );
        layer.opacity = alpha;
        if i == 2 {
            layer.transform = glam::DAffine2::from_scale_angle_translation(
                glam::DVec2::new(0.25, 1.0),
                0.,
                glam::DVec2::new(-(((frame * 31) % 210) as f64), 160.0),
            );
        } else if !video {
            layer.transform = glam::DAffine2::from_translation(glam::DVec2::new(
                -(((due * 83) % 395) as f64),
                i as f64 * 480.0,
            ));
        }
        comp.layers.push(layer);
    }
    comp
}

fn new_view(ctx: &Arc<GpuContext>, lib: Arc<MediaLibrary>, n: u64) -> Renderer {
    let mut r = Renderer::with_config(
        ctx.clone(),
        RendererConfig {
            frame_cache_bytes: n << 20,
            pool_idle_bytes: 32 << 20,
            layer_cache: n > 0,
            ..Default::default()
        },
    );
    r.set_media_library(lib);
    r
}
fn library(n: u64, age: u64) -> Arc<MediaLibrary> {
    let cache = Arc::new(FrameCache::new(n << 20).at_most(n << 20));
    let limits = DecoderLimits {
        idle: Duration::from_millis(age),
        extra_idle: Duration::from_millis(age),
        ..Default::default()
    };
    Arc::new(MediaLibrary::new(formats(), cache).with_decoder_limits(limits))
}
fn render(
    r: &mut Renderer,
    c: &RenderComp,
    res: Resolution,
    shown: &mut Option<OutputTarget>,
    plays: bool,
) -> Result<ImageData, String> {
    let req = RenderRequest {
        resolution: res,
        ..Default::default()
    };
    let (frame, out) = with_reading(
        Reading {
            plays,
            decoded_only: false,
        },
        || r.render_frame_output(c, &req, None, OutputAlpha::Straight, shown.take()),
    )
    .map_err(|e| e.to_string())?;
    if frame.incomplete || !frame.footage_failures.is_empty() {
        return Err(format!(
            "incomplete={} {:?}",
            frame.incomplete, frame.footage_failures
        ));
    }
    if r.gpu().is_lost() || r.gpu().uncaptured_error_count() != 0 {
        panic!("GPU fault before readback");
    }
    let data = read_texture(r.gpu(), out.view().texture()).map_err(|e| e.to_string())?;
    if r.gpu().is_lost() || r.gpu().uncaptured_error_count() != 0 {
        panic!("GPU fault on readback");
    }
    *shown = Some(out);
    Ok(data)
}

// Compare every RGBA pixel. Report even isolated differences separately.
fn mismatch(a: &ImageData, b: &ImageData) -> (usize, usize, u8) {
    if (a.width, a.height, a.format) != (b.width, b.height, b.format) {
        return (usize::MAX, usize::MAX, 255);
    }
    assert_eq!(a.data.len(), b.data.len());
    if a.data == b.data {
        return (0, 0, 0);
    }
    let stride = (a.width as usize).div_ceil(16);
    let mut tiles = vec![0u16; stride * (a.height as usize).div_ceil(16)];
    let (mut changed, mut peak) = (0, 0);
    for (i, (x, y)) in a
        .data
        .chunks_exact(4)
        .zip(b.data.chunks_exact(4))
        .enumerate()
    {
        if x == y {
            continue;
        }
        changed += 1;
        let d = (0..4).map(|k| x[k].abs_diff(y[k])).max().unwrap();
        peak = peak.max(d);
        if d >= 8 {
            tiles[(i / a.width as usize / 16) * stride + i % a.width as usize / 16] += 1;
        }
    }
    (
        tiles.into_iter().filter(|&v| v >= 16).count(),
        changed,
        peak,
    )
}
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

fn run(
    name: &str,
    movie: &Path,
    still: &Path,
    ctx: &Arc<GpuContext>,
    video: bool,
) -> Result<(usize, usize), String> {
    let count = if video { 36 } else { 10 };
    let res = if video {
        Resolution::Full
    } else {
        Resolution::Half
    };
    let start = Instant::now();
    use bae_media::check_counts::{PREVIOUS, REUSED, SEEKS, SHARED};
    use std::sync::atomic::Ordering::Relaxed;
    PREVIOUS.store(false, Relaxed);
    let mut refs: Vec<ImageData> = Vec::new();
    let mut state = 0x5bdeb3b4u32;
    let mut order: Vec<usize> = (0..count).collect();
    for i in (1..count).rev() {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        order.swap(i, state as usize % (i + 1));
    }
    order.extend((0..count).rev());
    order.extend(0..count);
    {
        bae_media::memory::set_most(0);
        let mut r = new_view(ctx, library(256, 60_000), 0);
        let mut shown = None;
        for n in 0..count {
            let expected = render(
                &mut r,
                &scene(movie, still, n, video),
                res,
                &mut shown,
                false,
            )?;
            if n == 0 {
                assert!(
                    expected
                        .data
                        .chunks_exact(4)
                        .any(|p| p[0] > 80 && p[2] > 80 && p[3] > 160)
                );
                png_out::write_rgba8(
                    &PathBuf::from(format!("proof/{name}-reference.png")),
                    &expected,
                )
                .unwrap();
            }
            if n > 0 {
                let prior: &ImageData = &refs[n - 1];
                if prior.data == expected.data {
                    return Err(format!("reference frame {n} did not advance"));
                }
            }
            refs.push(expected);
        }
        println!(
            "{name} consecutive={count} {:.3}s decoders={:?}",
            start.elapsed().as_secs_f64(),
            bae_media::timing::decoders()
        );
    }
    let mut failed = 0;
    for before in if name == "other" {
        [false, true]
    } else {
        [true, false]
    } {
        let name = format!("{}-{}", name, if before { "before" } else { "after" });
        PREVIOUS.store(before, Relaxed);
        bae_media::memory::set_most(0);
        for c in [&SHARED, &REUSED, &SEEKS] {
            c.store(0, Relaxed);
        }
        let mut players = Vec::new();
        let lib = library(160, 150);
        let mg = Arc::new(MediaGpu::new(ctx.clone()));
        let mut thumb = FrameRequest::new(0);
        thumb.downscale = 4;
        for n in [0, 96, 12] {
            players.push((new_view(ctx, lib.clone(), n), None));
        }

        let mut bad = 0;
        let mut delta = 0;
        let mut elapsed = Vec::new();
        let earlier = bae_media::timing::totals();
        for (step, &n) in order.iter().enumerate() {
            if step == count / 3 {
                // Exercise preroll before the pressure watcher disables it.
                bae_media::memory::set_most(384 << 20);
                println!("{name} low budget from step={step} limit_mib=384");
            }
            if step == count || step == 2 * count {
                let open = lib.decoders();
                lib.forget_ahead();
                lib.cache().clear();
                lib.cache()
                    .set_budget(if step == count { 12 << 20 } else { 145 << 20 });
                std::thread::sleep(Duration::from_millis(1300));
                println!(
                    "{name} close idle: {open:?} -> {:?}, cache={:?}",
                    lib.decoders(),
                    lib.cache().stats()
                );
            }
            let which = if step < 2 * count { step % 3 } else { 0 };
            let (r, shown) = &mut players[which];
            let began = Instant::now();
            let c = scene(movie, still, n, video);
            if step % 5 == 1 && video {
                r.footage_ahead(
                    &c,
                    &RenderRequest {
                        resolution: Resolution::Quarter,
                        ..Default::default()
                    },
                    None,
                );
                let d = RATE.frame_to_time((n + 2) as i64);
                let small = lib
                    .frame_at_ahead(movie, &OpenOptions::default(), &thumb, d, &mg)
                    .map_err(|e| e.to_string())?;
                if (small.width(), small.height()) != (960, 540) {
                    return Err(format!(
                        "wrong thumbnail size {}x{}",
                        small.width(),
                        small.height()
                    ));
                }
            }
            let answer = render(r, &c, res, shown, step >= count * 2)
                .map_err(|why| format!("{name} step={step} n={n}: {why}"))?;
            elapsed.push(began.elapsed().as_micros());
            let expected = &refs[n];
            let (blocks, pixels, peak) = mismatch(expected, &answer);
            println!(
                "{name} step={step} n={n} view={which} blocks={blocks} pixels={pixels} peak={peak} us={} open={} cache_mib={} faults={}",
                elapsed.last().unwrap(),
                lib.decoders().0,
                lib.cache().stats().bytes >> 20,
                ctx.uncaptured_error_count()
            );
            if pixels > 0 {
                delta += 1;
            }
            if blocks > 0 {
                if bad < 3 {
                    for (tag, im) in [("got", &answer), ("want", expected)] {
                        png_out::write_rgba8(
                            &PathBuf::from(format!("proof/{name}-{step}-{n}-{tag}.png")),
                            im,
                        )
                        .unwrap();
                    }
                }
                bad += 1;
            }
        }
        elapsed.sort();
        let timing = bae_media::timing::totals().since(&earlier);
        println!(
            "RESULT {name} refs={count} tests={} blocks_failed={bad} any_delta={delta} median_us={} p95_us={} opened={} seeks={} passed={} hw={:?}",
            order.len(),
            elapsed[elapsed.len() / 2],
            elapsed[elapsed.len() * 95 / 100],
            timing.opened,
            timing.seeks,
            timing.passed,
            bae_media::timing::decoders()
        );

        println!("COUNTERS {name} shared={SHARED:?} preroll={REUSED:?} seeks={SEEKS:?}");
        println!("MEMORY {name} {:?}", bae_media::memory::gpu_memory());
        lib.forget_ahead();
        failed += bad;
    }
    PREVIOUS.store(false, Relaxed);
    Ok((order.len() * 2, failed))
}

fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(490));
        eprintln!("probe deadline reached");
        std::process::exit(42);
    });
    let root = std::env::current_dir().unwrap();
    fs::create_dir_all("proof").unwrap();
    fs::create_dir_all("cache").unwrap();
    let ctx = GpuContext::new_headless(GpuContextDescriptor::default().with_env()).unwrap();
    println!(
        "GPU {:?} max={} stamp={}",
        ctx.adapter_info(),
        ctx.limits().max_texture_dimension_2d,
        option_env!("BAE_CHECK_ID").unwrap_or("local")
    );
    bae_media::memory::watch();
    let (plate, strip) = stills();
    let video = std::env::args().nth(1).as_deref() == Some("video");
    let mut failures = 0;
    println!("reader ids {:?}", formats_for_log());

    for name in if video {
        vec!["open", "other", "stills"]
    } else {
        vec!["stills"]
    } {
        let is_movie = name != "stills";
        let file = if is_movie {
            root.join(format!("{name}.mp4"))
        } else {
            plate.clone()
        };
        if let Err(e) = run(name, &file, &strip, &ctx, is_movie).and_then(|(_, n)| {
            if n > 0 {
                Err(format!("{n} frames have wrong blocks"))
            } else {
                Ok(())
            }
        }) {
            println!("FAIL {name}: {e}");
            failures += 1;
        }
        if ctx.uncaptured_error_count() != 0 || ctx.is_lost() {
            panic!("GPU fault, stopping");
        }
    }
    assert_eq!(failures, 0);
}
