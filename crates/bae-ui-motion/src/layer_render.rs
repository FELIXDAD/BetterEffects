//! Frames of a comp rendered to a movie of their own, with their transparency:
//! what a timeline for another application needs ([`crate::live`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use bae_app::Resources;
use bae_model::{PrimPath, Stage, Time};
use bae_motion::query;
use bae_render::export::{AudioOutput, ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::{AnimEvaluator, RenderPurpose, RenderRequest, Renderer};
use bae_ui::tr;

/// What rendering needs of the application, gathered on the UI thread.
pub(crate) struct LayerRenderer {
    renderer: Arc<Mutex<Renderer>>,
    sources: Option<crate::gpu_preview::PreviewSources>,
    effects: Option<crate::gpu_preview::PreviewEffects>,
    project: Option<PathBuf>,
}

/// The movie format with transparency this system writes.
pub(crate) fn movie_format() -> ExportFormat {
    if crate::render_queue::format_available(ExportFormat::ProRes4444) {
        ExportFormat::ProRes4444
    } else {
        ExportFormat::QuickTimeAnimation
    }
}

/// About how many bytes `frames` frames take.
pub(crate) fn bytes_of(format: ExportFormat, size: [u32; 2], frames: usize) -> u64 {
    let pixels = u64::from(size[0]) * u64::from(size[1]);
    // ProRes 4444 with alpha: about 330 Mbit/s for 1080p30, 422 not half of
    // that. Animation packs flat pictures well and movies hardly at all.
    let tenths = match format {
        ExportFormat::ProRes4444 => 7,
        ExportFormat::ProRes422 => 3,
        ExportFormat::QuickTimeH264 => H264_BITS / 8 + 1,
        _ => 20,
    };
    pixels * frames as u64 * tenths / 10
}

/// Tenths of a bit for each pixel: enough that nobody sees it.
const H264_BITS: u64 = 12;

/// An error when the disk of `dir` has no room for `bytes`.
pub(crate) fn room_for(dir: &Path, bytes: u64) -> Result<(), String> {
    // Left over for everything else that is running.
    const SPARE: u64 = 1 << 30;
    let free = bae_platform::disk::available_bytes(dir);
    if free.is_none_or(|free| free > bytes.saturating_add(SPARE)) {
        return Ok(());
    }
    let gb = |b: u64| format!("{:.1}", b as f64 / 1e9);
    Err(
        tr("The disk is too full: about {needed} GB are needed, {free} GB are free.")
            .replace("{needed}", &gb(bytes))
            .replace("{free}", &gb(free.unwrap_or(0))),
    )
}

impl LayerRenderer {
    #[cfg(test)]
    pub(crate) fn of(renderer: Arc<Mutex<Renderer>>) -> Self {
        LayerRenderer {
            renderer,
            sources: None,
            effects: None,
            project: None,
        }
    }

    pub(crate) fn new(resources: &Resources) -> Result<Self, String> {
        Ok(LayerRenderer {
            renderer: crate::vision_bake::renderer_of(resources)?,
            sources: resources.get().cloned(),
            effects: resources.get().cloned(),
            project: crate::common::project_place(resources),
        })
    }

    /// What frames are rendered with.
    pub(crate) fn request(stage: &Stage) -> RenderRequest {
        RenderRequest {
            purpose: RenderPurpose::Final,
            depth: crate::project::render_depth(stage),
            ..RenderRequest::default()
        }
    }

    pub(crate) fn evaluator(&self) -> AnimEvaluator {
        let assets = bae_render::AssetFiles::open(self.project.as_deref());
        AnimEvaluator::new(None).with_assets(assets)
    }

    /// The renderer, with the footage and effects the application has now.
    pub(crate) fn ready(&self) -> Result<MutexGuard<'_, Renderer>, String> {
        let mut renderer = self.renderer.lock().map_err(|e| e.to_string())?;
        for s in self.sources.iter() {
            for e in s.0.snapshot().iter() {
                renderer.providers_mut().register(e.item().clone());
            }
        }
        if let Some(effects) = &self.effects {
            renderer.sync_effects(&effects.0);
        }
        renderer.yield_to_ui(true);
        Ok(renderer)
    }

    /// Renders `frames` of `comp` one after the other to `path`; `Ok(false)`
    /// when it was stopped. The file has another name until it is whole. `sound`: the comp's goes
    /// along, if it has any.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn frames(
        &self,
        renderer: &mut Renderer,
        stage: &Stage,
        comp: &PrimPath,
        frames: &[i64],
        format: ExportFormat,
        sound: bool,
        path: &Path,
        stop: &Arc<AtomicBool>,
        frame_done: &mut dyn FnMut(),
    ) -> Result<bool, String> {
        let info = query::comp_info(stage, comp).ok_or_else(|| format!("{comp}: gone"))?;
        let rate = info.frame_rate;
        let times: Vec<(Option<i64>, Time)> = frames
            .iter()
            .map(|f| (Some(*f), rate.frame_to_time(*f)))
            .collect();
        let request = Self::request(stage);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let part = path.with_file_name(format!(".{stem}.part.{}", format.extension()));
        let mut settings = ExportSettings::new(format, &part);
        settings.audio.output = match sound {
            true => AudioOutput::Auto,
            false => AudioOutput::Off,
        };
        if format == ExportFormat::QuickTimeH264 {
            let pixels = u64::from(info.width) * u64::from(info.height);
            settings.bit_rate = Some((pixels * H264_BITS / 10) * rate.as_f64().ceil() as u64);
        }
        let mut evaluator = self.evaluator();
        let job = ExportJob {
            stage,
            comp,
            times: &times,
            rate,
            request: &request,
            settings: &settings,
            encoders: None,
            preview: None,
        };
        let written = export_frames(renderer, &mut evaluator, &job, Some(stop), &mut |_| {
            frame_done()
        });
        let whole = matches!(&written, Ok(report) if !report.stopped);
        if !whole || stop.load(Ordering::Acquire) {
            let _ = std::fs::remove_file(&part);
            return match written {
                Err(e) if !stop.load(Ordering::Acquire) => {
                    Err(crate::render_queue::failure_message(&e, tr))
                }
                _ => Ok(false),
            };
        }
        let moved = std::fs::rename(&part, path);
        moved.map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(true)
    }
}
