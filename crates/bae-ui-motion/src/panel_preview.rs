//! A panel uses the viewer's live preview queue, never a synchronous render
//! on the window thread. Only an explicit pixel request records a readback.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bae_app::Resources;
use bae_gpu::{
    GpuContext,
    transfer::PendingReadback,
    viewport::{ViewportTextureId, ViewportTextureRegistry},
    wgpu,
};
use bae_model::{PrimPath, Stage, Time};
use serde::Deserialize;

use crate::{
    common::{EvalCache, session},
    gpu_preview::{GpuPreview, PreviewEffects, PreviewSources},
    live_preview::{LiveJob, LivePreview, LiveScene},
};

/// Both the native slot and explicit readbacks consume the same budget.
/// A new request or a different shader must not reset it during playback.
#[derive(Default)]
pub struct Pace {
    last: Option<Instant>,
    dropped: u64,
    resume: Option<Instant>,
}

impl Pace {
    fn ready(&mut self, now: Instant, playing: bool, dropped: u64, slow: bool) -> bool {
        if !playing {
            *self = Self::default();
            return true;
        }
        if dropped > self.dropped || slow {
            self.resume = Some(now + Duration::from_millis(500));
        }
        self.dropped = dropped;
        self.resume.is_none_or(|t| now >= t)
            && self
                .last
                .is_none_or(|t| now.duration_since(t) >= Duration::from_nanos(83_333_334))
    }
}

/// Target paths and times are model values. The package never chooses
/// a shader implementation, renderer, GPU, texture handle or output path.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    comp: Option<PrimPath>,
    layer: Option<PrimPath>,
    effect: Option<PrimPath>,
    before: bool,
    after: bool,
    time: Option<i64>,
    max_side: Option<u32>,
    pub transparent: bool,
    pub wgsl: Option<String>,
}

impl Spec {
    pub fn check(&self) -> Result<(), &'static str> {
        if self.max_side.is_some_and(|s| !(1..=2048).contains(&s)) {
            return Err("maxSide limit is 1–2048");
        }
        if self.time.is_some_and(|t| t.unsigned_abs() >= 1 << 53)
            || [&self.comp, &self.layer, &self.effect]
                .iter()
                .filter(|x| x.is_some())
                .count()
                > 1
            || self.before && self.after
            || (self.before || self.after) && self.effect.is_none()
            || self.wgsl.is_some() && self.layer.is_none() && self.effect.is_none()
        {
            return Err("invalid preview target or time");
        }
        Ok(())
    }

    fn layer(&self) -> Result<Option<PrimPath>, &'static str> {
        match &self.effect {
            Some(e) => bae_motion::effect::layer_of_effect(e)
                .map(Some)
                .ok_or("invalid effect path"),
            None => Ok(self.layer.clone()),
        }
    }

    fn resolution(&self, width: u32, height: u32) -> [u32; 2] {
        [width
            .max(height)
            .div_ceil(self.max_side.unwrap_or(512))
            .max(1); 2]
    }
}

struct Screen {
    registry: Arc<ViewportTextureRegistry>,
    id: ViewportTextureId,
    aspect: Option<f32>,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.registry.remove(self.id);
    }
}

#[derive(PartialEq)]
struct Key {
    comp: PrimPath,
    time: Time,
    overrides: Vec<bae_anim::AttrOverride>,
    color: u64,
}

/// One replaceable request. A native preview follows the composition's
/// playhead. A pixel export captures the time of its first submission.
pub struct Picture {
    pub spec: Spec,
    gpu: Arc<GpuContext>,
    screen: Option<Screen>,
    port: Option<String>,
    live: LivePreview,
    eval: EvalCache,
    scene: Option<Arc<LiveScene>>,
    samples: Arc<bae_anim::ImageSamples>,
    last: Option<Key>,
    started: Option<Instant>,
    reading_samples: bool,
    readback: Option<PendingReadback>,
}

pub type Port = Arc<dyn bae_render::Effect>;

pub enum Update {
    Waiting,
    Image(u64, f32),
    Bytes(Vec<u8>),
}

impl Picture {
    pub fn new(
        resources: &Resources,
        spec: Spec,
        pixels: bool,
        port: Option<Arc<dyn bae_render::Effect>>,
    ) -> Result<Self, &'static str> {
        spec.check()?;
        if spec.wgsl.is_some() != port.is_some() {
            return Err("missing checked port");
        }
        let gpu = resources
            .get::<Arc<GpuContext>>()
            .ok_or("GPU unavailable")?
            .clone();
        let name = port.as_ref().map(|p| p.def().match_name.clone());
        let live = LivePreview::panel(gpu.clone(), port, pixels).ok_or("preview unavailable")?;
        let screen = if pixels {
            None
        } else {
            let registry = resources
                .get::<Arc<ViewportTextureRegistry>>()
                .ok_or("viewport unavailable")?
                .clone();
            Some(Screen {
                id: registry.create("extension preview"),
                registry,
                aspect: None,
            })
        };
        Ok(Self {
            spec,
            gpu,
            screen,
            port: name,
            live,
            eval: EvalCache::default(),
            scene: None,
            samples: Arc::new(bae_anim::ImageSamples::new()),
            last: None,
            started: None,
            reading_samples: false,
            readback: None,
        })
    }

    pub fn valid(&self, resources: &Resources) -> bool {
        !self.gpu.is_lost()
            && resources
                .get::<Arc<GpuContext>>()
                .is_some_and(|gpu| Arc::ptr_eq(gpu, &self.gpu))
    }

    /// Cancel any old export, retaining the caches and decoder thread.
    pub fn restart(&mut self, spec: Spec) -> Result<(), &'static str> {
        spec.check()?;
        if self.spec.wgsl != spec.wgsl {
            return Err("preview port changed");
        }
        self.live.forget_all();
        self.started = None;
        self.last = None;
        self.readback = None;
        self.reading_samples = false;
        self.spec = spec;
        Ok(())
    }

    /// Called after the viewer. Stationary panels neither submit work nor
    /// request a repaint. LivePreview wakes the window on completion.
    pub fn update(
        &mut self,
        resources: &Resources,
        stage: &Stage,
        ctx: &egui::Context,
        pace: &mut Pace,
    ) -> Result<Update, &'static str> {
        if self
            .started
            .is_some_and(|t| t.elapsed() > Duration::from_secs(15))
        {
            return Err("preview unavailable: timeout");
        }
        if let Some(readback) = &self.readback {
            self.gpu.poll();
            let Some(image) = readback.try_finish() else {
                ctx.request_repaint_after(Duration::from_millis(4));
                return Ok(Update::Waiting);
            };
            let image = image.map_err(|_| "readback unavailable")?;
            return pixels(image, self.spec.transparent).map(Update::Bytes);
        }
        if let Some(frame) = self.live.take() {
            if frame.source.is_some() {
                if let Some(screen) = &mut self.screen {
                    let format = frame.view.texture().format();
                    screen
                        .registry
                        .publish_view(
                            screen.id,
                            frame.view,
                            frame.size,
                            format,
                            wgpu::FilterMode::Linear,
                        )
                        .map_err(|_| "preview texture unavailable")?;
                    screen.aspect = Some(frame.size[0] as f32 / frame.size[1].max(1) as f32);
                    ctx.request_repaint();
                    self.started = (!frame.newest).then(Instant::now);
                } else if frame.newest {
                    self.readback = Some(
                        GpuPreview::read_texture(&self.gpu, frame.view.texture())
                            .ok_or("readback unavailable")?,
                    );
                    ctx.request_repaint();
                    return Ok(Update::Waiting);
                }
            } else if frame.newest {
                self.last = None;
            }
        }
        if self.reading_samples && !self.samples.is_waiting() {
            self.reading_samples = false;
            self.last = None;
        }
        if self.screen.is_some() || self.last.is_none() {
            self.enqueue(resources, stage, ctx, pace)?;
        }
        if self.started.is_some() {
            // A failed renderer may never post a completion.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if let Some(screen) = &self.screen
            && let Some(aspect) = screen.aspect
            && let Some(id) = screen.registry.display_handle(screen.id)
        {
            return Ok(Update::Image(id, aspect));
        }
        Ok(Update::Waiting)
    }

    fn enqueue(
        &mut self,
        resources: &Resources,
        stage: &Stage,
        ctx: &egui::Context,
        pace: &mut Pace,
    ) -> Result<(), &'static str> {
        let session = session(resources);
        let s = session.lock();
        let plays = s.is_playing();
        if !pace.ready(
            Instant::now(),
            plays,
            s.playback_stats.dropped,
            s.playback_stats.slow,
        ) {
            return Ok(());
        }
        let layer = self.spec.layer()?;
        let comp = if let Some(layer) = &layer {
            bae_motion::query::owning_comp(stage, layer)
        } else {
            self.spec.comp.clone().or_else(|| s.active_comp.clone())
        }
        .ok_or("composition unavailable")?;
        let time = self.spec.time.map(Time).unwrap_or_else(|| s.time(&comp));
        let key = Key {
            time,
            overrides: s.live_overrides(stage),
            comp,
            color: crate::display_color::current_extended()
                .unwrap_or_else(crate::display_color::current)
                .0,
        };
        drop(s);
        let sources = resources.get::<PreviewSources>();
        let effects = resources.get::<PreviewEffects>();
        let version = (
            stage.revision(),
            sources.map(|s| s.0.generation()),
            effects.map(|e| e.0.generation()),
        );
        let Some(files) =
            crate::footage_status::FootageStatus::shared(ctx).snapshot(stage, resources, ctx)
        else {
            self.started.get_or_insert_with(Instant::now);
            return Ok(());
        };
        let scene = match &self.scene {
            Some(scene) if scene.key == version && scene.files.generation == files.generation => {
                if self.last.as_ref() == Some(&key) {
                    return Ok(());
                }
                scene.clone()
            }
            _ => {
                self.samples.clear();
                let scene = Arc::new(LiveScene {
                    files,
                    key: version,
                    sources: sources.cloned(),
                    effects: effects.cloned(),
                    snapshot: crate::preview_snapshot::PreviewSnapshot::take(stage),
                });
                self.scene = Some(scene.clone());
                scene
            }
        };
        let eval = self.eval.get(stage);
        eval.set_overrides(key.overrides.clone());
        if !eval
            .image_samples()
            .is_some_and(|s| Arc::ptr_eq(s, &self.samples))
        {
            eval.set_image_samples(Some(self.samples.clone()));
        }
        let mut comp = eval
            .evaluate_comp_shared(stage, &key.comp, key.time)
            .map_err(|_| "composition unavailable")?;
        if let Some(layer) = &layer {
            let keep = if let Some(effect) = &self.spec.effect {
                let target = comp.layer(layer).ok_or("layer unavailable")?;
                target
                    .effects
                    .iter()
                    .position(|e| e.path == *effect)
                    .ok_or("effect unavailable")?
                    + usize::from(!self.spec.before)
            } else {
                usize::MAX
            };
            let (mut one, _) =
                crate::layer_panel::whole(&comp, layer, keep).ok_or("layer unavailable")?;
            if let Some(name) = &self.port {
                one.layers[0].switches.effects = true;
                one.layers[0].effects.push(bae_anim::EvaluatedEffect {
                    path: layer.child("panel_port").map_err(|_| "invalid layer")?,
                    match_name: name.clone(),
                    enabled: true,
                    params: Default::default(),
                    children: vec![],
                    mask: None,
                    additional_masks: None,
                    opacity: 1.0,
                });
            }
            comp = Arc::new(one);
        }
        self.reading_samples = self.samples.is_waiting();
        pace.last = Some(Instant::now());
        self.live.submit(LiveJob {
            // The panel has no composition viewer or interactive viewport.
            external_view: None,
            scene,
            resolution: self.spec.resolution(comp.width, comp.height),
            comp,
            draft_mask: None,
            camera: None,
            overrides: key.overrides.clone(),
            display: Default::default(),
            roi: None,
            keep_shown: true,
            plays,
            measure: false,
            samples: Some(self.samples.clone()),
            render: !self.reading_samples,
            histogram: None,
            unseen: None,
        });
        self.last = Some(key);
        self.started.get_or_insert_with(Instant::now);
        Ok(())
    }
}

fn pixels(image: bae_gpu::transfer::ImageData, transparent: bool) -> Result<Vec<u8>, &'static str> {
    if !matches!(
        image.format,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
    ) || image.width.max(image.height) > 2048
    {
        return Err("unsupported preview format");
    }
    let mut bytes = Vec::with_capacity(8 + image.data.len());
    bytes.extend(image.width.to_le_bytes());
    bytes.extend(image.height.to_le_bytes());
    for &[r, g, b, a] in image.data.as_chunks::<4>().0 {
        if transparent {
            let straight = |c: u8| {
                ((c as u32 * 255 + a as u32 / 2)
                    .checked_div(a as u32)
                    .unwrap_or(0))
                .min(255) as u8
            };
            bytes.extend([straight(r), straight(g), straight(b), a]);
        } else {
            bytes.extend([r, g, b, 255]);
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_preview_shared_budget_yields_to_playback() {
        let start = Instant::now();
        for hz in [60, 120, 144] {
            let mut pace = Pace::default();
            let mut jobs = 0;
            for frame in 0..hz {
                let now = start + Duration::from_secs_f64(frame as f64 / hz as f64);
                for _lane in 0..2 {
                    if pace.ready(now, true, 0, false) {
                        jobs += 1;
                        pace.last = Some(now);
                    }
                }
            }
            assert!((10..=12).contains(&jobs), "{hz} Hz, {jobs} jobs");
            let now = start + Duration::from_secs(2);
            assert!(!pace.ready(now, true, 1, false));
            assert!(!pace.ready(now + Duration::from_millis(499), true, 1, false));
            assert!(pace.ready(now + Duration::from_millis(500), true, 1, false));
            assert!(!pace.ready(now + Duration::from_secs(1), true, 1, true));
            assert!(pace.ready(now + Duration::from_secs(1), false, 1, true));
        }
    }

    #[test]
    fn panel_preview_rejects_ambiguous_targets_and_limits_resolution() {
        for json in [
            r#"{"layer":"/a","comp":"/b"}"#,
            r#"{"after":true}"#,
            r#"{"maxSide":0}"#,
            r#"{"wgsl":"unbound"}"#,
            r#"{"maxSide":2049}"#,
            r#"{"time":9007199254740992}"#,
        ] {
            assert!(serde_json::from_str::<Spec>(json).unwrap().check().is_err());
        }
        let s = Spec::default();
        assert_eq!(s.resolution(1920, 1080), [4; 2]);
        assert_eq!(s.resolution(1, 1), [1; 2]);
        assert_eq!(s.resolution(800, 3840), [8; 2]);
    }

    #[test]
    fn panel_preview_binary_pixels_are_straight_or_over_black() {
        let image = || bae_gpu::transfer::ImageData {
            width: 2,
            height: 1,
            bytes_per_row: 8,
            format: wgpu::TextureFormat::Rgba8Unorm,
            data: vec![0, 0, 0, 0, 64, 32, 128, 128],
        };
        assert_eq!(
            pixels(image(), true).unwrap(),
            [2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 128, 64, 255, 128]
        );
        assert_eq!(
            pixels(image(), false).unwrap()[8..],
            [0, 0, 0, 255, 64, 32, 128, 255]
        );
    }
}
