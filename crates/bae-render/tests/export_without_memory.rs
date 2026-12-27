//! A frame of an export the graphics card has no memory for is drawn again, or the export
//! stops and says which: the picture of another frame is never written in its place.

#![cfg(feature = "media")]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bae_model::{FrameRate, PrimPath, Stage, Time, Value};
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::source::{SourceProvider, SourceRequest};
use bae_render::{
    CompEvaluator, CustomContent, EncodeContext, GpuImage, LayerContent, LayerSource, RenderComp,
    RenderError, RenderLayer, RenderRequest, Renderer, testing,
};

const RATE: FrameRate = FrameRate::FPS_30;
/// The frame there is no memory for.
const SHORT: i64 = 2;

/// Colour bars; drawing them for frame [`SHORT`] is refused so many times.
struct Bars(Arc<AtomicU32>);

impl LayerSource for Bars {
    fn size(&self) -> [u32; 2] {
        [16, 16]
    }

    fn content_hash(&self, time: Time) -> u64 {
        time.0 as u64
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        request: &SourceRequest,
    ) -> Result<GpuImage, RenderError> {
        let less = |n: u32| n.checked_sub(1);
        if request.time == RATE.frame_to_time(SHORT)
            && (self.0)
                .try_update(Ordering::Relaxed, Ordering::Relaxed, less)
                .is_ok()
        {
            bae_gpu::simulate_out_of_memory();
        }
        bae_render::bars::ColorBars::new([16, 16], None).render(ctx, request)
    }
}

struct Provider(Arc<AtomicU32>);

impl SourceProvider for Provider {
    fn id(&self) -> &str {
        "test.bars"
    }

    fn source(&self, _: &CustomContent) -> Result<Arc<dyn LayerSource>, RenderError> {
        Ok(Arc::new(Bars(self.0.clone())))
    }
}

/// The bars on another colour each frame. From frame [`SHORT`] on, reading so many back is
/// refused.
struct Shot(u32);

impl CompEvaluator for Shot {
    fn evaluate(
        &mut self,
        _: &Stage,
        comp: &PrimPath,
        time: Time,
    ) -> Result<RenderComp, RenderError> {
        if time == RATE.frame_to_time(SHORT) {
            testing::refuse_output(std::mem::take(&mut self.0));
        }
        let mut c = RenderComp::new(comp.clone(), 24, 16);
        let layer = |name: &str, content| {
            let path = PrimPath::new(&format!("/comps/shot/layers/{name}")).unwrap();
            let mut layer = RenderLayer::new(path, content);
            layer.time = time;
            layer
        };
        c.layers = vec![
            layer(
                "bars",
                LayerContent::Custom(CustomContent {
                    provider: "test.bars".into(),
                    prim: PrimPath::new("/assets/bars").unwrap(),
                    size: Some([16, 16]),
                    hash: 1,
                    data: Arc::new(()),
                }),
            ),
            layer(
                "solid",
                LayerContent::Solid {
                    color: [RATE.time_to_frame(time) as f32 / 8.0, 0.5, 0.0, 1.0],
                    width: 24,
                    height: 16,
                },
            ),
        ];
        c.time = time;
        Ok(c)
    }

    fn attribute(&mut self, _: &Stage, _: &PrimPath, _: &str, _: Time) -> Option<Value> {
        None
    }
}

/// What is in the folder, by name.
type Files = BTreeMap<String, Vec<u8>>;

/// Exports six frames, and what is in the folder then.
fn export(drawing: u32, output: u32) -> Option<(Result<(), String>, Files)> {
    let gpu = bae_gpu::testing::shared_context()?;
    let dir = tempfile::tempdir().unwrap();
    let times: Vec<_> = (0..6).map(|f| (Some(f), RATE.frame_to_time(f))).collect();
    let mut renderer = Renderer::new(gpu);
    renderer
        .providers_mut()
        .register(Arc::new(Provider(Arc::new(AtomicU32::new(drawing)))));
    let done = export_frames(
        &mut renderer,
        &mut Shot(output),
        &ExportJob {
            stage: &Stage::new(),
            comp: &PrimPath::new("/comps/shot").unwrap(),
            times: &times,
            rate: RATE,
            request: &RenderRequest::default(),
            settings: &ExportSettings::new(ExportFormat::Png, dir.path().join("f_####.png")),
            encoders: None,
            preview: None,
        },
        None,
        &mut |_| {},
    );
    testing::refuse_output(0);
    let files = std::fs::read_dir(dir.path()).unwrap().map(|file| {
        let file = file.unwrap();
        let bytes = std::fs::read(file.path()).unwrap();
        (file.file_name().into_string().unwrap(), bytes)
    });
    Some((done.map(drop).map_err(|e| e.to_string()), files.collect()))
}

#[test]
fn an_export_never_writes_another_frame_in_place_of_one_there_is_no_memory_for() {
    let Some((done, right)) = export(0, 0) else {
        return;
    };
    done.unwrap();
    assert_eq!(right.len(), 6);
    let pictures: std::collections::BTreeSet<_> = right.values().collect();
    assert_eq!(pictures.len(), 6, "each frame is another picture");

    // Refused once, while it is drawn or as it is read back: drawn all the same.
    for (drawing, output) in [(1, 0), (0, 1)] {
        let (done, files) = export(drawing, output).unwrap();
        done.unwrap();
        assert!(files == right, "refused {drawing} and {output} times");
    }

    // Refused for good: it stops there and says so, and what it wrote is right.
    for (drawing, output) in [(u32::MAX, 0), (0, u32::MAX)] {
        let (done, files) = export(drawing, output).unwrap();
        let error = done.unwrap_err();
        assert!(
            error.contains(&format!("frame {SHORT}")) && error.contains("too little free memory"),
            "{error}"
        );
        assert!(files.len() <= SHORT as usize, "{:?}", files.keys());
        for (name, bytes) in files {
            assert!(right[&name] == bytes, "{name}");
        }
    }
}
