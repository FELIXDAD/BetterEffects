//! Auto-tiling on GPU out-of-memory produces the same pixels as untiled export.

#![cfg(feature = "media")]

use std::sync::Arc;

use bae_model::{FrameRate, PrimPath, Stage, Time, Value};
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::{
    CompEvaluator, LayerContent, RenderComp, RenderError, RenderLayer, RenderRequest, Renderer,
    testing,
};

const RATE: FrameRate = FrameRate::FPS_30;

/// Synthetic 1024×1024 composition (large enough to subdivide into 512 px tiles).
struct LargeSyntheticShot {
    refuse_textures_once: bool,
}

impl CompEvaluator for LargeSyntheticShot {
    fn evaluate(
        &mut self,
        _: &Stage,
        comp: &PrimPath,
        time: Time,
    ) -> Result<RenderComp, RenderError> {
        if self.refuse_textures_once {
            self.refuse_textures_once = false;
            // Refuse enough times to exhaust single-frame retries and trigger
            // automatic tiled fallback.
            testing::refuse_textures(8);
        }
        let mut c = RenderComp::new(comp.clone(), 1024, 1024);
        let mk = |name: &str, color: [f32; 4], w: u32, h: u32, pos: [f64; 2]| {
            let path = PrimPath::new(&format!("/comps/shot/layers/{name}")).unwrap();
            let mut layer = RenderLayer::new(
                path,
                LayerContent::Solid {
                    color,
                    width: w,
                    height: h,
                },
            );
            layer.transform.translation.x = pos[0];
            layer.transform.translation.y = pos[1];
            layer.time = time;
            layer
        };
        c.layers = vec![
            mk("top_right", [0.9, 0.2, 0.3, 1.0], 512, 512, [512.0, 0.0]),
            mk("bottom_left", [0.1, 0.7, 0.4, 1.0], 512, 512, [0.0, 512.0]),
            mk("center", [0.2, 0.4, 0.9, 0.6], 640, 640, [192.0, 192.0]),
            mk("bg", [0.15, 0.15, 0.2, 1.0], 1024, 1024, [0.0, 0.0]),
        ];
        c.time = time;
        Ok(c)
    }

    fn attribute(&mut self, _: &Stage, _: &PrimPath, _: &str, _: Time) -> Option<Value> {
        None
    }
}

#[test]
fn auto_tile_fallback_matches_untiled_pixels() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let times = [(Some(0), Time::ZERO)];
    let comp = PrimPath::new("/comps/shot").unwrap();
    let stage = Stage::new();

    // Reference untiled export.
    let mut renderer = Renderer::new(Arc::clone(&gpu));
    let ref_path = dir.path().join("ref.png");
    let ref_settings = ExportSettings::new(ExportFormat::Png, &ref_path);
    export_frames(
        &mut renderer,
        &mut LargeSyntheticShot {
            refuse_textures_once: false,
        },
        &ExportJob {
            stage: &stage,
            comp: &comp,
            times: &times,
            rate: RATE,
            request: &RenderRequest::default(),
            settings: &ref_settings,
            encoders: None,
            preview: None,
        },
        None,
        &mut |_| {},
    )
    .unwrap();

    // Export with simulated GPU OOM on full-frame render -> must fall back to
    // tiled rendering and produce identical pixels.
    let mut renderer_tiled = Renderer::new(gpu);
    let tiled_path = dir.path().join("tiled.png");
    let mut tiled_settings = ExportSettings::new(ExportFormat::Png, &tiled_path);
    tiled_settings.auto_tile_by_vram = true;
    let res = export_frames(
        &mut renderer_tiled,
        &mut LargeSyntheticShot {
            refuse_textures_once: true,
        },
        &ExportJob {
            stage: &stage,
            comp: &comp,
            times: &times,
            rate: RATE,
            request: &RenderRequest::default(),
            settings: &tiled_settings,
            encoders: None,
            preview: None,
        },
        None,
        &mut |_| {},
    );
    testing::refuse_textures(0);
    res.expect("auto-tiled export should recover from GPU OOM");

    let ref_bytes = std::fs::read(&ref_path).unwrap();
    let tiled_bytes = std::fs::read(&tiled_path).unwrap();
    assert_eq!(
        ref_bytes, tiled_bytes,
        "stitched tiled frame must match untiled frame"
    );
}
