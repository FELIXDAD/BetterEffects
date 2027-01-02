//! A decoder can return a texture even if one of its uploads failed. No
//! incomplete picture should become the next displayed or cached frame.
#![cfg(feature = "media")]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

struct Movie(Arc<AtomicBool>);
struct Decoder(MediaInfo, Arc<AtomicBool>);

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
            kind: MediaKind::Movie,
            format: self.id().into(),
            video: Some(VideoInfo {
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
        Ok(Box::new(Decoder(info, self.0.clone())))
    }
}

impl MediaSource for Decoder {
    fn info(&self) -> &MediaInfo {
        &self.0
    }
    fn decode_cpu(&mut self, _: &FrameRequest) -> Result<CpuFrame, MediaError> {
        unreachable!("GPU source")
    }
    fn decode_gpu(&mut self, req: &FrameRequest, gpu: &MediaGpu) -> Result<GpuFrame, MediaError> {
        let layout = YuvLayout {
            width: 64,
            height: 64,
            bits: 8,
            sub: [2, 2],
        };
        let mut pixels = vec![128; layout.len()];
        if req.index == 1 {
            pixels[..layout.luma_len()].fill(190);
            if self.1.load(Ordering::Acquire) {
                // A failed copy leaves zeroed blocks. Signal the fault on
                // this decoder thread, without provoking a real driver error.
                pixels[layout.luma_len()..].fill(0);
                bae_gpu::simulate_error();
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
    let Some(ctx) = bae_gpu::testing::shared_context() else {
        return;
    };
    let failed = Arc::new(AtomicBool::new(true));
    let formats =
        MediaFormats::from_formats([Arc::new(Movie(failed.clone())) as Arc<dyn MediaFormat>]);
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
