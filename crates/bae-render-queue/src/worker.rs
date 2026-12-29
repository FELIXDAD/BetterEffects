//! Background export: turns queue jobs into renderer work, writes logs and
//! reports progress, cancellation, GPU failures and warnings without UI types.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use bae_app::Registry;
use bae_gpu::GpuContext;
use bae_model::{FrameRate, PrimPath, Stage, Time, Value};
use bae_platform::disk::WriteProblem;
use bae_render::{
    AnimEvaluator, ExportAlpha, ExportFormat, ExportJob, ExportSettings, LayerSwitchUse, ProxyUse,
    RenderError, RenderPurpose, RenderRequest, Renderer, SourceProvider, SwitchUse, export_frames,
};

use crate::claims;
use crate::logging::{LogMode, RenderLog};
use crate::model::*;

#[cfg(windows)]
#[doc(hidden)]
pub fn mf_codec(format: ExportFormat) -> Option<bae_media::VideoCodec> {
    match format {
        ExportFormat::H264 | ExportFormat::QuickTimeH264 => Some(bae_media::VideoCodec::H264),
        ExportFormat::Hevc | ExportFormat::QuickTimeHevc => Some(bae_media::VideoCodec::Hevc),
        _ => None,
    }
}

/// Formats the host can encode. This is an export capability, not a menu
/// concern; the UI caches its Windows probe separately.
pub fn format_available(format: ExportFormat) -> bool {
    #[cfg(windows)]
    if let Some(codec) = mf_codec(format) {
        return bae_media::media_foundation::encoder_available(codec);
    }
    // Animation movies are written by BAE itself on every platform, ProRes where the system
    // has no encoder.
    format == ExportFormat::Wav
        || format == ExportFormat::QuickTimeAnimation
        || format.is_prores()
        || format.is_image()
        || cfg!(target_os = "macos")
}

/// The UI's translation function for a message key. Headless hosts pass the
/// identity; BAE passes `bae_ui::tr` through the adapter.
pub type Translate = fn(&str) -> &str;

/// Host-provided functions the worker needs without depending on the UI crate.
#[derive(Clone, Copy)]
pub struct RenderCallbacks {
    pub translate: Translate,
    /// The effect's displayed name (BAE localizes plugin names in the UI).
    pub effect_name: fn(&Stage, &PrimPath) -> String,
}

fn plain_effect_name(stage: &Stage, effect: &PrimPath) -> String {
    bae_motion::query::display_name_of(stage, effect)
}

impl RenderCallbacks {
    pub fn plain() -> Self {
        Self {
            translate: |s| s,
            effect_name: plain_effect_name,
        }
    }
}

/// The application's callback after a batch's worker has finished. `batch`
/// is the list of item ids selected when Render was pressed.
pub type FinishedCallback = Arc<dyn Fn(&crate::SharedRenderQueue, &[u64]) + Send + Sync>;

/// What the worker renders for one item.
#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct Job {
    pub(crate) id: u64,
    pub(crate) comp: PrimPath,
    /// The comp's.
    pub(crate) rate: FrameRate,
    /// Another one to write at.
    pub(crate) frame_rate: Option<FrameRate>,
    /// Frames left out after each ([`Frames::skipping`]).
    pub(crate) skip: u32,
    pub(crate) skip_existing: bool,
    pub(crate) outputs: Vec<QueueOutput>,
    pub(crate) log: LogMode,
    pub(crate) sequence_files_per_folder: Option<usize>,
    pub(crate) audio_block: Option<Time>,
    pub(crate) render_threads: Option<usize>,
    pub(crate) hardware_prores: bool,
    pub(crate) movie_segment_bytes: Option<u64>,
    pub(crate) preview_output: bool,
    pub(crate) start: i64,
    pub(crate) end: i64,
    pub(crate) resolution: QueueResolution,
    pub(crate) proxy_use: ProxyUse,
    pub(crate) motion_blur: SwitchUse,
    pub(crate) frame_blending: SwitchUse,
    pub(crate) layers: LayerSwitchUse,
    pub(crate) cancel: Arc<AtomicBool>,
}

pub(crate) fn render_threads(prefs: &bae_prefs::Preferences, cores: usize) -> usize {
    if !prefs.bool("memory_cpu.enable_multi_frame_rendering") {
        return 1;
    }
    let reserved = prefs
        .int("memory_cpu.reserved_cpu_power_percent")
        .clamp(0, 90) as usize;
    (cores.saturating_mul(100 - reserved) / 100).max(1)
}

/// The export settings of a job's output module; `threads` from Memory &
/// CPU (multi-frame rendering).
pub(crate) fn export_settings(
    job: &QueueOutput,
    output: PathBuf,
    threads: Option<usize>,
    audio_block: Option<Time>,
) -> ExportSettings {
    let mut settings = ExportSettings::new(job.format, output);
    // Colour bars nobody asked for do not belong in the movie.
    settings.stop_at_unreadable = true;
    if let Some(duration) = audio_block {
        settings.audio_block = duration;
    }
    if let Some(threads) = threads {
        settings.threads = Some(threads);
        settings.frames_in_flight = threads.min(bae_render::export::READBACK_DEPTH);
    }
    settings.pcm_audio = job.pcm_audio && job.format.is_quicktime();
    if !job.format.is_image() {
        settings.audio = job.audio.export();
        if job.format == ExportFormat::Wav {
            settings.audio.output = bae_render::export::AudioOutput::On;
        }
    }
    let alpha = supports_alpha(job.format);
    settings.alpha = match job.channels {
        Channels::RgbAlpha if alpha && job.is_straight() => ExportAlpha::Straight,
        Channels::RgbAlpha if alpha => ExportAlpha::Premultiplied,
        Channels::Alpha if alpha => ExportAlpha::AlphaOnly,
        _ if job.is_straight() => ExportAlpha::Unmatted,
        _ => ExportAlpha::Background,
    };
    if depths(job.format).len() > 1 && depths(job.format).contains(&job.bits) {
        settings.bits = Some(job.bits);
    }
    settings.compression = match job.format {
        ExportFormat::Tiff => job.compression.clone().filter(|c| c == "lzw"),
        ExportFormat::Targa => job.compression.clone().filter(|c| c == "rle"),
        ExportFormat::Jpeg => jpeg_quality(job.compression.as_deref())
            .map(|quality| (quality * 10).max(1).to_string()),
        ExportFormat::Exr => Some(
            job.compression
                .clone()
                .filter(|c| EXR_COMPRESSIONS.iter().any(|(_, n)| n == c))
                .unwrap_or_else(|| DEFAULT_EXR_COMPRESSION.into()),
        ),
        _ => None,
    };
    if job.format.is_image() {
        settings.start_number = job.start_number;
    }
    settings.color_space.clone_from(&job.color_space);
    let g = &job.geometry;
    if g.resize
        && let Some(size) = g.size
    {
        settings.resize = Some(bae_render::export::ExportResize {
            size,
            high_quality: g.high_quality,
        });
    }
    if g.crop {
        settings.crop = g.edges;
    }
    if has_bit_rate(job.format) {
        settings.bit_rate = Some((job.bit_rate_mbps.clamp(0.1, 800.0) * 1e6) as u64);
        settings.constant_bit_rate = job.holds_bit_rate();
    }
    settings
}

/// What the status of a failed render says (#302). A file the render could not
/// write because of the disk (full, no permission, read-only, a missing folder)
/// is explained in the UI language, naming the file, never with the system's
/// or the encoder's text (`os error 28`, `AVAssetWriter: …`); other errors
/// keep their message (the queue's own are already in the UI language). The
/// error as reported goes to the render log. `tr` is the UI's translation
/// (tests pass their own).
#[doc(hidden)]
pub fn failure_message(error: &RenderError, tr: Translate) -> String {
    match error {
        RenderError::Write { path, source } => {
            write_failure(path, WriteProblem::from_error(source), tr)
        }
        RenderError::OutputIsSource { path } => tr(
            "The file “{file}” cannot be overwritten because it is used in this render. Choose another file name.",
        )
        .replace("{file}", &path.display().to_string()),
        RenderError::Unanswered { path } => tr(
            "The system's video encoder stopped answering. What was rendered is in “{file}”, but the end of the movie is missing. Restart BAE before you render again.",
        )
        .replace("{file}", &path.display().to_string()),
        RenderError::EncodeSize { codec, size } => tr(if *codec == "HEVC" {
            "{codec} could not be encoded at {size}. Choose ProRes, or a smaller size in the output module."
        } else {
            "{codec} could not be encoded at {size}. Choose HEVC or ProRes, or a smaller size in the output module."
        })
        .replace("{codec}", codec)
        .replace("{size}", &format!("{} × {}", size[0], size[1])),
        RenderError::UnreadableFootage {
            file,
            frame,
            message,
        } => tr(UNREADABLE)
            .replace("{frame}", &frame.to_string())
            .replace("{file}", file)
            .replace("{reason}", message),
        RenderError::Gpu(bae_gpu::GpuError::Stopped) => tr(GPU_STOPPED).to_owned(),
        RenderError::NoMemoryAt { frame, .. } => {
            tr(NO_MEMORY).replace("{frame}", &frame.to_string())
        }
        error => error.to_string(),
    }
}

/// The sentences for `path` the render could not write: which file or
/// folder, why, and what to do about it.
fn write_failure(
    path: &Path,
    problem: WriteProblem,
    tr: fn(&'static str) -> &'static str,
) -> String {
    let file = path.display().to_string();
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| file.clone(), |p| p.display().to_string());
    match problem {
        WriteProblem::DiskFull => tr(
            "There is not enough disk space to write “{file}”. Free up some space or choose another output folder.",
        )
        .replace("{file}", &file),
        // An existing file that is read-only, or a folder that is.
        WriteProblem::NoPermission if path.is_file() => tr(
            "You don't have permission to replace “{file}”. Choose another file name, or make the file writable.",
        )
        .replace("{file}", &file),
        WriteProblem::NoPermission => tr(
            "You don't have permission to write to “{folder}”. Choose another output folder.",
        )
        .replace("{folder}", &folder),
        WriteProblem::FolderMissing => {
            tr("The folder “{folder}” does not exist. Choose another output folder.")
                .replace("{folder}", &folder)
        }
        WriteProblem::InUse => {
            tr("“{file}” is in use by another program. Close it there, then render again.")
                .replace("{file}", &file)
        }
        WriteProblem::PathTooLong => tr(
            "The path “{file}” is too long. Choose a shorter output folder or file name.",
        )
        .replace("{file}", &file),
        WriteProblem::Other => tr("“{file}” could not be written. The render log has the details.")
            .replace("{file}", &file),
    }
}

#[doc(hidden)]
pub fn render_job_with(
    renderer: &mut Renderer,
    evaluator: &mut AnimEvaluator,
    stage: &Stage,
    job: &Job,
    progress: &mut dyn FnMut(usize, usize),
    preview: Option<&bae_render::export::ExportPreview<'_>>,
    callbacks: RenderCallbacks,
) -> Result<ItemStatus, RenderError> {
    let tr = callbacks.translate;
    let started = Instant::now();
    evaluator.set_proxy_use(job.proxy_use);
    evaluator.set_motion_blur(job.motion_blur);
    evaluator.set_frame_blending(job.frame_blending);
    evaluator.set_layer_switches(job.layers);
    let info = bae_motion::query::comp_info(stage, &job.comp)
        .ok_or_else(|| RenderError::Other(tr("The composition no longer exists.").to_owned()))?;
    // AE limits the range to the comp.
    let Some(range) = limited_range(job.start, job.end, info.frame_count()) else {
        return Err(RenderError::Other(
            tr("The frames are outside the composition (0–{last}).")
                .replace("{last}", &(info.frame_count() - 1).to_string()),
        ));
    };
    let frames = Frames::of(job.rate, job.frame_rate, range).skipping(job.skip);
    let times = frames.times();
    // The progress counts the frames actually rendered (the limited range).
    let total = times.len();
    // A `#` run in the name numbers the frames, one frame too (#207);
    // export_frames decides, like `bae render`.
    let request = RenderRequest {
        resolution: job.resolution.resolve(render_resolution(stage, &job.comp)),
        purpose: RenderPurpose::Final,
        depth: bae_render::BitDepth::of_bits(bae_motion::project_settings::bit_depth(stage)),
        ..RenderRequest::default()
    };
    let destinations = job
        .outputs
        .iter()
        .map(|o| {
            let path = output_path_for(Path::new(&o.output), o.format, &info.name, tr)?;
            let mut settings =
                export_settings(o, path.clone(), job.render_threads, job.audio_block);
            settings.hardware_prores = job.hardware_prores;
            settings.segment_bytes = job.movie_segment_bytes;
            settings.validate(frames.rate, &request)?;
            Ok((path, settings))
        })
        .collect::<Result<Vec<_>, RenderError>>()?;
    let mut names = std::collections::HashSet::new();
    if destinations
        .iter()
        .any(|(p, _)| !names.insert(output_key(p)))
    {
        return Err(RenderError::Other(
            tr("Output modules must use different files.").to_owned(),
        ));
    }
    let total = total * destinations.len();
    let mut first = None;
    let mut done = 0;
    let mut files = 0;
    let mut warnings: Vec<String> = crate::fonts_used::missing_fonts(stage, &job.comp)
        .iter()
        .map(|font| missing_font(stage, font, tr))
        .collect();
    let gpu = renderer.gpu().clone();
    if !gpu_runs_work(&gpu) {
        return Err(gpu_stopped(tr));
    }
    // Checked every few seconds while rendering: a render whose frames the
    // GPU no longer draws stops instead of writing black frames.
    let mut checked = Instant::now();
    let gpu_failed = AtomicBool::new(false);
    progress(0, total);
    let per_output = times.len();
    for (path, mut settings) in destinations {
        // Preferences > Output: sequences split into folders of N files.
        let segment = job
            .sequence_files_per_folder
            .filter(|limit| settings.format.is_image() && *limit < per_output);
        let segment_name = segment.map(|_| {
            let pattern = bae_render::export::explicit_pattern(&path);
            let stem =
                without_frame_run(&pattern.file_stem().unwrap_or_default().to_string_lossy());
            (pattern, stem)
        });
        // Skip existing files: the frames keep their numbers whichever of
        // them are left to render.
        let skip = job.skip_existing && settings.format.is_image();
        let mut numbered = std::borrow::Cow::Borrowed(&times);
        if skip {
            if let Some(start) = settings.start_number.take() {
                for ((number, _), n) in numbered.to_mut().iter_mut().zip(start..) {
                    *number = Some(n);
                }
            }
            if per_output > 1 || bae_render::has_frame_run(&settings.path) {
                settings.path = bae_render::export::explicit_pattern(&settings.path);
            }
        } else if job.skip_existing && path.is_file() {
            // AE: a movie cannot go on in a file that is there.
            return Err(RenderError::Other(
                tr("The file “{file}” already exists. Turn off Skip existing files, or choose another file name.")
                    .replace("{file}", &path.display().to_string()),
            ));
        }
        let start_number = settings.start_number;
        let chunk_len = segment.unwrap_or(per_output);
        let mut share = claims::Share::new();
        for (index, chunk) in numbered.chunks(chunk_len).enumerate() {
            if let Some((pattern, stem)) = &segment_name {
                // Starting # counts on through the folders.
                settings.start_number = start_number.map(|n| n + (index * chunk_len) as i64);
                settings.path = pattern
                    .with_file_name(format!("{stem}_{:04}", index + 1))
                    .join(pattern.file_name().unwrap());
            }
            let mut left = chunk;
            while !left.is_empty() {
                let began = Instant::now();
                // The files of frames that do not get written go when it
                // ends.
                let claimed = skip
                    .then(|| claims::Claims::take(&settings.path, left, share.frames()))
                    .transpose()?;
                let (others, count) = claimed
                    .as_ref()
                    .map_or((0, left.len()), |(_, others, taken)| (*others, *taken));
                // Frames others have count as done.
                if others > 0 {
                    done += others;
                    progress(done, total);
                    let number = left[0].0.unwrap_or_default();
                    first.get_or_insert_with(|| bae_render::frame_file(&settings.path, number));
                }
                let (part, later) = left[others..].split_at(count);
                left = later;
                if part.is_empty() {
                    if job.cancel.load(Ordering::Relaxed) {
                        return Ok(ItemStatus::Stopped { done, total, first });
                    }
                    continue;
                }
                let report = export_frames(
                    renderer,
                    evaluator,
                    &ExportJob {
                        stage,
                        comp: &job.comp,
                        times: part,
                        rate: frames.rate,
                        request: &request,
                        settings: &settings,
                        encoders: None,
                        preview,
                    },
                    Some(&job.cancel),
                    &mut |frame| {
                        progress(done + frame.index + 1, total);
                        if checked.elapsed() >= GPU_CHECK_INTERVAL {
                            checked = Instant::now();
                            if !gpu_runs_work(&gpu) {
                                gpu_failed.store(true, Ordering::Relaxed);
                                job.cancel.store(true, Ordering::Relaxed);
                            }
                        }
                    },
                );
                let report = match report {
                    // Footage cannot be read without a GPU either.
                    Err(RenderError::UnreadableFootage { .. }) if !gpu_runs_work(&gpu) => {
                        return Err(gpu_stopped(tr));
                    }
                    report => report?,
                };
                if gpu_failed.load(Ordering::Relaxed) || !gpu_runs_work(&gpu) {
                    return Err(gpu_stopped(tr));
                }
                if first.is_none() {
                    first = report.frames.first().map(|f| f.file.clone());
                }
                done += report.frames.len();
                files += report.stats.files;
                for w in report_warnings(stage, &report, callbacks) {
                    if !warnings.contains(&w) {
                        warnings.push(w);
                    }
                }
                if report.stopped {
                    return Ok(ItemStatus::Stopped { done, total, first });
                }
                share.took(began.elapsed());
            }
        }
    }
    Ok(ItemStatus::Done {
        files,
        first: first.unwrap_or_default(),
        seconds: started.elapsed().as_secs_f64(),
        warnings,
    })
}

/// What an export says under its item when it is done: frames that lack an
/// effect or show colour bars for footage that could not be read (not a
/// clean render), and a movie that is VBR where CBR was asked for.
#[doc(hidden)]
pub fn report_warnings(
    stage: &Stage,
    report: &bae_render::ExportReport,
    callbacks: RenderCallbacks,
) -> Vec<String> {
    let tr = callbacks.translate;
    let effects = report.failed_effects.iter();
    let footage = report.failed_footage.iter();
    let short = report.short_effects.iter();
    effects
        .map(|f| failed_effect_with(stage, f, tr))
        .chain(footage.map(|f| failed_footage_with(stage, f, tr)))
        .chain(short.map(|e| short_effect(stage, e, tr, callbacks.effect_name)))
        .chain(
            report
                .no_constant_bit_rate
                .then(|| tr(NO_CONSTANT_BIT_RATE).to_owned()),
        )
        .collect()
}

#[doc(hidden)]
pub const NO_CONSTANT_BIT_RATE: &str =
    "This computer's encoder has no constant bit rate: the movie was exported as VBR";

/// The warning for footage that was drawn as colour bars.
#[doc(hidden)]
pub fn failed_footage_with(
    stage: &Stage,
    failed: &bae_render::FailedFootage,
    tr: Translate,
) -> String {
    let names = failed.layers.iter();
    let layers: Vec<String> = names
        .map(|layer| bae_motion::query::display_name_of(stage, layer))
        .collect();
    let file = Path::new(&failed.file).file_name();
    let text = match failed.message == bae_render::FILE_IS_MISSING {
        true => tr(BARS_MISSING).to_owned(),
        false => tr(BARS_UNREADABLE).replace("{why}", tr(&failed.message)),
    };
    text.replace("{file}", &file.unwrap_or_default().to_string_lossy())
        .replace("{layers}", &layers.join(", "))
        .replace("{frames}", &bae_render::frame_spans(&failed.frames))
}

/// The warning for text drawn with another font.
fn missing_font(stage: &Stage, font: &bae_package::FontUse, tr: Translate) -> String {
    let names = font.users.iter();
    let layers: Vec<String> = names
        .map(|layer| bae_motion::query::display_name_of(stage, layer))
        .collect();
    tr(FONT_MISSING)
        .replace("{font}", &font.name)
        .replace("{layers}", &layers.join(", "))
}

#[doc(hidden)]
pub const FONT_MISSING: &str =
    "The font “{font}” is not on this computer: another one was drawn (layer {layers})";
#[doc(hidden)]
pub const BARS_MISSING: &str =
    "The file of “{file}” is missing: colour bars were rendered (layer {layers}, frames {frames})";
#[doc(hidden)]
pub const BARS_UNREADABLE: &str = "“{file}” could not be read: colour bars were rendered (layer {layers}, frames {frames}): {why}";

#[doc(hidden)]
pub const WITHOUT_OWN_BLUR: &str = "Effect “{effect}” was drawn without the motion blur it makes itself (frames {frames}): the plug-in stopped when it drew it. How the layer moves is blurred as before";

/// The warning for an effect left out of frames.
#[doc(hidden)]
pub fn failed_effect_with(
    stage: &Stage,
    failed: &bae_render::FailedEffect,
    tr: Translate,
) -> String {
    if failed.message == bae_render::TOO_MANY_SHAPES {
        let layer = PrimPath::new(&failed.effect);
        let layer = layer.map(|l| bae_motion::query::display_name_of(stage, &l));
        return tr(
            "Layer “{layer}” has too many shapes to be drawn. It is missing in frames {frames}",
        )
        .replace("{layer}", layer.as_deref().unwrap_or(&failed.effect))
        .replace("{frames}", &bae_render::frame_spans(&failed.frames));
    }
    let Some(memory) = bae_aex::effect::memory_taken(&failed.message) else {
        return failed.warning();
    };
    tr("Effect “{effect}” took {memory} of memory and was stopped before the computer ran out. Frames {frames} were rendered without it: try smaller settings")
        .replace("{effect}", &failed.effect)
        .replace("{memory}", memory)
        .replace("{frames}", &bae_render::frame_spans(&failed.frames))
}

/// The warning for an effect that drew frames with fewer pictures than its
/// settings ask for.
fn short_effect(
    stage: &Stage,
    short: &bae_render::ShortEffect,
    tr: Translate,
    effect_name: fn(&Stage, &PrimPath) -> String,
) -> String {
    let shortage = &short.shortage;
    if shortage.own_blur {
        return tr(WITHOUT_OWN_BLUR)
            .replace("{effect}", &effect_name(stage, &shortage.path))
            .replace("{frames}", &bae_render::frame_spans(&short.frames));
    }
    tr("Effect “{effect}” used {used} of the {asked} pictures its settings ask for (frames {frames}): GPU memory has no room for more")
        .replace("{effect}", &effect_name(stage, &shortage.path))
        .replace("{used}", &shortage.used.to_string())
        .replace("{asked}", &shortage.asked.to_string())
        .replace("{frames}", &bae_render::frame_spans(&short.frames))
}

/// How often a render checks that the GPU still draws ([`gpu_runs_work`]).
const GPU_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether the GPU still runs the work it is given: one pixel cleared to a
/// known colour and read back. After a command buffer runs past the GPU's
/// time limit, macOS ignores every later submission of the process ("Ignored
/// (for causing prior/excessive GPU errors)") while wgpu reports no loss:
/// every frame would read back as transparent black.
pub(crate) fn gpu_runs_work(gpu: &GpuContext) -> bool {
    use bae_gpu::wgpu;
    if gpu.is_lost() {
        return false;
    }
    let device = gpu.device();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("render queue GPU check"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("render queue GPU check"),
    });
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("render queue GPU check"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 1.0,
                    g: 0.0,
                    b: 1.0,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }));
    gpu.queue().submit([encoder.finish()]);
    bae_gpu::transfer::read_texture(gpu, &texture)
        .is_ok_and(|image| image.pixel(0, 0) == [255, 0, 255, 255])
}

/// The render's error when the GPU no longer draws ([`gpu_runs_work`]).
fn gpu_stopped(tr: Translate) -> RenderError {
    RenderError::Other(tr(GPU_STOPPED).to_owned())
}

const UNREADABLE: &str = "The render stopped at frame {frame}: the footage “{file}” could not be read ({reason}). Check the file, or import it again, then render again.";

const NO_MEMORY: &str = "There is not enough graphics memory for frame {frame}, so the render stopped there. Close other programs that use the graphics card, render at a lower resolution, or turn off Enable Multi-Frame Rendering in Preferences > Memory & CPU, then render again.";
const GPU_STOPPED: &str = "The GPU stopped drawing, so the frames would come out black. Save the project and restart BAE, then render again.";

/// What an output module writes: its file (a pattern for a sequence) and the
/// numbers of the frames.
#[doc(hidden)]
pub struct Written {
    pub format: ExportFormat,
    pub path: PathBuf,
    pub numbers: std::ops::Range<i64>,
}

impl Written {
    /// `None` without an output file.
    pub fn of(output: &QueueOutput, comp: &str, frames: Frames) -> Option<Self> {
        let path = output_path_for(Path::new(&output.output), output.format, comp, |s| s).ok()?;
        let first = output
            .start_number
            .filter(|_| output.format.is_image())
            .unwrap_or(frames.first);
        Some(Self {
            format: output.format,
            path,
            numbers: first..first + frames.count,
        })
    }

    /// Both write the same file (parts of one sequence do not).
    pub fn meets(&self, other: &Self) -> bool {
        output_key(&self.path) == output_key(&other.path)
            && (!self.format.is_image()
                || (self.numbers.start < other.numbers.end
                    && other.numbers.start < self.numbers.end))
    }
}

/// Snapshot of the render preferences when a batch starts.
#[derive(Clone, Debug, Default)]
pub struct RenderOptions {
    pub(crate) audio_block: Option<[u32; 4]>,
    pub(crate) render_threads: Option<usize>,
    pub(crate) sequence_files_per_folder: Option<usize>,
    pub(crate) sound_when_done: bool,
    pub(crate) hardware_prores: bool,
    pub(crate) movie_segment_bytes: Option<u64>,
    pub(crate) preview_output: bool,
}

impl RenderOptions {
    /// Reads only the preferences the worker and its export pipeline use.
    pub fn from_preferences(prefs: &bae_prefs::Preferences) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self {
            audio_block: bae_prefs::parse_timecode(prefs.str("audio.audio_block_duration")),
            render_threads: Some(render_threads(prefs, cores)),
            sequence_files_per_folder: prefs
                .bool("export.segment_sequences_enabled")
                .then(|| prefs.int("export.segment_sequences_files").clamp(1, 99999) as usize),
            sound_when_done: prefs.bool("export.play_sound_when_render_finishes"),
            hardware_prores: prefs.bool("export.enable_prores_hardware_encoding"),
            movie_segment_bytes: prefs.bool("export.segment_video_only_movies_enabled").then(
                || {
                    (prefs
                        .int("export.segment_video_only_movies_mb")
                        .clamp(1, 999_999) as u64)
                        << 20
                },
            ),
            preview_output: prefs.bool("export.preview_output_during_render_queue"),
        }
    }
}

/// Everything the UI adapter gathered for the background worker. No shell or
/// resource-map type crosses this boundary.
pub struct WorkerSetup {
    pub project: Option<PathBuf>,
    pub gpu: Arc<GpuContext>,
    pub providers: Vec<Arc<dyn SourceProvider>>,
    pub effects: Option<Arc<Registry<dyn bae_render::Effect>>>,
    pub feedback: Option<crate::queue::RenderFeedback>,
    pub callbacks: RenderCallbacks,
}

/// The worker: renders queued items until none is left.
pub struct WorkerInput<'a> {
    pub queue: &'a crate::SharedRenderQueue,
    pub snapshot: &'a crate::preview_snapshot::PreviewSnapshot,
    pub gpu: Arc<GpuContext>,
    pub providers: &'a [Arc<dyn SourceProvider>],
    pub effects: Option<&'a Registry<dyn bae_render::Effect>>,
    pub evaluator: AnimEvaluator,
    pub feedback: Option<&'a crate::queue::RenderFeedback>,
    pub callbacks: RenderCallbacks,
}

#[doc(hidden)]
pub fn run_worker_with_callbacks(input: WorkerInput<'_>) {
    let WorkerInput {
        queue,
        snapshot,
        gpu,
        providers,
        effects,
        mut evaluator,
        feedback,
        callbacks,
    } = input;
    let tr = callbacks.translate;
    let report = |event| {
        if let Some(feedback) = feedback {
            (feedback.0)(event);
        }
    };
    let _awake = bae_platform::KeepAwake::new("BAE renders the render queue");
    let mut last_percent = 0;
    let mut completed = 0usize;
    let mut succeeded = true;
    let count = queue.lock().batch.len().max(1);
    report(crate::RenderEvent::Progress(0));
    let stage = snapshot.restore();
    let mut renderer = Renderer::with_config(
        gpu,
        bae_render::RendererConfig {
            frame_cache_bytes: 0,
            batch: true,
            ..bae_render::RendererConfig::default()
        },
    );
    // Rendering in the background: the UI keeps getting the GPU.
    renderer.yield_to_ui(true);
    for provider in providers {
        renderer.providers_mut().register(provider.clone());
    }
    if let Some(effects) = effects {
        renderer.sync_effects(effects);
    }
    let comp_frames = |comp: &PrimPath| {
        let stage = stage.as_ref().ok()?;
        bae_motion::query::comp_info(stage, comp).map(|c| c.frame_count())
    };
    // What this render wrote: a later item does not write over it.
    let mut written: Vec<Written> = Vec::new();
    loop {
        let Some(job) = queue.lock().take_next(&comp_frames) else {
            break;
        };
        let mut log = RenderLog::new(&job, tr);
        if let Some(error) = &log.failed {
            // (The panel shows it; it renders all the same.)
            let text = tr("The render log could not be written: {error}").replace("{error}", error);
            queue.lock().error = Some(text);
        }
        // The error as reported, for the render log when the status words it
        // differently (#302).
        let mut cause = None;
        let status = match &stage {
            Err(error) => {
                cause = Some(error.clone());
                ItemStatus::Failed(
                    tr("The project could not be prepared for rendering.").to_owned(),
                )
            }
            Ok(stage) => {
                let mut progress = |done: usize, total: usize| {
                    let percent = ((100 * completed + done.saturating_mul(100) / total.max(1))
                        / count)
                        .min(100) as u8;
                    if percent != last_percent {
                        report(crate::RenderEvent::Progress(percent));
                        last_percent = percent;
                    }
                    log.progress(&job, done, total);
                    let mut q = queue.lock();
                    q.set_status(job.id, ItemStatus::Rendering { done, total });
                };
                // Preview Output During Render Queue Output: the comp's
                // viewer shows the frames as they render (AE).
                let comp = job.comp.clone();
                let show = |time: Time, target: &bae_render::OutputTarget| {
                    let mut q = queue.lock();
                    q.preview = Some(crate::RenderPreview {
                        comp: comp.clone(),
                        time,
                        view: target.view().clone(),
                        size: target.size(),
                        rect: target.rect(),
                    });
                    q.wake_repaint();
                };
                let preview = job
                    .preview_output
                    .then_some(&show as &bae_render::export::ExportPreview<'_>);
                let writes: Vec<Written> = bae_motion::query::comp_info(stage, &job.comp)
                    .and_then(|info| {
                        let range = limited_range(job.start, job.end, info.frame_count())?;
                        let frames = Frames::of(job.rate, job.frame_rate, range);
                        Some((info.name, frames.skipping(job.skip)))
                    })
                    .into_iter()
                    .flat_map(|(name, frames)| {
                        job.outputs
                            .iter()
                            .filter_map(move |o| Written::of(o, &name, frames))
                    })
                    .collect();
                if let Some(item) = queue.lock().item_mut(job.id) {
                    item.written = writes.iter().map(|w| w.path.clone()).collect();
                }
                let taken = writes
                    .iter()
                    .filter(|_| !job.skip_existing)
                    .find(|w| written.iter().any(|o| o.meets(w)));
                let result = match taken {
                    Some(taken) => Err(RenderError::Other(
                        tr("Another item of this render just wrote “{file}”. Choose another file name.")
                            .replace("{file}", &taken.path.display().to_string()),
                    )),
                    None => render_job_with(
                        &mut renderer,
                        &mut evaluator,
                        stage,
                        &job,
                        &mut progress,
                        preview,
                        callbacks,
                    ),
                };
                if result.is_ok() {
                    written.extend(writes);
                }
                match result {
                    Ok(status) => status,
                    Err(error) => {
                        let message = failure_message(&error, tr);
                        cause = Some(error.to_string());
                        ItemStatus::Failed(message)
                    }
                }
            }
        };
        completed += 1;
        succeeded &= matches!(status, ItemStatus::Done { .. });
        if let Some(cause) = &cause {
            tracing::warn!("rendering {} failed: {cause}", job.comp);
        }
        let log_file = log.finish(&job, &status, cause.as_deref());
        let mut q = queue.lock();
        if let Some(it) = q.item_mut(job.id) {
            it.log_file = log_file;
        }
        if q.items()
            .iter()
            .any(|item| item.id == job.id && item.notify)
            && q.repaint.is_some()
        {
            q.wake_attention();
        }
        q.set_status(job.id, status);
    }
    let mut q = queue.lock();
    let finished = succeeded && completed == count;
    report(crate::RenderEvent::Finished {
        succeeded: finished,
    });
    if finished && q.sound_when_done {
        bae_platform::alert_sound();
    }
    q.running = false;
    q.batch.clear();
    q.preview = None;
    q.wake_repaint();
}

/// Starts rendering the queued items on a named background thread, one after
/// another. Returns `Ok(())` without starting when already rendering or when
/// nothing is queued. `take_snapshot` runs on the caller's thread once the
/// batch has begun; the worker restores it on the background thread.
#[doc(hidden)]
pub fn start_render(
    queue: &crate::SharedRenderQueue,
    stage: &Stage,
    take_snapshot: impl FnOnce(&Stage) -> crate::preview_snapshot::PreviewSnapshot,
    setup: WorkerSetup,
    options: RenderOptions,
    on_finished: Option<FinishedCallback>,
) -> Result<(), String> {
    {
        let mut q = queue.lock();
        q.follow(stage);
        if !q.begin() {
            return Ok(());
        }
        q.apply_options(options);
    }
    let snapshot = take_snapshot(stage);
    let batch = queue.lock().batch.clone();
    let worker_queue = queue.clone();
    let worker = std::thread::Builder::new()
        .name("bae-render-queue".into())
        .spawn(move || {
            // No text goes to a file in another font because the fonts are still looked for.
            bae_text::read_font_names();
            let WorkerSetup {
                project,
                gpu,
                providers,
                effects,
                feedback,
                callbacks,
            } = setup;
            let evaluator = AnimEvaluator::new(None)
                .with_assets(bae_render::AssetFiles::open(project.as_deref()))
                .only_seen();
            run_worker_with_callbacks(WorkerInput {
                queue: &worker_queue,
                snapshot: &snapshot,
                gpu,
                providers: &providers,
                effects: effects.as_deref(),
                evaluator,
                feedback: feedback.as_ref(),
                callbacks,
            });
            if let Some(on_finished) = on_finished {
                on_finished(&worker_queue, &batch);
            }
        });
    let mut q = queue.lock();
    match worker {
        Ok(_) => {
            q.started_since_autosave = true;
            Ok(())
        }
        Err(error) => {
            q.running = false;
            q.batch.clear();
            Err(error.to_string())
        }
    }
}

/// The composition's resolution pixel step, as the renderer uses it.
fn render_resolution(stage: &Stage, comp: &PrimPath) -> u32 {
    match stage
        .prim(comp)
        .and_then(|v| bae_motion::query::static_value(&v, "resolution"))
    {
        Some(Value::Vec2([h, _])) => (h as u32).max(1),
        _ => 1,
    }
}
