//! The external renderer bridge. Built-in renderers do not request a scene.

use bae_aex_host::canvas::{Bin, Scene};
use bae_render::three_d::Segment;

pub use bae_aex_host::canvas::{Mark, Viewport};

thread_local! {
    static VIEW: std::cell::RefCell<Option<Arc<Viewport>>> = const { std::cell::RefCell::new(None) };
}

/// Only the viewer worker lends its viewport, for one render. Nested jobs
/// and exports on the same thread must not inherit a stale window.
pub fn with_view<T>(view: Arc<Viewport>, render: impl FnOnce() -> T) -> T {
    struct Reset(Option<Arc<Viewport>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            VIEW.set(self.0.take());
        }
    }
    let _reset = Reset(VIEW.replace(Some(view)));
    render()
}

pub(crate) fn view_key(key: &str, onscreen: bool) -> Result<Option<u64>, RenderError> {
    use std::hash::{Hash, Hasher};
    let entries = crate::stay::renderers();
    if onscreen
        && let Some(view) = VIEW.with_borrow(Clone::clone)
        && entries.interactive(key).is_some()
    {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        view.hash(&mut hash);
        return Ok(Some(hash.finish()));
    }
    entries
        .resolve(key, false)
        .map(|_| None)
        .ok_or_else(|| RenderError::MissingProvider(key.to_owned()))
}

/// Preserve the compositor's grouping, including the start of a partial
/// stack. A flattened 3D precomposition can be a group all by itself.
pub fn scene(segments: &[Segment], first_layer: usize, current: usize) -> Option<Scene> {
    segments.get(current)?;
    let bins: Vec<_> = segments
        .iter()
        .map(|segment| {
            let layers = match segment {
                Segment::Layer(index) | Segment::Prepared(index, _) => std::slice::from_ref(index),
                Segment::Group(indices) => indices.as_slice(),
            };
            Bin {
                three_d: matches!(segment, Segment::Group(_)),
                layers: layers.iter().map(|index| first_layer + *index).collect(),
            }
        })
        .collect();
    Some(Scene {
        // AE reports a populated 3D canvas as nonblank even when its
        // destination starts transparent. A view can also have no layers.
        blank: bins.iter().all(|bin| bin.layers.is_empty()),
        bins,
        current,
        ..Scene::default()
    })
}

/// Attach the same frame and composition facts as an effect checkout.
pub fn set_target(
    scene: &mut Scene,
    comp: &bae_render::RenderComp,
    facts: &bae_render::effect::CompFacts,
    roi: bae_render::IRect,
    scale: f64,
    field: bae_aex_host::canvas::Field,
) -> Option<()> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let info = crate::effect::comp_info(facts, scale);
    scene.downsample = [info.downsample.try_into().ok()?; 2];
    scene.time = crate::effect::comp_ticks(comp.time, comp.frame_rate, info.frame_rate[1]);
    scene.comp = info;
    scene.field = field;
    scene.roi = bae_aex_host::ipc::Rect {
        left: roi.x0,
        top: roi.y0,
        right: roi.x1,
        bottom: roi.y1,
    };
    Some(())
}

#[test]
fn bins_follow_the_existing_partial_stack_including_single_layer_groups() {
    let source = [
        Segment::Group(vec![5, 3]),
        Segment::Layer(2),
        Segment::Group(vec![1]),
    ];
    let input = scene(&source, 4, 2).unwrap();
    assert_eq!(input.current, 2);
    assert!(!input.blank);
    assert!(scene(&[Segment::Group(Vec::new())], 0, 0).unwrap().blank);
    assert_eq!(input.bins[0].layers, [9, 7]);
    assert!(!input.bins[1].three_d);
    assert_eq!(input.bins[1].layers, [6]);
    assert!(input.bins[2].three_d);
    assert_eq!(input.bins[2].layers, [5]);
    assert!(scene(&source, 0, 3).is_none());
}

/// Retain the compositor's original indices, including non-drawing layers.
pub fn set_layers(
    scene: &mut Scene,
    comp: &bae_render::RenderComp,
    frames: Option<&dyn bae_render::graph::CompFrames>,
) {
    use bae_aex_host::canvas::Layer;
    use bae_aex_host::ipc::LayerInfo;
    use bae_render::{LayerContent, effect::LayerKind, graph};
    scene.layers = comp
        .layers
        .iter()
        .map(|l| {
            let three_d = l.matrix_3d.is_some() || l.world_3d.is_some();
            let facts = if matches!(l.content, LayerContent::None) {
                frames.and_then(|f| f.layer_facts(&l.path))
            } else {
                None
            };
            let [w, h] = l.content.known_size().unwrap_or([0; 2]);
            let effects = if l.effects_off {
                0
            } else {
                l.effects
                    .iter()
                    .filter(|e| e.enabled)
                    .count()
                    .min(i16::MAX as usize) as i16
            };
            let source = match &l.content {
                LayerContent::Footage(f) => f.source_time,
                LayerContent::Comp(inner) => inner.time,
                _ => l.time,
            };
            Layer {
                info: LayerInfo {
                    start: l.start_time.as_seconds(),
                    in_point: l.in_point.as_seconds(),
                    out_point: l.out_point.as_seconds(),
                    stretch: l.time_scale,
                    draft: l.draft(),
                    pixel_aspect: l.pixel_aspect,
                    duration: l.duration.as_seconds(),
                    adjustment: l.adjustment,
                    three_d,
                    solid: matches!(l.content, LayerContent::Solid { .. }) && !l.adjustment,
                    bounds: [0., 0., f64::from(w), f64::from(h)],
                    comp_background: scene.comp.background,
                    to_world: Some(graph::layer_world(l).to_cols_array_2d()),
                    kind: match facts.as_ref().map(|f| f.kind.as_str()) {
                        Some("camera") => bae_aex_host::ipc::LayerKind::Camera,
                        Some("light") => bae_aex_host::ipc::LayerKind::Light,
                        _ => crate::effect::kind_of(LayerKind::of(&l.content)),
                    },
                    id: frames
                        .and_then(|f| f.ae_id(&l.path))
                        .unwrap_or_else(|| crate::effect::layer_id(&l.path)),
                },
                flat: three_d.then(|| graph::layer_world_2d(l).to_cols_array_2d()),
                parent: None,
                source_time: source.as_seconds(),
                keys: [None; 2],
                opacity: l.opacity,
                matte: l.track_matte.map(|m| m.layer),
                active: l.active && facts.as_ref().map_or(l.visible, |f| f.enabled),
                effects,
                flatten: l.adjustment
                    || l.layer_styles.is_some()
                    || (matches!(l.content, LayerContent::Comp(_))
                        && (effects > 0 || !l.masks.is_empty() || l.track_matte.is_some())),
            }
        })
        .collect();
}

use crate::effect::{MemoryBuffer, flush, memory_buffer};
use crate::gpu_frame::FramePasses;
use bae_aex_host::canvas::{Draw, Field, Picture};
use bae_aex_host::ipc::{Depth, Patience, Runner, RunnerError};
use bae_render::graph::external::{Group, Work};
use bae_render::{EncodeContext, GpuImage, IRect, ImageAlpha, RenderError, RenderPurpose};
use std::sync::Arc;

#[derive(Clone, PartialEq)]
struct Instance {
    project: Option<String>,
    comp: bae_model::PrimPath,
    renderer: Arc<bae_anim::ExternalRenderer>,
    purpose: RenderPurpose,
    interactive: bool,
}

struct Job {
    instance: Instance,
    scene: Scene,
    sources: Vec<(usize, bool)>,
    depth: Depth,
}

pub(crate) fn prepare(group: Group<'_>) -> Result<Box<dyn Work>, RenderError> {
    let comp = group.comp;
    let selected = comp.external_renderer.as_ref().expect("external group");
    let wrong = || RenderError::Other(format!("{}: invalid render group", selected.name));
    let mut scene = scene(group.segments, group.first, group.current).ok_or_else(wrong)?;
    if let Some(facts) = group.frames.and_then(|f| f.comp_facts(&comp.path)) {
        set_target(
            &mut scene,
            comp,
            &facts,
            group.region,
            1. / group.scale,
            Field::Frame,
        )
        .ok_or_else(wrong)?;
    } else {
        scene.comp.id = crate::effect::layer_id(&comp.path);
        scene.comp.frame_rate = crate::effect::ae_time_base(comp.frame_rate);
        scene.comp.width = comp.width;
        scene.comp.height = comp.height;
        scene.comp.shutter = comp.shutter;
        scene.comp.motion_blur = comp.motion_blur.is_some();
        scene.comp.pixel_aspect = comp.pixel_aspect;
        scene.comp.background = [0, 1, 2].map(|i| f64::from(comp.background[i]));
        scene.comp.downsample = group.scale.round().max(1.) as u32;
        scene.downsample = [scene.comp.downsample as i16; 2];
        scene.time =
            crate::effect::comp_ticks(comp.time, comp.frame_rate, scene.comp.frame_rate[1]);
        scene.roi = bae_aex_host::ipc::Rect {
            left: group.region.x0,
            top: group.region.y0,
            right: group.region.x1,
            bottom: group.region.y1,
        };
    }
    set_layers(&mut scene, comp, group.frames);
    scene.bits = group.bits;
    if group.interactive {
        scene.view = Some(
            VIEW.with_borrow(|v| v.as_deref().cloned())
                .ok_or_else(wrong)?,
        );
    }
    for (&(index, whole), key) in group.sources.iter().zip(group.keys) {
        scene.layers[index].keys[usize::from(whole)] = Some(key);
    }
    let depth = match group.bits {
        8 => Depth::Eight,
        16 => Depth::Sixteen,
        _ => Depth::Float,
    };
    Ok(Box::new(Job {
        instance: Instance {
            project: scene.comp.project.take(),
            comp: comp.path.clone(),
            renderer: selected.clone(),
            purpose: group.purpose,
            interactive: group.interactive,
        },
        scene,
        sources: group.sources,
        depth,
    }))
}

// Keep one composition per rendering thread. Returning an error evicts
// the process, so a failed draw is never reused as an export frame.
struct Live {
    instance: Instance,
    gpu: std::sync::Weak<bae_gpu::GpuContext>,
    memory: MemoryBuffer,
    runner: Runner,
}

thread_local! {
    static LAST: std::cell::RefCell<Option<Live>> = const { std::cell::RefCell::new(None) };
}

fn patience(purpose: RenderPurpose) -> Patience {
    use std::time::Duration;
    // A superseded frame gets a short grace period for cooperative abort.
    // In particular, CPU sampling is not available on every platform.
    let (stall, limit) = match purpose {
        RenderPurpose::Preview => (5, 10),
        RenderPurpose::Final => (30, 120),
    };
    Patience {
        min: Duration::from_millis(300),
        every: Duration::from_millis(100),
        stall: Duration::from_secs(stall),
        limit: Duration::from_secs(limit),
        unwatched: Duration::from_secs(limit),
        ..Patience::FRAME
    }
}

fn start(
    plugin: &std::path::Path,
    renderer: &crate::stay::Artisan,
    options: &bae_model::Bytes,
    purpose: RenderPurpose,
) -> Result<Runner, RunnerError> {
    let exe = crate::runner_exe().ok_or_else(|| RunnerError::Failed(crate::no_runner().why))?;
    let mut runner = Runner::start_for(&exe, plugin)?;
    runner.set_patience(patience(purpose));
    runner.set_wanted(bae_render::effect::frame_wanted());
    runner.open_artisan(plugin, renderer, options.clone())?;
    Ok(runner)
}

impl Job {
    fn open(&self, ctx: &EncodeContext<'_>) -> Result<Live, RunnerError> {
        let selection = &self.instance.renderer;
        let entries = crate::stay::renderers();
        let (plugin, renderer) = if self.instance.interactive {
            entries.interactive(&selection.name)
        } else {
            entries.resolve(&selection.name, false)
        }
        .ok_or_else(|| RunnerError::Failed("renderer missing or ambiguous".into()))?;
        let empty = bae_model::Bytes::default();
        let options = if renderer.match_name == selection.name {
            &selection.options
        } else {
            &empty
        };
        let runner = start(plugin, renderer, options, self.instance.purpose)?;
        Ok(Live {
            instance: self.instance.clone(),
            gpu: Arc::downgrade(ctx.gpu),
            memory: None,
            runner,
        })
    }

    fn draw(
        &self,
        ctx: &mut EncodeContext<'_>,
        inputs: &[&GpuImage],
        rect: IRect,
        scale: f64,
    ) -> Result<GpuImage, RunnerError> {
        let mut live = match LAST
            .take()
            .filter(|l| l.instance == self.instance && l.gpu.as_ptr() == Arc::as_ptr(ctx.gpu))
        {
            Some(l) => l,
            None => self.open(ctx)?,
        };
        let depth = self.depth;
        let pos = |r: IRect, s: f64| [r.x0, r.y0].map(|v| (f64::from(v) / s).floor() as i32);
        let mut image = ctx
            .allocate(rect, scale)
            .map_err(|e| RunnerError::Failed(e.to_string()))?;
        let output = Picture {
            index: 0,
            whole: true,
            size: image.texel_size(),
            origin: pos(rect, scale),
        };
        let draw = Draw {
            scene: self.scene.clone(),
            depth,
            output,
            inputs: self
                .sources
                .iter()
                .zip(inputs)
                .map(|(&(index, whole), image)| Picture {
                    index,
                    whole,
                    size: image.texel_size(),
                    origin: pos(image.rect, image.pixel_scale),
                })
                .collect(),
        };
        let layout = draw
            .layout()
            .ok_or_else(|| RunnerError::Failed("invalid picture bounds".into()))?;
        let (buffers, memory) = memory_buffer(ctx, &mut live.runner, &mut live.memory, layout.len)?;
        let passes = FramePasses::get(ctx.gpu);
        for ((input, p), range) in inputs.iter().zip(&draw.inputs).zip(&layout.others) {
            passes.to_ae(
                ctx.gpu,
                ctx.encoder(),
                &input.texture,
                (input.origin.map(|v| v as i32), p.size),
                p.size,
                (input.alpha, false),
                depth,
                buffers.target(),
                range.start as u64,
            );
            buffers.record_written(ctx.encoder(), range.clone());
        }
        flush(ctx).map_err(RunnerError::Failed)?;
        buffers
            .deliver(ctx.gpu, memory, layout.others.into_iter())
            .map_err(RunnerError::Failed)?;
        live.runner.set_wanted(bae_render::effect::frame_wanted());
        live.runner.draw_artisan(draw, memory.id)?;
        live.runner.set_wanted(None);
        let at = layout.output.start as u64;
        buffers
            .fetch(ctx.gpu, ctx.encoder(), memory, layout.output)
            .map_err(RunnerError::Failed)?;
        passes.from_ae(
            ctx.gpu,
            ctx.encoder(),
            buffers.target(),
            at,
            output.size,
            depth,
            &image.texture,
            [0, 0],
        );
        image.alpha = ImageAlpha::Premultiplied;
        // A subsequent group can select a different renderer and unmap this one.
        flush(ctx).map_err(RunnerError::Failed)?;
        LAST.set(Some(live));
        Ok(image)
    }
}

impl Work for Job {
    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        inputs: &[&GpuImage],
        rect: IRect,
        scale: f64,
    ) -> Result<GpuImage, RenderError> {
        if bae_render::is_interactive_thread() {
            return Err(RenderError::Other(
                "renderer requires a preview worker".into(),
            ));
        }
        recover(self.instance.purpose, &self.instance.renderer.name, || {
            self.draw(ctx, inputs, rect, scale)
        })
    }
}

// A failed draw has already dropped the session, its shared mapping and
// every cached image. Retry a still-wanted preview once in a new process.
// Export never retries, substitutes the built-in renderer or publishes
// partially written pixels.
fn recover<T>(
    purpose: RenderPurpose,
    name: &str,
    mut draw: impl FnMut() -> Result<T, RunnerError>,
) -> Result<T, RenderError> {
    let result = match draw() {
        Err(RunnerError::Crashed(why)) if purpose == RenderPurpose::Preview => {
            if bae_render::effect::frame_wanted().is_some_and(|wanted| !wanted()) {
                return Err(RenderError::Canceled);
            }
            tracing::warn!("{name}: {why}, restarting preview renderer");
            draw()
        }
        result => result,
    };
    result.map_err(|error| match error {
        RunnerError::Superseded | RunnerError::Abandoned => RenderError::Canceled,
        other => RenderError::Other(format!("{name}: {other}")),
    })
}

/// The scripting host already evaluated the composition. Coordinate
/// conversion needs no GPU, texture allocation, or drawing operation.
pub(crate) fn project(
    comp: &bae_anim::EvaluatedComp,
    layer: usize,
    view: bae_model::Time,
    forward: bool,
    matrix: bae_anim::glam::DMat4,
) -> Result<bae_anim::glam::DMat4, String> {
    use crate::effect::{ae_time_base, comp_ticks, layer_id};
    use bae_aex_host::canvas::{Layer, Space, Transform};
    use bae_aex_host::ipc::{LayerInfo, LayerKind};
    let selected = comp.external_renderer.as_ref().ok_or("no renderer")?;
    let (path, renderer) = crate::stay::renderers()
        .resolve(&selected.name, false)
        .ok_or_else(|| selected.name.clone())?;
    if !renderer.query {
        return Ok(matrix);
    }
    if bae_render::is_interactive_thread() {
        return Err("renderer query requires a worker".into());
    }
    let mut scene = Scene::default();
    scene.comp.id = layer_id(&comp.path);
    scene.comp.frame_rate = ae_time_base(comp.frame_rate);
    scene.comp.width = comp.width;
    scene.comp.height = comp.height;
    scene.comp.duration = comp.duration.as_seconds();
    scene.comp.pixel_aspect = comp.pixel_aspect;
    scene.comp.background = [0, 1, 2].map(|i| comp.bg_color[i]);
    scene.comp.shutter = [
        comp.motion_blur.shutter_angle,
        comp.motion_blur.shutter_phase,
    ];
    scene.comp.downsample = 1;
    scene.downsample = [1, 1];
    let ticks = |time| comp_ticks(time, comp.frame_rate, scene.comp.frame_rate[1]);
    scene.time = ticks(comp.time);
    let view_time = ticks(view);
    scene.layers = comp
        .layers
        .iter()
        .map(|l| {
            let timing = &l.timing;
            let kind = if l.camera.is_some() {
                LayerKind::Camera
            } else if l.light.is_some() {
                LayerKind::Light
            } else {
                LayerKind::Av
            };
            Layer {
                info: LayerInfo {
                    start: timing.start_time.as_seconds(),
                    in_point: timing.in_point.as_seconds(),
                    out_point: timing.out_point.as_seconds(),
                    stretch: timing.stretch_percent() / 100.,
                    draft: false,
                    pixel_aspect: comp.pixel_aspect,
                    duration: (timing.out_point - timing.in_point).as_seconds().abs(),
                    adjustment: false,
                    three_d: l.switches.three_d,
                    solid: false,
                    bounds: [0.; 4],
                    comp_background: scene.comp.background,
                    to_world: Some(l.world_matrix.to_cols_array_2d()),
                    kind,
                    id: layer_id(&l.path),
                },
                flat: None,
                parent: None,
                matte: None,
                keys: [None; 2],
                source_time: l.layer_time.as_seconds(),
                opacity: l.opacity as f32,
                active: l.visible && l.active,
                effects: 0,
                flatten: false,
            }
        })
        .collect();
    let spaces = if forward {
        [Space::Layer, Space::Screen]
    } else {
        [Space::Screen, Space::Layer]
    };
    let request = Transform {
        scene,
        spaces,
        layer,
        camera: comp.camera,
        view_time,
        matrix: matrix.to_cols_array_2d(),
    };
    // A script may project many vertices. Keep a single query process
    // separate from the preview and export threads, evicting it on error.
    type QuerySession = (bae_model::PrimPath, Arc<bae_anim::ExternalRenderer>, Runner);
    thread_local! {
        static LAST_QUERY: std::cell::RefCell<Option<QuerySession>> = const { std::cell::RefCell::new(None) };
    }
    let ask = || {
        let mut live = match LAST_QUERY
            .take()
            .filter(|(p, r, _)| p == &comp.path && r == selected)
        {
            Some(live) => live,
            None => (
                comp.path.clone(),
                Arc::clone(selected),
                start(path, renderer, &selected.options, RenderPurpose::Preview)?,
            ),
        };
        live.2.set_wanted(bae_render::effect::frame_wanted());
        let reply = live.2.artisan_transform(request)?;
        live.2.set_wanted(None);
        LAST_QUERY.set(Some(live));
        Ok::<_, RunnerError>(reply)
    };
    ask()
        .map(|m| bae_anim::glam::DMat4::from_cols_array_2d(&m))
        .map_err(|why| format!("{}: {why}", selected.name))
}

#[test]
fn renderer_restart_is_limited_to_one_wanted_preview() {
    use RenderPurpose::{Final, Preview};
    let mut calls = 0;
    let ok = recover(Preview, "test", || {
        calls += 1;
        if calls == 1 {
            Err(RunnerError::Crashed("lost".into()))
        } else {
            Ok(45)
        }
    });
    assert_eq!(ok.unwrap(), 45);
    assert_eq!(calls, 2);

    for (purpose, expected) in [(Preview, 2), (Final, 1)] {
        let mut calls = 0;
        let error = recover::<()>(purpose, "BAE Scene", || {
            calls += 1;
            Err(RunnerError::Crashed("deadline".into()))
        })
        .unwrap_err();
        assert_eq!(calls, expected);
        assert!(error.to_string().contains("BAE Scene"));
        assert!(error.to_string().contains("deadline"));
    }
    let mut calls = 0;
    let dropped = bae_render::effect::with_frame_wanted(Arc::new(|| false), || {
        recover::<()>(Preview, "old", || {
            calls += 1;
            Err(RunnerError::Crashed("lost".into()))
        })
    });
    assert!(matches!(dropped, Err(RenderError::Canceled)));
    assert_eq!(calls, 1);
    let error = recover::<()>(Final, "BAE Scene", || {
        Err(RunnerError::Failed("invalid frame".into()))
    })
    .unwrap_err();
    assert!(error.to_string().contains("invalid frame"));
    assert!(patience(Preview).limit < patience(Final).limit);
}

#[test]
fn viewer_context_is_nested_and_retired_before_export() {
    let a = Arc::new(Viewport {
        size: [540, 360],
        ..Default::default()
    });
    let b = Arc::new(Viewport {
        size: [1920, 1080],
        ..Default::default()
    });
    let size = || VIEW.with_borrow(|v| v.as_deref().map(|view| view.size));
    assert!(size().is_none());
    with_view(a, || {
        with_view(b, || assert_eq!(size(), Some([1920, 1080])));
        assert_eq!(size(), Some([540, 360]));
    });
    assert!(size().is_none());
}
