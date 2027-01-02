//! A decoder can return a texture even if one of its uploads failed. No
//! incomplete picture should become the next displayed or cached frame.
#![cfg(feature = "media")]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use bae_media::{
    AlphaMode, ColorInfo, CpuFrame, FrameCache, FrameRate, FrameRequest, GpuFrame, MediaError,
    MediaFormat, MediaFormats, MediaGpu, MediaInfo, MediaKind, MediaLibrary, MediaSource,
    Orientation, PixelAspect, SampleType, VideoInfo, YuvLayout,
};
use bae_model::PrimPath;
use bae_render::footage::{Reading, with_reading};
use bae_render::{
    FootageRef, LayerContent, OutputAlpha, OutputTarget, RenderComp, RenderLayer, RenderRequest,
    Renderer,
};

#[derive(Clone)]
struct Movie {
    fault: Arc<AtomicBool>,
    pressure: Arc<AtomicBool>,
    kind: MediaKind,
    software: Arc<AtomicUsize>,
    recover: bool,
}
struct Decoder(MediaInfo, Movie);

impl MediaFormat for Movie {
    fn id(&self) -> &str {
        "test-planes"
    }
    fn extensions(&self) -> &[&str] {
        &["planes"]
    }
    fn sniff(&self, _: &[u8]) -> bool {
        true
    }
    fn is_image(&self) -> bool {
        false
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        let info = MediaInfo {
            path: path.into(),
            kind: self.kind,
            format: self.id().into(),
            video: Some(VideoInfo {
                source_picture: None,
                width: 64,
                height: 64,
                pixel_aspect: PixelAspect::SQUARE,
                frame_rate: Some(FrameRate::FPS_30),
                frame_count: Some(2),
                bit_depth: 8,
                sample_type: SampleType::UInt,
                color: ColorInfo::srgb(),
                alpha: AlphaMode::Opaque,
                alpha_unlabeled: false,
                matte: [0; 3],
                codec: "test".into(),
            }),
            audio: Vec::new(),
            timecode: None,
            sequence: None,
        };
        Ok(Box::new(Decoder(info, self.clone())))
    }
}

impl MediaSource for Decoder {
    fn info(&self) -> &MediaInfo {
        &self.0
    }
    fn decode_cpu(&mut self, req: &FrameRequest) -> Result<CpuFrame, MediaError> {
        assert_eq!(self.0.kind, MediaKind::Movie);
        assert_eq!(req.index, 1);
        self.1.software.fetch_add(1, Ordering::Relaxed);
        if !self.1.recover {
            return Err(MediaError::decode(
                &self.0.path,
                "software decoder refused frame",
            ));
        }
        Ok(CpuFrame {
            width: 64,
            height: 64,
            format: bae_media::PixelFormat::Rgba8,
            data: [234, 44, 77, 255].repeat(64 * 64),
            color: ColorInfo::srgb(),
            alpha: AlphaMode::Opaque,
            pixel_aspect: PixelAspect::SQUARE,
        })
    }
    fn decode_gpu(&mut self, req: &FrameRequest, gpu: &MediaGpu) -> Result<GpuFrame, MediaError> {
        let layout = YuvLayout {
            width: 64,
            height: 64,
            bits: 8,
            sub: [2, 2],
        };
        let mut pixels = vec![128; layout.len()];
        if req.index == 1 || self.0.kind == MediaKind::Still {
            pixels[..layout.luma_len()].fill(190);
            if self.1.fault.load(Ordering::Acquire) {
                // A failed copy leaves zeroed blocks. Signal the fault on
                // this decoder thread, without provoking a real driver error.
                pixels[layout.luma_len()..].fill(0);
                if self.1.pressure.load(Ordering::Acquire) {
                    bae_gpu::simulate_out_of_memory();
                } else {
                    bae_gpu::simulate_error();
                }
            }
        }
        gpu.upload_yuv(
            &pixels,
            layout,
            64,
            64,
            &ColorInfo::srgb(),
            PixelAspect::SQUARE,
            Orientation::default(),
            req,
        )
    }
}

#[test]
fn an_unwritten_plane_never_replaces_the_displayed_frame() {
    exercise(MediaKind::Movie, None, false);
}

#[test]
fn the_fifth_rejected_picture_ends_the_wait_even_on_the_first_frame() {
    exercise(MediaKind::Movie, Some(true), false);
    exercise(MediaKind::Movie, Some(false), false);
    exercise(MediaKind::Still, Some(false), false);
}

#[test]
fn memory_pressure_never_marks_a_file_as_broken() {
    // A real allocation refusal also changes the process-wide renderer budget.
    // Isolate it from the other fault-injection tests in this executable.
    const CHILD: &str = "BAE_TEST_FRAME_REFUSAL";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "memory_pressure_never_marks_a_file_as_broken",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    exercise(MediaKind::Still, None, true);
    exercise(MediaKind::Movie, Some(false), true);
}

fn exercise(kind: MediaKind, persistent: Option<bool>, low_memory: bool) {
    let Some(ctx) = bae_gpu::testing::shared_context() else {
        return;
    };
    let failed = Arc::new(AtomicBool::new(true));
    let pressure = Arc::new(AtomicBool::new(low_memory));
    let software = Arc::new(AtomicUsize::new(0));
    let formats = MediaFormats::from_formats([Arc::new(Movie {
        kind,
        fault: failed.clone(),
        pressure: pressure.clone(),
        software: software.clone(),
        recover: persistent == Some(true),
    }) as Arc<dyn MediaFormat>]);
    let library = Arc::new(MediaLibrary::new(
        formats,
        Arc::new(FrameCache::new(1 << 20)),
    ));
    let mut renderer = Renderer::new(ctx.clone());
    renderer.set_media_library(library.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.planes");
    std::fs::write(&path, b"planes").unwrap();
    let p = |s| PrimPath::new(s).unwrap();
    let mut display = |n, shown| {
        let mut comp = RenderComp::new(p("/comps/main"), 64, 64);
        comp.time = FrameRate::FPS_30.frame_to_time(n);
        comp.layers.push(RenderLayer::new(
            p("/comps/main/layers/test"),
            LayerContent::Footage(FootageRef {
                file: Some(path.clone()),
                source_time: comp.time,
                asset: p("/assets/test"),
                name: "test".into(),
                size: Some([64, 64]),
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
        ));
        with_reading(Reading::default(), || {
            renderer.render_frame_output(
                &comp,
                &RenderRequest::default(),
                None,
                OutputAlpha::Straight,
                shown,
            )
        })
        .unwrap()
    };
    let pixels = |out: &OutputTarget| {
        bae_gpu::transfer::read_texture(&ctx, out.view().texture())
            .unwrap()
            .data
    };
    if low_memory {
        // Count requests at the media boundary. The compositor makes several
        // attempts per render and eventually returns its own allocation error.
        let gpu = MediaGpu::new(ctx.clone());
        let time = FrameRate::FPS_30.frame_to_time(1);
        let req = FrameRequest {
            compact: kind == MediaKind::Still,
            ..FrameRequest::new(1)
        };
        let request = || library.frame_at(&path, &Default::default(), &req, time, &gpu);
        for attempt in 1..=20 {
            assert!(
                matches!(request(), Err(MediaError::Canceled)),
                "out of memory on attempt {attempt}"
            );
            assert!(library.open_error(&path, None).is_none());
            assert!(library.unread(&path).is_none());
            assert_eq!(software.load(Ordering::Relaxed), 0);
        }
        pressure.store(false, Ordering::Release);
        if kind == MediaKind::Movie {
            for _ in 1..5 {
                assert!(matches!(request(), Err(MediaError::Canceled)));
                assert!(library.open_error(&path, None).is_none());
                assert_eq!(software.load(Ordering::Relaxed), 0);
            }
            assert!(matches!(request(), Err(MediaError::Reader(_))));
            assert_eq!(software.load(Ordering::Relaxed), 1);
            assert!(library.open_error(&path, None).is_some());
        }
        failed.store(false, Ordering::Release);
        let recovered = request().unwrap();
        assert_eq!(recovered.texture.width(), 64);
        assert!(library.unread(&path).is_none());
        assert!(library.open_error(&path, None).is_none());
        let (f, shown) = display(1, None);
        assert!(!f.incomplete && f.footage_failures.is_empty());
        let next = pixels(&shown);
        assert!(next[0] > 170 && next[1].abs_diff(next[0]) < 3);
        return;
    }
    if let Some(recover) = persistent {
        for attempt in 1..5 {
            let (f, _) = display(1, None);
            assert!(
                f.incomplete && f.footage_failures.is_empty(),
                "attempt {attempt}"
            );
            assert!(library.open_error(&path, None).is_none());
            assert_eq!(software.load(Ordering::Relaxed), 0);
        }
        let (f, target) = display(1, None);
        assert!(
            !f.incomplete,
            "the viewer kept waiting after five rejected frames"
        );
        let data = pixels(&target);
        if recover {
            assert!(f.footage_failures.is_empty());
            assert!(library.open_error(&path, None).is_none());
            assert!(data[0] > 200 && data[1] < 90);
        } else {
            assert_eq!(f.footage_failures.len(), 1);
            assert!(!f.footage_failures[0].missing);
            let why = library
                .open_error(&path, None)
                .expect("Project panel reason");
            assert!(why.contains(&f.footage_failures[0].message));
            assert_ne!(f.footage_failures[0].message, "cancelled");
            assert!(
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 128 && p[1] < 64)
            );
            let (again, _) = display(1, None);
            assert!(!again.incomplete);
        }
        assert_eq!(
            software.load(Ordering::Relaxed),
            usize::from(kind == MediaKind::Movie)
        );
        return;
    }
    let (a, shown) = display(0, None);
    assert!(!a.incomplete && a.footage_failures.is_empty());
    let good = pixels(&shown);
    let (b, shown) = display(1, Some(shown));
    let held = pixels(&shown);
    assert!(
        b.incomplete && held == good,
        "incomplete={}, first pixel {:?} -> {:?}",
        b.incomplete,
        &good[..4],
        &held[..4]
    );
    assert!(b.footage_failures.is_empty() && library.open_error(&path, None).is_none());
    failed.store(false, Ordering::Release);
    let (c, shown) = display(1, Some(shown));
    let next = pixels(&shown);
    assert!(!c.incomplete && c.footage_failures.is_empty());
    assert!(next[0] > good[0] && next[1].abs_diff(next[0]) < 3);
}
