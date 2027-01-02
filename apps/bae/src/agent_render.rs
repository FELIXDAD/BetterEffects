//! Real frames for agents (`render_frame`, `render_contact_sheet`): the
//! compositor (`bae-render`) behind `bae-agent`'s [`FrameRenderer`].
//!
//! The MCP server takes a snapshot of the stage in its host job (on the app's
//! UI thread that is all it does) and renders here on the agent's connection
//! thread, with a renderer of its own on the shared GPU context like the
//! Render Queue's worker. The compositor's pipelines are shared per GPU and
//! compiled by the startup warm-up; [`GpuFrames`] is a warm-up task too, so the
//! read-back conversion is compiled in the background before an agent asks.

use std::sync::{Arc, Mutex, MutexGuard};

use bae_agent::{FrameRenderer, FrameRequest, RenderError, RgbaImage};
use bae_app::Registry;
use bae_gpu::{GpuContext, GpuContextDescriptor};
use bae_model::{FrameRate, Stage, Time};
use bae_render::eval::EvaluatorFrames;
use bae_render::{
    AnimEvaluator, CompEvaluator as _, Effect, OutputAlpha, RenderPurpose, RenderRequest, Renderer,
    RendererConfig, Resolution, SourceProvider,
};

/// Where the GPU comes from.
enum Gpu {
    /// The app's: set by the warm-up once the window has a device.
    App(Option<Arc<GpuContext>>),
    /// `bae mcp`: a headless device made at the first render.
    Headless(GpuContextDescriptor),
    /// The one it made: nobody else replaces it once it is lost.
    Own(Arc<GpuContext>),
}

/// Renders comp frames for agents on the GPU.
pub struct GpuFrames {
    gpu: Mutex<Gpu>,
    sources: Arc<Registry<dyn SourceProvider>>,
    effects: Arc<Registry<dyn Effect>>,
    media: Option<Arc<bae_media::MediaLibrary>>,
    assets: Mutex<Option<bae_render::AssetFiles>>,
    /// The desktop app: where the open project is, whose footage may be found beside it
    /// or in it only.
    place: Option<bae_ui::files::ProjectFile>,
    prefs: Option<Arc<bae_prefs::PrefsStore>>,
    /// Kept between calls (texture pools, frame-independent caches); one render
    /// at a time.
    cached: Mutex<Option<Cached>>,
}

struct Cached {
    gpu: Arc<GpuContext>,
    sources: u64,
    renderer: Renderer,
    evaluator: AnimEvaluator,
    /// What the evaluator was made for.
    seen: Option<Seen>,
}

#[derive(Clone, PartialEq, Eq)]
struct Seen {
    revision: u64,
    project: Option<std::path::PathBuf>,
    /// [`bae_media::MediaLibrary::generation`]: files were found, changed or can be read.
    files: u64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

impl GpuFrames {
    /// For the desktop app: the GPU arrives with the window ([`bae_gpu::WarmUp`]).
    pub fn for_app(app: &bae_app::App, prefs: Arc<bae_prefs::PrefsStore>) -> Self {
        GpuFrames {
            place: app.resource::<bae_ui::files::ProjectFile>().cloned(),
            ..Self::new(app, Gpu::App(None), Some(prefs))
        }
    }

    /// For `bae mcp`: a headless GPU made when the first frame is asked for;
    /// footage of `project` is found next to it (or in its `.baez`).
    pub fn headless(app: &bae_app::App, project: &bae_model::Project) -> Self {
        let desc = app
            .resource::<GpuContextDescriptor>()
            .cloned()
            .unwrap_or_default();
        let frames = Self::new(app, Gpu::Headless(desc), None);
        frames.set_project(project);
        frames
    }

    /// On `gpu`, for tests.
    #[cfg(test)]
    pub fn on(app: &bae_app::App, gpu: Arc<GpuContext>) -> Self {
        Self::new(app, Gpu::App(Some(gpu)), None)
    }

    /// `project` is the open one, or in another place.
    pub fn set_project(&self, project: &bae_model::Project) {
        let assets = bae_render::AssetFiles::for_project(project)
            .inspect_err(|e| tracing::warn!("footage of the project not found: {e}"))
            .ok();
        *lock(&self.assets) = assets;
        // (Its revisions are counted anew.)
        *lock(&self.cached) = None;
    }

    fn new(app: &bae_app::App, gpu: Gpu, prefs: Option<Arc<bae_prefs::PrefsStore>>) -> Self {
        GpuFrames {
            gpu: Mutex::new(gpu),
            sources: app
                .get_registry::<dyn SourceProvider>()
                .unwrap_or_else(|| Arc::new(Registry::default())),
            effects: app
                .get_registry::<dyn Effect>()
                .unwrap_or_else(|| Arc::new(Registry::default())),
            media: app.resource::<Arc<bae_media::MediaLibrary>>().cloned(),
            assets: Mutex::default(),
            place: None,
            prefs,
            cached: Mutex::new(None),
        }
    }

    /// The app's GPU (the window's device, again after a device loss).
    pub fn set_gpu(&self, gpu: Arc<GpuContext>) {
        let mut slot = lock(&self.gpu);
        if matches!(*slot, Gpu::App(_)) {
            *slot = Gpu::App(Some(gpu));
        }
    }

    /// The GPU frames are drawn on, made now when there is none yet or, without a
    /// window, the last one was lost.
    pub fn gpu(&self) -> Result<Arc<GpuContext>, RenderError> {
        let mut gpu = lock(&self.gpu);
        match &mut *gpu {
            Gpu::App(Some(gpu)) => Ok(gpu.clone()),
            Gpu::App(None) => Err(RenderError::Unsupported(
                "BAE has no GPU yet (its window is not open); try again".into(),
            )),
            Gpu::Headless(desc) => {
                let made = GpuContext::new_headless(desc.clone())
                    .map_err(|e| RenderError::Unsupported(format!("no GPU: {e}")))?;
                *gpu = Gpu::Own(made.clone());
                Ok(made)
            }
            Gpu::Own(own) => {
                if own.is_lost() {
                    let info = own.lost_info().map(|i| i.message).unwrap_or_default();
                    tracing::warn!("GPU device lost ({info}); making another");
                    *own = own
                        .recreate()
                        .map_err(|e| RenderError::Unsupported(format!("no GPU: {e}")))?;
                }
                Ok(own.clone())
            }
        }
    }

    fn evaluator(&self) -> AnimEvaluator {
        let evaluator = AnimEvaluator::new(None);
        match &*lock(&self.assets) {
            Some(assets) => evaluator.with_assets(assets.clone()),
            None => evaluator,
        }
    }

    /// The renderer for `gpu`, made again after a device change or when layer
    /// sources were added.
    fn cached<'a>(
        &self,
        slot: &'a mut Option<Cached>,
        gpu: Arc<GpuContext>,
        revision: u64,
    ) -> &'a mut Cached {
        let sources = self.sources.generation();
        if slot
            .as_ref()
            .is_none_or(|c| !Arc::ptr_eq(&c.gpu, &gpu) || c.sources != sources)
        {
            let mut renderer = Renderer::with_config(
                gpu.clone(),
                RendererConfig {
                    // Agents ask for scattered frames: nothing to reuse.
                    frame_cache_bytes: 0,
                    ..RendererConfig::default()
                },
            );
            // In the app the UI keeps getting the GPU first.
            renderer.yield_to_ui(true);
            for e in self.sources.snapshot().iter() {
                renderer.providers_mut().register(e.item().clone());
            }
            if let Some(media) = &self.media {
                renderer.set_media_library(media.clone());
            }
            *slot = Some(Cached {
                gpu,
                sources,
                renderer,
                evaluator: AnimEvaluator::new(None),
                seen: None,
            });
        }
        let cached = slot.as_mut().expect("made above");
        // MCP snapshots have no shared event stream. Compiled comps are
        // reusable only within one snapshot (e.g. a contact sheet).
        let seen = Seen {
            revision,
            project: self.place.as_ref().and_then(|place| place.get()),
            files: cached.renderer.media_library().generation(),
        };
        let before = cached.seen.as_ref();
        if before != Some(&seen) {
            if self.place.is_some() && before.is_none_or(|b| b.project != seen.project) {
                let assets = bae_render::AssetFiles::open(seen.project.as_deref());
                *lock(&self.assets) = Some(assets);
            }
            cached.evaluator = self.evaluator();
            cached.seen = Some(seen);
        }
        cached
    }

    fn draw(
        &self,
        stage: &Stage,
        req: &FrameRequest,
    ) -> Result<RgbaImage, bae_render::RenderError> {
        let image = self.draw_frame(stage, req, false)?;
        let row = image.width as usize * 4;
        if image.bytes_per_row as usize != row || image.data.len() < row * image.height as usize {
            return Err(bae_render::RenderError::Other(format!(
                "unexpected read-back layout ({:?})",
                image.format
            )));
        }
        let pixels = image.data[..row * image.height as usize].to_vec();
        let rgba = RgbaImage {
            width: image.width,
            height: image.height,
            pixels,
        };
        Ok(rgba.resized(req.width, req.height))
    }

    fn draw_frame(
        &self,
        stage: &Stage,
        req: &FrameRequest,
        working_pixels: bool,
    ) -> Result<bae_gpu::transfer::ImageData, bae_render::RenderError> {
        let gpu = self
            .gpu()
            .map_err(|e| bae_render::RenderError::Other(e.to_string()))?;
        let info = bae_motion::query::comp_info(stage, &req.comp)
            .ok_or_else(|| bae_render::RenderError::Other(format!("{} is not a Comp", req.comp)))?;
        let mut slot = lock(&self.cached);
        let Cached {
            renderer,
            evaluator,
            ..
        } = self.cached(&mut slot, gpu, stage.revision());
        renderer.sync_effects(&self.effects);
        // The smallest AE resolution at least as large as the asked size; the
        // rest is scaled on the CPU.
        let factor = (info.width / req.width.max(1))
            .min(info.height / req.height.max(1))
            .max(1);
        let request = RenderRequest {
            resolution: Resolution::Custom(factor),
            purpose: RenderPurpose::Final,
            depth: bae_render::BitDepth::of_bits(bae_motion::project_settings::bit_depth(stage)),
            ..RenderRequest::default()
        };
        let samples = Arc::new(bae_anim::ImageSamples::new());
        evaluator.set_image_samples(Some(samples.clone()));
        let rendered = bae_gpu::drawn_whole(|| {
            samples.clear();
            let mut rc = evaluator.evaluate(stage, &req.comp, req.time)?;
            for _ in 0..bae_anim::SAMPLE_ROUNDS {
                if !samples.has_requests() {
                    break;
                }
                let mut frames = EvaluatorFrames {
                    stage,
                    evaluator: &mut *evaluator,
                };
                renderer.read_samples(&samples, &rc, &request, Some(&mut frames))?;
                renderer.wait_samples(&samples)?;
                rc = evaluator.evaluate(stage, &req.comp, req.time)?;
            }
            let mut frames = EvaluatorFrames {
                stage,
                evaluator: &mut *evaluator,
            };
            let frame = renderer.render_frame_with(&rc, &request, Some(&mut frames))?;
            if working_pixels {
                // Compare native working pixels before display conversion or
                // quantization. Equal 8-bit previews can hide a float mismatch.
                if let Some(error) = frame.footage_failures.iter().find(|f| !f.missing) {
                    return Err(bae_render::RenderError::Other(format!(
                        "{} — {}",
                        error.file, error.message
                    )));
                }
                if let Some(error) = frame.undrawn_text.first() {
                    return Err(bae_render::RenderError::Other(error.warning()));
                }
                if frame.incomplete
                    || frame.retry_effect
                    || !frame.effect_failures.is_empty()
                    || !frame.effect_shortages.is_empty()
                {
                    return Err(bae_render::RenderError::Other(format!(
                        "{}: incomplete frame",
                        req.comp
                    )));
                }
                return Ok(bae_gpu::transfer::read_texture(
                    renderer.gpu(),
                    &frame.image.texture,
                )?);
            }
            // Over the comp's background colour, as the Composition panel shows
            // it, in the working space's own curve (a linearized project's
            // linear buffers encoded, as AE's render queue writes them).
            let [r, g, b, _] = rc.background;
            // With OCIO, whose working space is mostly light: through the display and view of the
            // project, as the panel.
            let view = bae_motion::project_settings::display_color_space(stage);
            let shown = bae_render::export::output_color_in(stage, false, &view);
            renderer.set_display_transform(shown.as_ref());
            renderer.read_rgba8(&frame, OutputAlpha::Over([r, g, b]))
        });
        evaluator.set_image_samples(None);
        let _ = evaluator.take_warnings();
        // (The next one comes when it comes.)
        renderer.rest();
        rendered
    }
}

/// Independent evaluators, media libraries and caches on the same GPU. No
/// frames or source textures are shared between the two sides of the test.
struct PackageFrames {
    sources: Arc<Registry<dyn SourceProvider>>,
    effects: Arc<Registry<dyn Effect>>,
}

pub(crate) fn install_package_check(app: &mut bae_app::AppBuilder) {
    bae_package::pack::install_frame_check(Arc::new(PackageFrames {
        sources: app.registry(),
        effects: app.registry(),
    }));
}

impl bae_package::pack::FrameCheck for PackageFrames {
    fn check(
        &self,
        source: &bae_package::PackSource<'_>,
        packed: &bae_package::PackSource<'_>,
        comps: &[bae_model::PrimPath],
    ) -> Result<(), bae_package::PackageError> {
        use bae_package::PackageError;
        if comps.is_empty() {
            return Ok(());
        }
        bae_text::read_font_names();
        let frames = |gpu, assets| GpuFrames {
            gpu: Mutex::new(gpu),
            sources: self.sources.clone(),
            effects: self.effects.clone(),
            media: None,
            assets: Mutex::new(Some(assets)),
            place: None,
            prefs: None,
            cached: Mutex::new(None),
        };
        let before = frames(
            Gpu::Headless(Default::default()),
            bae_render::AssetFiles::open(source.location),
        );
        let gpu = before
            .gpu()
            .map_err(|e| PackageError::Unsupported(e.to_string()))?;
        let mut files = bae_render::AssetFiles::open(packed.location);
        files.restrict_to_package();
        let after = frames(Gpu::Own(gpu), files);
        for comp in comps {
            let info = bae_motion::query::comp_info(source.stage, comp)
                .ok_or_else(|| PackageError::Unsupported(comp.to_string()))?;
            let count = info.frame_count();
            let mut last = None;
            for frame in [0, count / 2, count - 1] {
                if last == Some(frame) {
                    continue;
                }
                last = Some(frame);
                if source
                    .cancel
                    .is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire))
                {
                    return Err(PackageError::Cancelled);
                }
                let request = FrameRequest {
                    comp: comp.clone(),
                    frame,
                    time: info.frame_rate.frame_to_time(frame),
                    width: info.width,
                    height: info.height,
                    frame_count: count,
                };
                let read = |frames: &GpuFrames, stage: &Stage| {
                    frames
                        .draw_frame(stage, &request, true)
                        .map_err(|e| PackageError::Unsupported(format!("{comp} [{frame}] {e}")))
                };
                let a = read(&before, source.stage)?;
                let b = read(&after, packed.stage)?;
                if (a.format, a.width, a.height) != (b.format, b.width, b.height)
                    || a.width < info.width
                    || a.height < info.height
                {
                    return Err(PackageError::Unsupported(format!(
                        "{comp} [{frame}] {}×{} / {}×{}",
                        a.width, a.height, b.width, b.height
                    )));
                }
                if a.data != b.data {
                    let i = a
                        .data
                        .iter()
                        .zip(&b.data)
                        .position(|(x, y)| x != y)
                        .unwrap_or_default()
                        / (a.bytes_per_row / a.width.max(1)).max(1) as usize;
                    let width = a.width.max(1) as usize;
                    return Err(PackageError::Unsupported(format!(
                        "{comp} [{frame}] RGBA ({},{})",
                        i % width,
                        i / width
                    )));
                }
            }
        }
        Ok(())
    }
}

impl FrameRenderer for GpuFrames {
    fn render(&self, stage: &Stage, req: &FrameRequest) -> Result<RgbaImage, RenderError> {
        // An agent gets no text in another font because the fonts are still looked for.
        bae_text::read_font_names();
        self.draw(stage, req)
            .map_err(|e| RenderError::Failed(e.to_string()))
    }

    fn off_thread(&self) -> bool {
        true
    }
}

impl bae_gpu::WarmUp for GpuFrames {
    fn name(&self) -> &str {
        "agent frames"
    }

    /// After everything the user touches first.
    fn priority(&self) -> u8 {
        90
    }

    fn waits(&self) -> bool {
        true
    }

    fn run(&self, gpu: &Arc<GpuContext>) -> Result<(), String> {
        self.set_gpu(gpu.clone());
        let enabled = self
            .prefs
            .as_ref()
            .is_some_and(|p| p.current().bool(bae_prefs::keys::AGENT_MCP_ENDPOINT));
        if !enabled {
            return Ok(());
        }
        // One tiny frame: compiles the 8-bit read-back conversion.
        let (stage, comp) = warm_scene().map_err(|e| e.to_string())?;
        let req = FrameRequest {
            comp,
            frame: 0,
            time: Time::ZERO,
            width: 16,
            height: 16,
            frame_count: 1,
        };
        self.draw(&stage, &req)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// A 16×16 comp with one solid.
fn warm_scene() -> Result<(Stage, bae_model::PrimPath), bae_render::RenderError> {
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let comp = scene.comp(
        "warm",
        16,
        16,
        FrameRate::new(30, 1),
        Time::from_seconds(1.0),
    )?;
    scene.solid_layer(&comp, "solid", [1.0, 0.5, 0.0, 1.0], [8, 8], [4.0, 4.0])?;
    Ok((scene.into_stage(), comp))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercise the verifier on three different frames. A corrupted copy
    /// that agrees at the endpoints must fail at the middle frame.
    #[test]
    #[ignore = "requires a headless GPU device"]
    fn verify_moved_package_and_detect_middle_frame_difference() {
        use bae_model::Value;
        use bae_package::pack::FrameCheck;
        use bae_package::{PackSource, pack};
        let temp = tempfile::tempdir().unwrap();
        let image = temp.path().join("蓝.png");
        bae_render::png_out::write_rgba8(
            &image,
            &bae_gpu::transfer::ImageData {
                width: 8,
                height: 8,
                format: bae_gpu::wgpu::TextureFormat::Rgba8Unorm,
                bytes_per_row: 32,
                data: [0, 0, 255, 255].repeat(64),
            },
        )
        .unwrap();
        let rate = FrameRate::new(24, 1);
        let make = |middle: f64| {
            let mut scene = bae_render::fixture::SceneBuilder::new();
            let comp = scene
                .comp("film", 32, 16, rate, rate.frame_to_time(3))
                .unwrap();
            let asset = scene
                .footage_asset("plate", &image, None, Some([8, 8]))
                .unwrap();
            let layer = scene
                .layer(&comp, "plate", "footage", Some(&asset))
                .unwrap();
            scene
                .set(
                    &layer,
                    "transform:anchor_point",
                    Value::Vec3([4.0, 4.0, 0.0]),
                )
                .unwrap();
            for (index, x) in [5.0, middle, 27.0].into_iter().enumerate() {
                scene
                    .key(
                        &layer,
                        "transform:position",
                        rate.frame_to_time(index as i64),
                        Value::Vec3([x, 8.0, 0.0]),
                    )
                    .unwrap();
            }
            (scene.into_stage(), comp)
        };
        let (stage, comp) = make(16.0);
        let (changed, _) = make(7.0);
        let archive = temp.path().join("check.baez");
        let source = PackSource::stage(&stage, None);
        pack(&source, &archive, &Default::default(), Default::default()).unwrap();
        let project = bae_model::Project::open_isolated(&archive, None).unwrap();
        let packed = PackSource::project(&project);
        let check = PackageFrames {
            sources: Arc::default(),
            effects: Arc::default(),
        };
        check
            .check(&source, &packed, std::slice::from_ref(&comp))
            .unwrap();
        let error = check
            .check(
                &PackSource::stage(&changed, None),
                &packed,
                std::slice::from_ref(&comp),
            )
            .unwrap_err();
        assert!(error.to_string().contains("[1]"), "{error}");
        let frames = GpuFrames::headless(&bae_app::AppBuilder::new().build(), &project);
        std::fs::rename(image, temp.path().join("offline")).unwrap();
        for (frame, x) in [5, 16, 27].into_iter().enumerate() {
            let req = FrameRequest {
                comp: comp.clone(),
                frame: frame as i64,
                time: rate.frame_to_time(frame as i64),
                width: 32,
                height: 16,
                frame_count: 3,
            };
            assert_eq!(
                frames.render(&project.stage, &req).unwrap().pixel(x, 8),
                [0, 0, 255, 255]
            );
        }
    }

    /// Keep a full copy for each project in the ring as the reference, then
    /// take the entire source tree offline. All three plates share a leaf name.
    #[test]
    #[ignore = "requires a headless GPU device"]
    fn moved_ring_renders_each_project_from_its_own_plate() {
        use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Value};
        use bae_package::{PackOptions, PackSource, PackageReader, pack};
        use std::{fs, io::Write};

        let mut builder = bae_app::AppBuilder::new();
        builder
            .add_module(bae_platform::PlatformModule)
            .add_module(crate::pack_cli::PackCliModule);
        let app = builder.build();
        let temp = tempfile::tempdir().unwrap();
        let sources = temp.path().join("链");
        let archive = temp.path().join("all.baez");
        let rate = FrameRate::new(24, 1);
        let ring = [
            ("A", "B", [255, 0, 0, 255]),
            ("B", "C", [0, 255, 0, 255]),
            ("C", "A", [0, 0, 255, 255]),
        ];
        for (id, next, rgba) in ring {
            let folder = sources.join(id);
            fs::create_dir_all(&folder).unwrap();
            let picture = folder.join("图.png");
            bae_render::png_out::write_rgba8(
                &picture,
                &bae_gpu::transfer::ImageData {
                    width: 8,
                    height: 8,
                    format: bae_gpu::wgpu::TextureFormat::Rgba8Unorm,
                    bytes_per_row: 32,
                    data: rgba.repeat(64),
                },
            )
            .unwrap();
            let mut scene = bae_render::fixture::SceneBuilder::new();
            let comp = scene
                .comp("film", 32, 16, rate, rate.frame_to_time(3))
                .unwrap();
            let asset = scene
                .footage_asset("plate", &picture, None, Some([8, 8]))
                .unwrap();
            let layer = scene
                .layer(&comp, "plate", "footage", Some(&asset))
                .unwrap();
            scene
                .set(
                    &layer,
                    "transform:anchor_point",
                    Value::Vec3([4.0, 4.0, 0.0]),
                )
                .unwrap();
            for (i, x) in [5.0, 16.0, 27.0].into_iter().enumerate() {
                scene
                    .key(
                        &layer,
                        "transform:position",
                        rate.frame_to_time(i as i64),
                        Value::Vec3([x, 8.0, 0.0]),
                    )
                    .unwrap();
            }
            scene.prim("/link", "Folder").unwrap();
            let extra = scene.prim("/links", "Folder").unwrap();
            if id == "A" {
                let proxy = folder.join("proxy.png");
                fs::copy(&picture, &proxy).unwrap();
                scene
                    .footage_asset("plate/proxy", &proxy, None, Some([8, 8]))
                    .unwrap();
                let csv = folder.join("表.csv");
                fs::write(&csv, "a,b\n1,2").unwrap();
                scene.footage_asset("csv", &csv, None, None).unwrap();
                scene
                    .expression(
                        &extra,
                        "lookup",
                        r#"footage("表.csv").width + footage("图" + ext).height"#,
                    )
                    .unwrap();
                let frame = folder.join("fill_0001.png");
                fs::copy(&picture, &frame).unwrap();
                fs::copy(&picture, folder.join("fill_0003.png")).unwrap();
                let sequence = scene
                    .footage_asset("fill", &frame, None, Some([8, 8]))
                    .unwrap();
                scene
                    .set(&sequence, "kind", Value::Enum("sequence".into()))
                    .unwrap();
                scene
                    .set(
                        &sequence,
                        "sequence:pattern",
                        Value::String("fill_####.png".into()),
                    )
                    .unwrap();
                scene
                    .set(
                        &extra,
                        "roto:path",
                        Value::String("//offline.invalid/data/rotoscope.dat".into()),
                    )
                    .unwrap();
            }
            if id == "C" {
                let link = folder.join("edit.prproj");
                let lut = folder.join("look.cube");
                fs::write(&lut, b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
                let mut gzip =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                write!(
                    gzip,
                    "<PremiereData><FilePath>{}</FilePath></PremiereData>",
                    bae_model::asset::to_slash(&lut)
                )
                .unwrap();
                fs::write(&link, gzip.finish().unwrap()).unwrap();
                scene
                    .set(
                        &extra,
                        "edit_file",
                        Value::String(bae_model::asset::to_slash(&link)),
                    )
                    .unwrap();
            }
            let mut stage = scene.into_stage();
            CommandRegistry::with_builtins().execute(&mut stage,&AuthorId::system(),"prim.set_references",serde_json::json!({"path":"/link","references":[{"project":format!("../{next}.bae"),"prim":"/comps/film"}]})).unwrap();
            Project::from_stage(stage)
                .save_as(sources.join(format!("{id}.bae")))
                .unwrap();
        }

        let comp = PrimPath::new("/comps/film").unwrap();
        let render = |project: &Project, stage: &Stage, color: [u8; 4]| {
            let frames = GpuFrames::headless(&app, project);
            [5, 16, 27]
                .into_iter()
                .enumerate()
                .map(|(i, x)| {
                    let req = FrameRequest {
                        comp: comp.clone(),
                        frame: i as i64,
                        time: rate.frame_to_time(i as i64),
                        width: 32,
                        height: 16,
                        frame_count: 3,
                    };
                    let image = frames.render(stage, &req).unwrap();
                    assert_eq!(image.pixel(x, 8), color);
                    image
                })
                .collect::<Vec<_>>()
        };
        let expected = ring.map(|(id, _, color)| {
            let project = Project::open(sources.join(format!("{id}.bae"))).unwrap();
            render(&project, &project.stage, color)
        });
        let root = Project::open(sources.join("A.bae")).unwrap();
        let input = PackSource::project(&root);
        let mut options = PackOptions {
            include_unused: false,
            reduce: true,
            ..Default::default()
        };
        assert!(pack(&input, &archive, &options, Default::default()).is_err());
        assert!(!archive.exists());
        options.fail_on_missing = false;
        let report = pack(&input, &archive, &options, Default::default()).unwrap();
        assert_eq!(report.stats.missing, 2, "{:?}", report.warnings);
        fs::rename(&sources, temp.path().join("gone")).unwrap();
        let reader = PackageReader::open(&archive).unwrap();
        for leaf in [
            "proxy.png",
            "表.csv",
            "look.cube",
            "edit.prproj",
            "fill_0001.png",
            "fill_0003.png",
        ] {
            assert!(
                reader.entries().any(|entry| entry.name.ends_with(leaf)),
                "{leaf}"
            );
        }
        let moved = Project::open_isolated(&archive, None).unwrap();
        for ((id, _, color), before) in ring.into_iter().zip(expected) {
            let project = Project::open_isolated(
                &archive,
                (id != "A").then(|| format!("assets/{id}.bae")).as_deref(),
            )
            .unwrap();
            assert_eq!(before, render(&moved, &project.stage, color), "{id}");
        }
    }

    /// Without a window nobody makes a new device after a loss: the next frame does.
    /// (Not on Windows, where a second device beside the other tests' can crash.)
    #[cfg(not(windows))]
    #[test]
    fn a_lost_device_is_replaced() {
        let app = bae_app::AppBuilder::new().build();
        let desc = GpuContextDescriptor::default().with_env();
        if GpuContext::new_headless(desc.clone()).is_err() {
            return;
        }
        let frames = GpuFrames::new(&app, Gpu::Headless(desc), None);
        let (stage, comp) = warm_scene().unwrap();
        let req = FrameRequest {
            comp,
            frame: 0,
            time: Time::ZERO,
            width: 8,
            height: 8,
            frame_count: 30,
        };
        let first = frames.render(&stage, &req).unwrap();
        let gpu = frames.gpu().unwrap();
        gpu.device().destroy();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !gpu.is_lost() && std::time::Instant::now() < end {
            let _ = gpu.device().poll(bae_gpu::wgpu::PollType::Poll);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(gpu.is_lost());
        let second = frames.render(&stage, &req).unwrap();
        assert_eq!(first.pixel(4, 4), second.pixel(4, 4));
        assert!(!Arc::ptr_eq(&gpu, &frames.gpu().unwrap()));
    }

    /// A solid in a comp comes back where it is, in its colour, over the comp
    /// background, at the asked size (skipped without a GPU).
    #[test]
    fn frames_show_the_comp() {
        // Enabling the D3D12 debug layer on a second instance would remove
        // the device the acceptance tests are rendering on.
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let app = bae_app::AppBuilder::new().build();
        let frames = GpuFrames::new(&app, Gpu::App(Some(gpu)), None);
        let (stage, comp) = warm_scene().unwrap();
        let req = FrameRequest {
            comp,
            frame: 0,
            time: Time::ZERO,
            width: 8,
            height: 8,
            frame_count: 30,
        };
        let image = frames.render(&stage, &req).unwrap();
        assert_eq!((image.width, image.height), (8, 8));
        // The solid covers the middle (4..12 of 16 → 2..6 of 8), orange.
        let [r, g, b, a] = image.pixel(4, 4);
        assert!(
            r > 240 && (100..200).contains(&g) && b < 20 && a == 255,
            "{r} {g} {b} {a}"
        );
        // Outside it the comp background shows, opaque.
        assert_eq!(image.pixel(0, 0)[3], 255);
        assert!(image.pixel(0, 0)[0] < 100);

        // The next MCP snapshot may reuse all paths with different content.
        let mut scene = bae_render::fixture::SceneBuilder::new();
        let comp = scene
            .comp(
                "warm",
                16,
                16,
                FrameRate::new(30, 1),
                Time::from_seconds(1.0),
            )
            .unwrap();
        assert_eq!(comp, req.comp);
        scene
            .solid_layer(&comp, "solid", [0.0, 0.0, 1.0, 1.0], [8, 8], [4.0, 4.0])
            .unwrap();
        let updated = frames.render(&scene.into_stage(), &req).unwrap();
        assert_eq!(updated.pixel(4, 4), [0, 0, 255, 255]);
    }

    /// Footage that is only where the project is (it came from another computer) is in the
    /// frames of the app, too: they had colour bars. The project is opened after the start.
    #[test]
    fn footage_beside_the_project_is_in_the_frames() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        // (A project is a folder or a file; where footage is, is counted from it.)
        let there = dir.path().join("there");
        let film = there.join("Film.bae");
        std::fs::create_dir_all(&film).unwrap();
        let plate = there.join("plate.png");
        let blue = bae_gpu::transfer::ImageData {
            width: 16,
            height: 16,
            format: bae_gpu::wgpu::TextureFormat::Rgba8Unorm,
            bytes_per_row: 64,
            data: [0, 0, 255, 255].repeat(256),
        };
        bae_render::png_out::write_rgba8(&plate, &blue).unwrap();
        let mut scene = bae_render::fixture::SceneBuilder::new();
        let rate = FrameRate::new(30, 1);
        let comp = scene
            .comp("film", 16, 16, rate, Time::from_seconds(1.0))
            .unwrap();
        let asset = scene
            .footage_asset("plate", &plate, Some(&film), Some([16, 16]))
            .unwrap();
        let layer = scene
            .layer(&comp, "plate", "footage", Some(&asset))
            .unwrap();
        let middle = bae_model::Value::Vec3([8.0, 8.0, 0.0]);
        for of in ["transform:anchor_point", "transform:position"] {
            scene.set(&layer, of, middle.clone()).unwrap();
        }
        let here = dir.path().join("here");
        std::fs::rename(&there, &here).unwrap();

        let app = bae_app::AppBuilder::new().build();
        let place = bae_ui::files::ProjectFile::default();
        let frames = GpuFrames {
            place: Some(place.clone()),
            ..GpuFrames::new(&app, Gpu::App(Some(gpu)), None)
        };
        let req = FrameRequest {
            comp,
            frame: 0,
            time: Time::ZERO,
            width: 16,
            height: 16,
            frame_count: 30,
        };
        let stage = scene.into_stage();
        let before = frames.render(&stage, &req).unwrap();
        assert_ne!(before.pixel(2, 2), [0, 0, 255, 255]);
        place.set(Some(here.join("Film.bae")));
        let image = frames.render(&stage, &req).unwrap();
        assert_eq!(image.pixel(2, 2), [0, 0, 255, 255]);
        assert_eq!(image.pixel(13, 13), [0, 0, 255, 255]);
    }
}
