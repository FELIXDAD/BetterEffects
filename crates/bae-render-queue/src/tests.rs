//! Core queue, scheduler, export and cancellation tests moved with the runtime.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::*;
use bae_gpu::GpuContext;
use bae_model::{FrameRate, PrimPath, Project, Stage, Time, TimeRange, Value};
use bae_motion::query::CompInfo;
use bae_render::{AnimEvaluator, ExportAlpha, ExportFormat, ProxyUse, RenderError, Renderer};

fn comp_info(path: &str, name: &str) -> CompInfo {
    CompInfo {
        path: PrimPath::new(path).unwrap(),
        name: name.into(),
        width: 40,
        height: 24,
        pixel_aspect: 1.0,
        frame_rate: FrameRate::FPS_30,
        duration: Time::ONE_SECOND,
        // Frames 3–8: the work area's end is exclusive.
        work_area: TimeRange::new(
            FrameRate::FPS_30.frame_to_time(3),
            FrameRate::FPS_30.frame_to_time(9),
        ),
        bg_color: [0.0, 0.0, 0.0, 1.0],
        display_start: Time::ZERO,
    }
}

fn project() -> (Stage, PrimPath) {
    let mut b = bae_render::fixture::SceneBuilder::new();
    let comp = b
        .comp("main", 40, 24, FrameRate::FPS_30, Time::ONE_SECOND)
        .unwrap();
    let solid = b
        .solid_layer(&comp, "red", [1.0, 0.0, 0.0, 1.0], [10, 10], [0.0, 0.0])
        .unwrap();
    b.key(
        &solid,
        "transform:position",
        Time::ZERO,
        Value::Vec3([5.0, 5.0, 0.0]),
    )
    .unwrap();
    b.key(
        &solid,
        "transform:position",
        Time::ONE_SECOND,
        Value::Vec3([35.0, 19.0, 0.0]),
    )
    .unwrap();
    let stage = Project::from_stage(b.into_stage()).stage;
    (stage, comp)
}

fn gpu() -> Option<Arc<GpuContext>> {
    bae_gpu::testing::shared_context()
}

fn render_job(
    renderer: &mut Renderer,
    evaluator: &mut AnimEvaluator,
    stage: &Stage,
    job: &Job,
    progress: &mut dyn FnMut(usize, usize),
    preview: Option<&bae_render::export::ExportPreview<'_>>,
) -> Result<ItemStatus, RenderError> {
    render_job_with(
        renderer,
        evaluator,
        stage,
        job,
        progress,
        preview,
        RenderCallbacks::plain(),
    )
}

fn run_worker(
    queue: &SharedRenderQueue,
    snapshot: &preview_snapshot::PreviewSnapshot,
    gpu: Arc<GpuContext>,
    providers: &[Arc<dyn bae_render::SourceProvider>],
    effects: Option<&bae_app::Registry<dyn bae_render::Effect>>,
    evaluator: AnimEvaluator,
    feedback: Option<&RenderFeedback>,
) {
    run_worker_with_callbacks(WorkerInput {
        queue,
        snapshot,
        gpu,
        providers,
        effects,
        evaluator,
        feedback,
        callbacks: RenderCallbacks::plain(),
    });
}

/// Composition ▸ Add Output Module: one module more on each render item
/// selected in the panel, none on the others.
#[test]
fn add_output_module_on_the_selected_items() {
    let mut q = RenderQueue::default();
    let dir = Path::new("/tmp");
    let a = q.add(&comp_info("/comps/a", "A"), dir);
    let b = q.add(&comp_info("/comps/b", "B"), dir);
    q.selected = vec![b];
    q.add_output_to_selected();
    let outputs = |q: &RenderQueue, id| q.items.iter().find(|i| i.id == id).unwrap().outputs.len();
    assert_eq!((outputs(&q, a), outputs(&q, b)), (1, 2));
}

/// An item queued on the work area, or set to the whole comp, renders what
/// that is when it renders; a custom time span keeps its times, also one
/// that is the work area now; a rendered item keeps its frames (AE 26.2.1).
#[test]
fn a_queued_item_follows_its_comp() {
    let mut comp = comp_info("/comps/a", "A");
    let mut q = RenderQueue::default();
    let dir = Path::new("output");
    let [work, all, custom, equal, still, done] = [0; 6].map(|_| q.add(&comp, dir));
    let half = Time(Time::ONE_SECOND.0 / 2);
    let mut set = |id, span| q.item_mut(id).unwrap().set_time_span(span, &comp);
    set(all, Span::Composition);
    set(custom, Span::Custom(half, Time::ONE_SECOND));
    set(equal, Span::frames(FrameRate::FPS_30, (3, 8)));
    // Frames set by themselves are a custom span.
    (
        q.item_mut(still).unwrap().start,
        q.item_mut(still).unwrap().end,
    ) = (6, 6);
    q.item_mut(done).unwrap().status = ItemStatus::Failed(String::new());
    let ids = [work, all, custom, equal, still, done];
    let frames =
        |q: &mut RenderQueue| ids.map(|i| q.item_mut(i).map(|i| (i.start, i.end)).unwrap());
    let before = [(3, 8), (0, 29), (15, 29), (3, 8), (6, 6), (3, 8)];
    assert_eq!(frames(&mut q), before);
    let follow = |q: &mut RenderQueue, comp: &CompInfo| {
        for id in ids {
            q.item_mut(id).unwrap().follow(comp);
        }
    };
    follow(&mut q, &comp);
    assert_eq!(frames(&mut q), before);

    comp.work_area = TimeRange::new(Time::ZERO, half);
    comp.duration = Time(half.0 * 4);
    comp.name = "Renamed".into();
    follow(&mut q, &comp);
    assert_eq!(
        frames(&mut q),
        [(0, 14), (0, 59), (15, 29), (3, 8), (6, 6), (3, 8)]
    );
    // At half the frame rate a custom span is as long as before.
    comp.frame_rate = FrameRate::from_fps(15.0);
    follow(&mut q, &comp);
    assert_eq!(
        frames(&mut q),
        [(0, 6), (0, 29), (7, 14), (1, 3), (3, 3), (3, 8)]
    );
    let item = q.item_mut(work).unwrap();
    assert_eq!(
        (item.rate.as_f64(), item.comp_name.as_str()),
        (15.0, "Renamed")
    );
    assert_eq!(item.time_span(), Span::WorkArea);
}

/// Composition ▸ Pre-render… (AE 26.2.1): Best Settings over the work
/// area, the Pre-Render Default output module (Lossless) into the file
/// picked, and Post-Render Action ▸ Import & Replace Usage of the comp;
/// Add to Render Queue has none.
#[test]
fn pre_render_queues_lossless_with_import_and_replace_usage() {
    let mut q = RenderQueue::default();
    let comp = comp_info("/comps/a", "Main");
    let plain = q.add(&comp, Path::new("/renders"));
    let id = q.add_pre_render(&comp, Path::new("/renders/Main.mov"));
    assert_eq!(q.item_mut(plain).unwrap().post_render, PostRender::None);
    let item = q.item_mut(id).unwrap();
    assert_eq!(
        item.post_render,
        PostRender::ImportReplace(comp.path.clone())
    );
    assert_eq!(om_template(&item.outputs[0]), Some("Lossless"));
    assert_eq!((item.start, item.end), (3, 8));
    assert_eq!(item.resolution, QueueResolution::Full);
    assert_eq!(item.proxy_use, ProxyUse::None);
    assert_eq!(
        Path::new(&item.outputs[0].output),
        Path::new("/renders/Main.mov")
    );
}

/// Export ▸ Enable Hardware Accelerated Encoding for ProRes reaches the
/// jobs of the batch (and from them the encoder settings).
#[test]
fn the_prores_hardware_preference_reaches_the_job() {
    for on in [true, false] {
        let mut q = RenderQueue::default();
        q.add(&comp_info("/comps/a", "A"), Path::new("/renders"));
        q.hardware_prores = on;
        assert!(q.begin());
        assert_eq!(q.take_next(&|_| Some(30)).unwrap().hardware_prores, on);
    }
}

#[test]
fn unchecked_items_are_not_rendered() {
    let mut q = RenderQueue::default();
    let dir = Path::new("/renders");
    let a = q.add(&comp_info("/comps/a", "A"), dir);
    let b = q.add(&comp_info("/comps/b", "B"), dir);
    q.item_mut(a).unwrap().render = false;
    assert_eq!(q.queued(), 1);
    assert!(q.begin());
    let job = q.take_next(&|_| Some(30)).unwrap();
    assert_eq!(job.id, b, "A is unchecked (AE: Unqueued)");
    assert!(q.items()[1].started.is_some());
    assert!(q.take_next(&|_| Some(30)).is_none());
}

#[test]
fn duplicate_and_add_output_keep_module_settings_and_allocate_independent_paths() {
    let mut queue = RenderQueue::default();
    let id = queue.add_with_format(
        &comp_info("/comps/a", "A"),
        Path::new("renders"),
        ExportFormat::Png,
    );
    queue.add_output(id);
    queue.items[0].outputs[1].set_format(ExportFormat::Tiff);
    let paths = |item: &QueueItem| {
        item.outputs
            .iter()
            .map(|output| output.output.clone())
            .collect::<Vec<_>>()
    };
    let original = paths(&queue.items[0]);
    assert_ne!(original[0], original[1]);
    queue.duplicate(id, false);
    let unique = paths(&queue.items[1]);
    assert!(
        unique
            .iter()
            .all(|path| !original.contains(path) && path.contains("[####]"))
    );
    queue.duplicate(id, true);
    assert_eq!(paths(&queue.items[1]), original);
    assert_eq!(queue.items[2].outputs[1].format, ExportFormat::Tiff);
}

#[test]
fn queue_bookkeeping() {
    let mut q = RenderQueue::default();
    let dir = Path::new("/renders");
    let a = q.add(&comp_info("/comps/main", "Main: v2"), dir);
    let b = q.add(&comp_info("/comps/other", "Other"), dir);
    let item = &q.items()[0];
    assert_eq!((item.start, item.end, item.frame_count()), (3, 8, 6));
    let first = &item.outputs[0];
    if cfg!(any(target_os = "macos", windows)) {
        assert_eq!(first.format, ExportFormat::H264);
        assert_eq!(
            PathBuf::from(&first.output),
            dir.join("Main_ v2/Main_ v2.mp4")
        );
    } else {
        assert_eq!(first.format, ExportFormat::Png);
        assert_eq!(
            PathBuf::from(&first.output),
            dir.join("Main_ v2/Main_ v2_[####].png")
        );
    }
    q.item_mut(a).unwrap().outputs[0].set_format(ExportFormat::Tiff);
    assert!(q.items()[0].outputs[0].output.ends_with("_[####].tif"));
    assert_eq!(q.queued(), 2);

    // Taking a job marks it rendering; it cannot be removed meanwhile.
    assert!(q.begin());
    assert!(!q.begin(), "already rendering");
    let late = q.add(&comp_info("/comps/late", "Late"), dir);
    let job = q.take_next(&|_| Some(30)).unwrap();
    assert_eq!((job.id, job.start, job.end), (a, 3, 8));
    assert!(matches!(
        q.items()[0].status,
        ItemStatus::Rendering { done: 0, total: 6 }
    ));
    assert!(!q.remove(a));
    q.cancel(a);
    assert!(
        job.cancel.load(Ordering::Relaxed),
        "the worker sees the stop"
    );

    // A queued item that is stopped is canceled; it can be queued again.
    q.cancel(b);
    assert_eq!(
        q.items()[1].status,
        ItemStatus::Stopped {
            done: 0,
            total: 6,
            first: None
        }
    );
    q.requeue(b);
    assert_eq!(q.items()[1].status, ItemStatus::Queued);
    assert!(!q.items()[1].cancel.load(Ordering::Relaxed));
    // Queued after Render was pressed: waits for the next render.
    assert!(q.take_next(&|_| Some(30)).is_none());
    assert_eq!(q.items()[2].status, ItemStatus::Queued);
    assert!(q.remove(late));
    assert!(q.remove(b));
    assert_eq!(q.items().len(), 1);
    assert_eq!(sanitize("  ../a#b  "), "_a_b");
    assert_eq!(sanitize("..."), "comp");
}

/// #302: the render log keeps the error as reported when the status
/// words it for the user.
#[test]
fn the_render_log_keeps_the_reported_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut q = RenderQueue::default();
    q.add_with_format(
        &comp_info("/comps/main", "Main"),
        dir.path(),
        ExportFormat::Png,
    );
    assert!(q.begin());
    let job = q.take_next(&|_| Some(30)).unwrap();
    let error = RenderError::Write {
        path: dir.path().join("满 盘.mov"),
        source: std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            "AVAssetWriter: cannot append a frame: Disk Full",
        ),
    };
    let status = ItemStatus::Failed(failure_message(&error, |s| s));
    let log = RenderLog::new(&job, |s| s)
        .finish(&job, &status, Some(&error.to_string()))
        .expect("a failed render writes its log");
    let text = std::fs::read_to_string(log).unwrap();
    assert!(text.contains("There is not enough disk space"), "{text}");
    assert!(
        text.contains("AVAssetWriter: cannot append a frame: Disk Full"),
        "{text}"
    );
}

/// Preview Output During Render Queue Output: the render hands out
/// pictures of the frames as they render (the first at once, then at
/// most every `PREVIEW_INTERVAL`), comp-sized, at their times.
#[test]
fn rendering_hands_out_preview_pictures() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
    q.item_mut(id).unwrap().outputs[0].output =
        dir.path().join("f_####.png").to_string_lossy().into_owned();
    q.preview_output = true;
    assert!(q.begin());
    let job = q
        .take_next(&|c| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count()))
        .unwrap();
    assert!(job.preview_output);
    let shown = std::sync::Mutex::new(Vec::new());
    let show = |time: Time, target: &bae_render::OutputTarget| {
        shown.lock().unwrap().push((time, target.size()));
    };
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    render_job(
        &mut renderer,
        &mut evaluator,
        &stage,
        &job,
        &mut |_, _| {},
        Some(&show),
    )
    .unwrap();
    let shown = shown.into_inner().unwrap();
    assert!(!shown.is_empty());
    assert_eq!(shown[0], (Time::ZERO, [40, 24]));
    assert!(shown.iter().all(|(t, _)| *t < Time::ONE_SECOND));
}

/// Stop keeps the frames rendered before it (AE): the item shows
/// "Stopped (N/M frames)" and the N files are on disk.
#[test]
fn stop_keeps_the_rendered_frames() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
    q.item_mut(id).unwrap().outputs[0].output = dir
        .path()
        .join("stop/f_####.png")
        .to_string_lossy()
        .into_owned();
    assert!(q.begin());
    let job = q
        .take_next(&|c| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count()))
        .unwrap();
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let cancel = job.cancel.clone();
    let status = render_job(
        &mut renderer,
        &mut evaluator,
        &stage,
        &job,
        &mut |done, _| {
            if done == 5 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
    .unwrap();
    let ItemStatus::Stopped { done, total, first } = status else {
        panic!("{status:?}");
    };
    assert_eq!(total, 30);
    assert!((5..30).contains(&done), "{done}");
    assert_eq!(first, Some(dir.path().join("stop/f_0000.png")));
    let on_disk = std::fs::read_dir(dir.path().join("stop")).unwrap().count();
    assert_eq!(on_disk, done, "every rendered frame is kept");
}

#[test]
fn progress_counts_the_limited_range_from_the_start() {
    // #157: 1780–1900 of an 1800-frame comp renders 20 frames. The item
    // shows “0 / 20” as soon as the worker takes it, not “0 / 121” until
    // render_job has limited the range.
    let mut q = RenderQueue::default();
    let dir = Path::new("/renders");
    let add = |q: &mut RenderQueue, comp: &str, start: i64, end: i64| {
        let id = q.add(&comp_info(comp, "C"), dir);
        let item = q.item_mut(id).unwrap();
        (item.start, item.end) = (start, end);
        id
    };
    let past_end = add(&mut q, "/comps/long", 1780, 1900);
    let outside = add(&mut q, "/comps/long", 1900, 1950);
    let gone = add(&mut q, "/comps/deleted", 0, 10);
    let frames = |c: &PrimPath| (c.as_str() == "/comps/long").then_some(1800);
    assert!(q.begin());
    let status = |q: &RenderQueue, id: u64| {
        q.items()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .status
            .clone()
    };
    for (id, total) in [(past_end, 20), (outside, 0), (gone, 0)] {
        let job = q.take_next(&frames).unwrap();
        assert_eq!(job.id, id);
        assert_eq!(status(&q, id), ItemStatus::Rendering { done: 0, total });
    }
    // render_job uses the same limits.
    assert_eq!(limited_range(1780, 1900, 1800), Some((1780, 1799)));
    assert_eq!(limited_range(-5, 3, 10), Some((0, 3)));
    assert_eq!(limited_range(10, 20, 10), None);
    assert_eq!(limited_range(4, 4, 10), Some((4, 4)));
}

/// #207: one frame of a `[####]` / `####` output is numbered (AE); a name
/// without `#` stays a single image.
#[test]
fn one_frame_of_a_pattern_gets_its_number() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let outputs = ["a_[####].png", "b_####.png", "still.png"];
    for name in outputs {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let item = q.item_mut(id).unwrap();
        item.outputs[0].output = dir.path().join(name).to_string_lossy().into_owned();
        (item.start, item.end) = (5, 5);
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(
            matches!(status, ItemStatus::Done { files: 1, .. }),
            "{status:?}"
        );
    }
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["a_0005.png", "b_0005.png", "still.png"]);
}

#[test]
fn wav_queue_writes_only_requested_samples_and_preserves_output_on_cancel() {
    use bae_media::{AudioSource, FileAudio};
    use bae_model::{AuthorId, CommandRegistry};
    use serde_json::json;
    let Some(gpu) = gpu() else { return };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.wav");
    let output = dir.path().join("mix.wav");
    let mut wav = bae_media::wav::WavWriter::create(&source, 48_000).unwrap();
    for pair in [[0.0, 0.0], [0.25, -0.5], [0.5, -0.25]] {
        wav.write(&vec![pair; 1600]).unwrap();
    }
    wav.finish().unwrap();
    let (mut stage, comp) = project();
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let author = AuthorId::new("test:wav").unwrap();
    registry.execute(&mut stage,&author,"item.import",json!({"files":[{"path":source,"name":"source.wav","attrs":{"has_audio":{"type":"bool","value":true}}}]})).unwrap();
    let asset = stage
        .children(&PrimPath::new(bae_motion::query::ASSETS_FOLDER).unwrap())
        .into_iter()
        .find(|p| bae_motion::query::display_name_of(&stage, p) == "source.wav")
        .unwrap();
    registry
        .execute(
            &mut stage,
            &author,
            "layer.create",
            json!({"comp":comp,"source":asset,"kind":"audio"}),
        )
        .unwrap();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut queue = RenderQueue::default();
    let id = queue.add(&info, dir.path());
    let item = queue.item_mut(id).unwrap();
    item.outputs[0].set_format(ExportFormat::Wav);
    item.outputs[0].output = output.to_string_lossy().into_owned();
    (item.start, item.end) = (1, 2);
    assert!(queue.begin());
    let job = queue.take_next(&|_| Some(info.frame_count())).unwrap();
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let status = render_job(
        &mut renderer,
        &mut evaluator,
        &stage,
        &job,
        &mut |_, _| {},
        None,
    )
    .unwrap();
    assert!(
        matches!(status, ItemStatus::Done { files: 1, .. }),
        "{status:?}"
    );
    let mut decoded = FileAudio::open(&output).unwrap();
    let pcm = decoded.read(0, 4800).unwrap();
    assert_eq!(
        (pcm.frames(), pcm.sample_rate, pcm.channels),
        (3200, 48000, 2)
    );
    assert_eq!(&pcm.samples[..2], &[0.25, -0.5]);
    assert_eq!(&pcm.samples[3198..3202], &[0.25, -0.5, 0.5, -0.25]);
    drop(decoded);
    let original = std::fs::read(&output).unwrap();
    let cancel = job.cancel.clone();
    let status = render_job(
        &mut renderer,
        &mut evaluator,
        &stage,
        &job,
        &mut |done, _| {
            if done == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
    .unwrap();
    assert!(matches!(status, ItemStatus::Stopped { .. }));
    assert_eq!(std::fs::read(output).unwrap(), original);
}

#[test]
fn default_output_dir_is_the_videos_folder() {
    let videos = PathBuf::from("D:/Media/Videos");
    let home = PathBuf::from("C:/Users/a");
    assert_eq!(
        output_dir_from(Some(videos.clone()), Some(home.clone())),
        videos
    );
    assert_eq!(output_dir_from(None, Some(home.clone())), home);
    assert_eq!(output_dir_from(None, None), PathBuf::from("."));
    // The system's own videos folder (Windows: the known folder, which
    // may live anywhere; macOS: ~/Movies).
    let dir = default_output_dir();
    assert_eq!(
        Some(dir.clone()),
        bae_platform::dirs::videos_dir().or(bae_platform::dirs::home_dir())
    );
    #[cfg(target_os = "macos")]
    assert_eq!(dir, bae_platform::dirs::home_dir().unwrap().join("Movies"));
    #[cfg(windows)]
    assert!(
        !dir.ends_with("Movies"),
        "{} is not the Videos known folder",
        dir.display()
    );
}

#[test]
fn clearing_for_another_project_stops_and_empties() {
    let mut q = RenderQueue::default();
    q.add(&comp_info("/comps/a", "A"), Path::new("/r"));
    q.add(&comp_info("/comps/b", "B"), Path::new("/r"));
    assert!(q.begin());
    let job = q.take_next(&|_| Some(30)).unwrap();
    q.clear();
    assert!(q.items().is_empty());
    assert!(job.cancel.load(Ordering::Relaxed), "the running item stops");
    assert!(
        q.take_next(&|_| Some(30)).is_none(),
        "nothing left to render"
    );
}

#[test]
fn reserves_cpu_capacity_for_other_applications() {
    let mut prefs = bae_prefs::Preferences::default();
    prefs.set("memory_cpu.reserved_cpu_power_percent", 25);
    assert_eq!(render_threads(&prefs, 16), 12);
    assert_eq!(render_threads(&prefs, 1), 1);
    prefs.set("memory_cpu.enable_multi_frame_rendering", false);
    assert_eq!(render_threads(&prefs, 16), 1);
}

#[test]
fn output_module_maps_to_export_settings() {
    let module = |format, channels| QueueOutput {
        channels,
        bit_rate_mbps: 12.5,
        ..QueueOutput::new(format, "/r/x".into(), Default::default())
    };
    let map = |m: &QueueOutput| {
        export_settings(
            m,
            PathBuf::from("/r/x"),
            Some(1),
            Some(FrameRate::FPS_30.frame_to_time(12)),
        )
    };
    let s = |format, channels| map(&module(format, channels));
    let png = s(ExportFormat::Png, Channels::RgbAlpha);
    assert_eq!(png.audio_block, FrameRate::FPS_30.frame_to_time(12));
    assert_eq!((png.threads, png.frames_in_flight), (Some(1), 1));
    assert_eq!((png.alpha, png.bit_rate), (ExportAlpha::Straight, None));
    assert_eq!(
        s(ExportFormat::Png, Channels::Rgb).alpha,
        ExportAlpha::Background
    );
    // Bitrate Encoding: CBR where the format has the option.
    let constant = |format| {
        let mut module = module(format, Channels::Rgb);
        module.constant_bit_rate = true;
        (module.plain(), map(&module).constant_bit_rate)
    };
    assert!(!s(ExportFormat::H264, Channels::Rgb).constant_bit_rate);
    assert_eq!(constant(ExportFormat::H264), (false, true));
    assert_eq!(constant(ExportFormat::Hevc), (false, true));
    assert_eq!(constant(ExportFormat::QuickTimeH264), (true, false));
    assert_eq!(constant(ExportFormat::Png), (true, false));
    // H.264 has no alpha: RGB over the background whatever is asked.
    let h264 = s(ExportFormat::H264, Channels::RgbAlpha);
    assert_eq!(
        (h264.alpha, h264.bit_rate),
        (ExportAlpha::Background, Some(12_500_000))
    );
    // AE's Color: Premultiplied (Matted) unless Straight is picked; PNG
    // alpha is always straight, OpenEXR's premultiplied.
    let p4444 = s(ExportFormat::ProRes4444, Channels::RgbAlpha);
    assert_eq!(
        (p4444.alpha, p4444.bit_rate),
        (ExportAlpha::Premultiplied, None)
    );
    let mut straight = module(ExportFormat::QuickTimeAnimation, Channels::RgbAlpha);
    straight.straight = true;
    assert_eq!(map(&straight).alpha, ExportAlpha::Straight);
    // Only ProRes 4444 with premultiplied alpha is told of.
    for format in FORMATS.iter().copied() {
        let deep = matches!(
            format,
            ExportFormat::ProRes4444 | ExportFormat::ProRes4444Xq
        );
        assert_eq!(read_as_straight(format, Channels::RgbAlpha, false), deep);
        assert!(!read_as_straight(format, Channels::RgbAlpha, true));
        assert!(!read_as_straight(format, Channels::Rgb, false));
    }
    let mut exr = module(ExportFormat::Exr, Channels::RgbAlpha);
    exr.straight = true;
    assert_eq!(map(&exr).alpha, ExportAlpha::Premultiplied);
    // RGB with Straight colour: unmatted; Alpha: the alpha as grey.
    let mut unmatted = module(ExportFormat::Tiff, Channels::Rgb);
    unmatted.straight = true;
    assert_eq!(map(&unmatted).alpha, ExportAlpha::Unmatted);
    assert_eq!(
        s(ExportFormat::Png, Channels::Alpha).alpha,
        ExportAlpha::AlphaOnly
    );
    // Depth, compression and Starting #.
    let png = s(ExportFormat::Png, Channels::Rgb);
    assert_eq!(
        (png.bits, png.compression, png.start_number),
        (Some(8), None, None)
    );
    let mut deep = module(ExportFormat::Tiff, Channels::Rgb);
    (deep.bits, deep.compression, deep.start_number) = (16, Some("lzw".into()), Some(101));
    let deep = map(&deep);
    assert_eq!(
        (deep.bits, deep.compression.as_deref(), deep.start_number),
        (Some(16), Some("lzw"), Some(101))
    );
    let exr = s(ExportFormat::Exr, Channels::Rgb);
    assert_eq!(
        (exr.bits, exr.compression.as_deref()),
        (Some(16), Some("piz"))
    );
    // Movies have no Starting #.
    let mut movie = module(ExportFormat::H264, Channels::Rgb);
    movie.start_number = Some(5);
    assert_eq!(map(&movie).start_number, None);
    assert_eq!(map(&movie).bits, None);
    // HEVC: Main (8) or Main 10, with the target bit rate.
    for format in [ExportFormat::Hevc, ExportFormat::QuickTimeHevc] {
        let mut hevc = module(format, Channels::Rgb);
        hevc.bit_rate_mbps = 70.0;
        assert_eq!(map(&hevc).bits, Some(8));
        hevc.bits = 10;
        let hevc = map(&hevc);
        assert_eq!((hevc.bits, hevc.bit_rate), (Some(10), Some(70_000_000)));
    }
}

/// The same queued jobs use the system encoders on both desktops.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn renders_available_movies() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let comp = scene
        .comp("main", 320, 240, FrameRate::FPS_30, Time::ONE_SECOND)
        .unwrap();
    let stage = Project::from_stage(scene.into_stage()).stage;
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let formats: Vec<_> = [
        ExportFormat::H264,
        ExportFormat::ProRes4444,
        ExportFormat::ProRes422,
        #[cfg(any(windows, target_os = "macos"))]
        ExportFormat::QuickTimeH264,
        #[cfg(any(windows, target_os = "macos"))]
        ExportFormat::QuickTimeHevc,
        ExportFormat::Hevc,
    ]
    .into_iter()
    .filter(|&format| format_available(format))
    .collect();
    if formats.is_empty() {
        eprintln!("SKIP: no system movie encoder");
        return;
    }
    for &format in &formats {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let item = q.item_mut(id).unwrap();
        item.outputs[0].set_format(format);
        item.outputs[0].output = dir
            .path()
            .join(format!("m_{}.{}", format.name(), format.extension()))
            .to_string_lossy()
            .into_owned();
        (item.start, item.end) = (0, 9);
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(
            matches!(status, ItemStatus::Done { .. }),
            "{:?}: {status:?}",
            job.outputs[0].format
        );
    }
    for format in formats {
        let file = dir
            .path()
            .join(format!("m_{}.{}", format.name(), format.extension()));
        let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        assert!(len > 0, "{} not written", file.display());
    }
}

/// JPEG Sequence: RGB over the background, the quality of JPEG Options.
#[test]
fn jpeg_sequences_are_written() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let queue = SharedRenderQueue::default();
    {
        let mut q = queue.lock();
        for (name, quality) in [("high", None), ("low", Some("q1"))] {
            let id = q.add_with_format(&info, dir.path(), ExportFormat::Jpeg);
            let item = q.item_mut(id).unwrap();
            (item.start, item.end) = (0, 1);
            let module = &mut item.outputs[0];
            assert_eq!(module.channels, Channels::Rgb);
            assert!(module.output.ends_with("_[####].jpg"), "{}", module.output);
            module.output = dir
                .path()
                .join(format!("{name}_[####].jpg"))
                .to_string_lossy()
                .into();
            module.compression = quality.map(str::to_owned);
        }
        // What is left of another format's options is not a quality.
        let stale = &mut q.items[0].outputs[0];
        stale.compression = Some("lzw".into());
        assert_eq!(
            export_settings(stale, "a.jpg".into(), None, None).compression,
            None
        );
        assert!(q.begin());
    }
    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    run_worker(
        &queue,
        &snapshot,
        gpu,
        &[],
        None,
        AnimEvaluator::new(None),
        None,
    );
    for item in queue.lock().items() {
        assert!(
            matches!(item.status, ItemStatus::Done { files: 2, .. }),
            "{:?}",
            item.status
        );
    }
    let read = |name: &str| std::fs::read(dir.path().join(name)).unwrap();
    for name in ["high_0000.jpg", "high_0001.jpg", "low_0001.jpg"] {
        assert_eq!(read(name)[..3], [0xFF, 0xD8, 0xFF], "{name}");
    }
    assert!(read("low_0001.jpg").len() <= read("high_0001.jpg").len());
    let mut source = bae_media::MediaFormats::builtin()
        .open(&dir.path().join("high_0000.jpg"), &Default::default())
        .unwrap();
    let frame = source.decode_cpu(&bae_media::FrameRequest::new(0)).unwrap();
    assert_eq!((frame.width, frame.height), (info.width, info.height));
}

/// #225: a new PNG item writes RGB (opaque, transparent areas over the
/// comp background) like AE; RGB + Alpha keeps them transparent.
#[test]
fn png_defaults_to_rgb_and_rgb_alpha_keeps_transparency() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    for (name, channels) in [("rgb", None), ("alpha", Some(Channels::RgbAlpha))] {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let item = q.item_mut(id).unwrap();
        assert_eq!(
            (item.outputs[0].format, item.outputs[0].channels),
            (ExportFormat::Png, Channels::Rgb)
        );
        if let Some(c) = channels {
            item.outputs[0].channels = c;
        }
        item.outputs[0].output = dir
            .path()
            .join(format!("{name}.png"))
            .to_string_lossy()
            .into_owned();
        (item.start, item.end) = (0, 0);
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
    }
    // The fixture's solid covers the top-left 10×10 of a 40×24 comp; the
    // bottom-right corner is empty.
    let corner = |file: &str| {
        let (w, h, px) = bae_render::png_out::read_rgba8(&dir.path().join(file)).unwrap();
        let i = (((h - 1) * w + (w - 1)) * 4) as usize;
        px[i..i + 4].to_vec()
    };
    assert_eq!(corner("rgb.png"), [0, 0, 0, 255], "RGB: over black");
    assert_eq!(corner("alpha.png")[3], 0, "RGB + Alpha: transparent");
}

/// Bitrate Encoding reaches the encoder: a picture that stands still,
/// rendered through the queue, is a small movie as VBR, 1 pass and has
/// the whole rate as CBR.
#[cfg(target_vendor = "apple")]
#[test]
fn bitrate_encoding_is_what_gets_written() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    // Macs without a constant bit rate in their encoder cap the rate
    // instead: nothing to tell apart here.
    let mut probe = bae_media::EncodeSettings::new(
        dir.path().join("probe.mp4"),
        bae_media::VideoCodec::H264,
        640,
        360,
        FrameRate::FPS_30,
    );
    (probe.bit_rate, probe.constant_bit_rate) = (Some(4_000_000), true);
    let encoder = bae_media::MediaEncoders::builtin().create(&probe).unwrap();
    let constant = encoder.settings().constant_bit_rate;
    encoder.abort();
    if !constant {
        eprintln!("SKIP: no constant bit rate in this H.264 encoder");
        return;
    }
    let mut b = bae_render::fixture::SceneBuilder::new();
    let comp = b
        .comp("main", 640, 360, FrameRate::FPS_30, Time::from_seconds(3.0))
        .unwrap();
    b.solid_layer(
        &comp,
        "red",
        [1.0, 0.0, 0.0, 1.0],
        [320, 180],
        [160.0, 90.0],
    )
    .unwrap();
    let stage = Project::from_stage(b.into_stage()).stage;
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    for (name, constant) in [("vbr.mp4", false), ("cbr.mp4", true)] {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::H264);
        let module = &mut q.item_mut(id).unwrap().outputs[0];
        module.output = dir.path().join(name).to_string_lossy().into_owned();
        (module.bit_rate_mbps, module.constant_bit_rate) = (4.0, constant);
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(matches!(status, ItemStatus::Done { .. }), "{status:?}");
    }
    let bytes = |name: &str| std::fs::metadata(dir.path().join(name)).unwrap().len();
    let (variable, constant) = (bytes("vbr.mp4"), bytes("cbr.mp4"));
    // Three seconds at 4 Mbps are 1.5 MB; the encoder starts below it.
    assert!(
        variable < 150_000 && (750_000..2_000_000).contains(&constant),
        "VBR {variable} bytes, CBR {constant} bytes"
    );
}

/// Output Module Channels, Depth, Color, Starting # and the TIFF / EXR
/// options are what gets written: a half-transparent red solid rendered
/// through the queue, read back from the files.
#[test]
fn output_module_options_are_written() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut b = bae_render::fixture::SceneBuilder::new();
    let comp = b
        .comp("main", 40, 24, FrameRate::FPS_30, Time::ONE_SECOND)
        .unwrap();
    let solid = b
        .solid_layer(&comp, "red", [1.0, 0.0, 0.0, 1.0], [10, 10], [0.0, 0.0])
        .unwrap();
    b.set(&solid, "transform:opacity", Value::Float(50.0))
        .unwrap();
    let stage = Project::from_stage(b.into_stage()).stage;
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let mut add = |name: &str, format, last: i64, set: &dyn Fn(&mut QueueOutput)| {
        let id = q.add_with_format(&info, dir.path(), format);
        let item = q.item_mut(id).unwrap();
        item.outputs[0].output = dir.path().join(name).to_string_lossy().into_owned();
        set(&mut item.outputs[0]);
        (item.start, item.end) = (0, last);
    };
    add("deep_[####].png", ExportFormat::Png, 1, &|m| {
        (m.bits, m.start_number) = (16, Some(100));
    });
    add("alpha.png", ExportFormat::Png, 0, &|m| {
        m.channels = Channels::Alpha
    });
    add("unmatted.tif", ExportFormat::Tiff, 0, &|m| {
        (m.straight, m.compression) = (true, Some("lzw".into()));
    });
    add("matted.tga", ExportFormat::Targa, 0, &|m| {
        (m.channels, m.compression) = (Channels::RgbAlpha, Some("rle".into()));
    });
    add("float.tif", ExportFormat::Tiff, 0, &|m| {
        (m.channels, m.bits) = (Channels::RgbAlpha, 32);
    });
    add("plain.exr", ExportFormat::Exr, 0, &|_| {});
    add("dwaa.exr", ExportFormat::Exr, 0, &|m| {
        (m.channels, m.bits, m.compression) = (Channels::RgbAlpha, 32, Some("dwaa".into()));
    });
    add("premul.mov", ExportFormat::QuickTimeAnimation, 0, &|m| {
        m.channels = Channels::RgbAlpha;
    });
    add("straight.mov", ExportFormat::QuickTimeAnimation, 0, &|m| {
        (m.channels, m.straight) = (Channels::RgbAlpha, true);
    });
    add("alpha.mov", ExportFormat::QuickTimeAnimation, 0, &|m| {
        m.channels = Channels::Alpha;
    });
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(matches!(status, ItemStatus::Done { .. }), "{status:?}");
    }
    let file = |name: &str| dir.path().join(name);
    let bytes = |name: &str| std::fs::read(file(name)).unwrap();
    let decode = |name: &str| {
        let formats = bae_media::MediaFormats::from_formats(bae_media::builtin_formats());
        let mut source = formats
            .open(&file(name), &bae_media::OpenOptions::default())
            .unwrap();
        source.decode_cpu(&bae_media::FrameRequest::new(0)).unwrap()
    };
    let near = |got: [f32; 4], want: [f32; 4], what: &str| {
        assert!(
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.02),
            "{what}: {got:?}, want {want:?}"
        );
    };
    // Trillions of Colors, numbered from Starting # 100.
    let png = bytes("deep_0100.png");
    assert_eq!((png[24], png[25]), (16, 2), "16-bit RGB");
    assert!(file("deep_0101.png").exists() && !file("deep_0000.png").exists());
    // RGB, Premultiplied (Matted): over the black background.
    near(
        decode("deep_0100.png").pixel_f32(2, 2),
        [0.5, 0.0, 0.0, 1.0],
        "matted",
    );
    // Alpha: the alpha channel as grey.
    let alpha = bytes("alpha.png");
    assert_eq!((alpha[24], alpha[25]), (8, 2));
    near(
        decode("alpha.png").pixel_f32(2, 2),
        [0.5, 0.5, 0.5, 1.0],
        "alpha",
    );
    near(
        decode("alpha.png").pixel_f32(30, 20),
        [0.0, 0.0, 0.0, 1.0],
        "no alpha",
    );
    // RGB, Straight (Unmatted): the full colour; LZW.
    let tif = bytes("unmatted.tif");
    assert_eq!(tiff_tag(&tif, 259), Some(5), "LZW");
    near(
        decode("unmatted.tif").pixel_f32(2, 2),
        [1.0, 0.0, 0.0, 1.0],
        "unmatted",
    );
    // Targa: 32 bits, run-length coded, the first row at the top.
    let tga = bytes("matted.tga");
    assert_eq!((tga[2], tga[16], tga[17]), (10, 32, 0x28));
    near(
        decode("matted.tga").pixel_f32(2, 2),
        [0.5, 0.0, 0.0, 0.5],
        "targa",
    );
    // Floating Point+, premultiplied (associated) alpha, uncompressed.
    let tif = bytes("float.tif");
    assert_eq!(
        (
            tiff_tag(&tif, 258),
            tiff_tag(&tif, 339),
            tiff_tag(&tif, 338)
        ),
        (Some(32), Some(3), Some(1))
    );
    assert_eq!(tiff_tag(&tif, 259), Some(1));
    // OpenEXR: Piz and half float by default; DWAA and 32-bit float.
    let exr = bytes("plain.exr");
    assert_eq!(exr_attr(&exr, "compression"), Some(&[4u8][..]));
    assert_eq!(exr_channel_type(&exr), Some(1));
    let exr = bytes("dwaa.exr");
    assert_eq!(exr_attr(&exr, "compression"), Some(&[8u8][..]));
    assert_eq!(exr_channel_type(&exr), Some(2));
    near(
        decode("dwaa.exr").pixel_f32(2, 2),
        [0.5, 0.0, 0.0, 0.5],
        "exr",
    );
    // QuickTime Animation: premultiplied by default, straight on request;
    // Alpha Only writes the alpha as grey.
    assert!(
        decode("premul.mov").pixel_f32(2, 2)[0] < 0.6,
        "premultiplied"
    );
    assert!(decode("straight.mov").pixel_f32(2, 2)[0] > 0.95, "straight");
    near(
        decode("alpha.mov").pixel_f32(2, 2)[..3]
            .try_into()
            .map(|[r, g, b]: [f32; 3]| [r, g, b, 1.0])
            .unwrap(),
        [0.5, 0.5, 0.5, 1.0],
        "alpha movie",
    );
}

/// Output Module Resize (High and Low) and Crop (taking pixels off and
/// adding transparent ones), rendered and read back.
#[test]
fn output_module_resize_and_crop_are_written() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut b = bae_render::fixture::SceneBuilder::new();
    let comp = b
        .comp("main", 40, 24, FrameRate::FPS_30, Time::ONE_SECOND)
        .unwrap();
    // Red on the left half, blue on the right.
    b.solid_layer(&comp, "red", [1.0, 0.0, 0.0, 1.0], [20, 24], [0.0, 0.0])
        .unwrap();
    b.solid_layer(&comp, "blue", [0.0, 0.0, 1.0, 1.0], [20, 24], [20.0, 0.0])
        .unwrap();
    let stage = Project::from_stage(b.into_stage()).stage;
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let mut add = |name: &str, geometry: OutputGeometry| {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let item = q.item_mut(id).unwrap();
        let m = &mut item.outputs[0];
        m.output = dir.path().join(name).to_string_lossy().into_owned();
        m.channels = Channels::RgbAlpha;
        m.geometry = geometry;
        (item.start, item.end) = (0, 0);
    };
    let resize = |high_quality| OutputGeometry {
        resize: true,
        size: Some([20, 12]),
        high_quality,
        ..OutputGeometry::default()
    };
    let crop = |edges| OutputGeometry {
        crop: true,
        edges,
        ..OutputGeometry::default()
    };
    add("high.png", resize(true));
    add("low.png", resize(false));
    add("crop.png", crop([4, 20, 0, 0]));
    add("grow.png", crop([-2, -3, 0, 0]));
    add(
        "both.png",
        OutputGeometry {
            crop: true,
            edges: [0, 10, 0, 0],
            ..resize(true)
        },
    );
    // Off: the values stay but nothing changes.
    add(
        "off.png",
        OutputGeometry {
            resize: false,
            crop: false,
            edges: [5; 4],
            ..resize(true)
        },
    );
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(matches!(status, ItemStatus::Done { .. }), "{status:?}");
    }
    let decode = |name: &str| {
        let formats = bae_media::MediaFormats::from_formats(bae_media::builtin_formats());
        let mut source = formats
            .open(&dir.path().join(name), &bae_media::OpenOptions::default())
            .unwrap();
        source.decode_cpu(&bae_media::FrameRequest::new(0)).unwrap()
    };
    let near = |got: [f32; 4], want: [f32; 4], what: &str| {
        assert!(
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.02),
            "{what}: {got:?}, want {want:?}"
        );
    };
    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    for name in ["high.png", "low.png"] {
        let f = decode(name);
        assert_eq!((f.width, f.height), (20, 12), "{name}");
        near(f.pixel_f32(2, 6), RED, name);
        near(f.pixel_f32(17, 6), BLUE, name);
        // The halves meet half way, softened by the filter.
        let [r, _, b, _] = f.pixel_f32(9, 6);
        assert!(r > 0.5 && b < 0.5, "{name}: {r} {b}");
    }
    let f = decode("crop.png");
    assert_eq!((f.width, f.height), (20, 20));
    near(f.pixel_f32(0, 0), BLUE, "crop");
    near(f.pixel_f32(19, 19), BLUE, "crop");
    let f = decode("grow.png");
    assert_eq!((f.width, f.height), (43, 26));
    assert_eq!(f.pixel_f32(1, 1)[3], 0.0, "added pixels are transparent");
    near(f.pixel_f32(3, 2), RED, "grow");
    near(f.pixel_f32(42, 25), BLUE, "grow");
    let f = decode("both.png");
    assert_eq!((f.width, f.height), (10, 12));
    near(f.pixel_f32(3, 6), BLUE, "resized, then cropped");
    let f = decode("off.png");
    assert_eq!((f.width, f.height), (40, 24));
}

#[test]
fn final_size_is_resized_then_cropped() {
    let mut s = bae_render::export::ExportSettings::new(ExportFormat::Png, "a.png");
    assert_eq!(s.final_size([1920, 1080]), Some([1920, 1080]));
    s.resize = Some(bae_render::export::ExportResize {
        size: [960, 540],
        high_quality: true,
    });
    s.crop = [100, 0, 0, -10];
    assert_eq!(s.final_size([1920, 1080]), Some([970, 440]));
    s.crop = [540, 0, 0, 0];
    assert_eq!(s.final_size([1920, 1080]), None);
}

/// A new item's output module is AE's Movie Default.
#[test]
fn new_items_use_the_h264_15_mbps_template() {
    let mut q = RenderQueue::default();
    let id = q.add(&comp_info("/comps/a", "A"), Path::new("/r"));
    let module = &q.items().iter().find(|i| i.id == id).unwrap().outputs[0];
    if cfg!(any(target_os = "macos", windows)) {
        assert_eq!(
            om_template(module),
            Some("H.264 - Match Render Settings - 15 Mbps")
        );
        assert!(module.output.ends_with(".mp4"), "{}", module.output);
    }
    assert_eq!(module.audio, QueueAudio::for_format(module.format));
}

/// Output Module audio: sample rate, bit depth, channels and Output
/// Audio, rendered and read back from WAV files and movies.
#[test]
fn output_module_audio_is_written() {
    use bae_media::{AudioSource, FileAudio};
    use bae_model::{AuthorId, CommandRegistry};
    use serde_json::json;
    let Some(gpu) = gpu() else { return };
    let dir = tempfile::tempdir().unwrap();
    // 48 kHz stereo: silence, then (0.25, -0.5), then (0.5, -0.25), a
    // frame (1600 samples) each.
    let source = dir.path().join("source.wav");
    let mut wav = bae_media::wav::WavWriter::create(&source, 48_000).unwrap();
    for pair in [[0.0, 0.0], [0.25, -0.5], [0.5, -0.25]] {
        wav.write(&vec![pair; 1600]).unwrap();
    }
    wav.finish().unwrap();
    let (mut stage, comp) = project();
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let author = AuthorId::new("test:audio").unwrap();
    registry
        .execute(
            &mut stage,
            &author,
            "item.import",
            json!({"files":[{"path":source,"name":"source.wav",
                    "attrs":{"has_audio":{"type":"bool","value":true}}}]}),
        )
        .unwrap();
    let asset = stage
        .children(&PrimPath::new(bae_motion::query::ASSETS_FOLDER).unwrap())
        .into_iter()
        .find(|p| bae_motion::query::display_name_of(&stage, p) == "source.wav")
        .unwrap();
    registry
        .execute(
            &mut stage,
            &author,
            "layer.create",
            json!({"comp":comp,"source":asset,"kind":"audio"}),
        )
        .unwrap();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let mut add = |name: &str, format, pcm_audio, audio: QueueAudio| {
        let id = q.add_with_format(&info, dir.path(), format);
        let item = q.item_mut(id).unwrap();
        let m = &mut item.outputs[0];
        m.output = dir.path().join(name).to_string_lossy().into_owned();
        m.pcm_audio = pcm_audio;
        m.audio = audio;
        (item.start, item.end) = (1, 2);
    };
    let sound = |output, rate, bits, channels| QueueAudio {
        output,
        rate,
        bits,
        channels,
    };
    use OutputAudio::{Auto, Off, On};
    add(
        "mono8.wav",
        ExportFormat::Wav,
        true,
        sound(On, 22_050, 8, 1),
    );
    add(
        "float.wav",
        ExportFormat::Wav,
        true,
        sound(On, 96_000, 32, 2),
    );
    add(
        "mono16.mov",
        ExportFormat::QuickTimeAnimation,
        true,
        sound(Auto, 44_100, 16, 1),
    );
    add(
        "float.mov",
        ExportFormat::QuickTimeAnimation,
        true,
        sound(Auto, 88_200, 32, 2),
    );
    add(
        "off.mov",
        ExportFormat::QuickTimeAnimation,
        true,
        sound(Off, 48_000, 16, 2),
    );
    #[cfg(target_os = "macos")]
    {
        add(
            "aac.mp4",
            ExportFormat::H264,
            true,
            sound(Auto, 32_000, 16, 1),
        );
        add(
            "pcm.mov",
            ExportFormat::ProRes,
            true,
            sound(Auto, 96_000, 32, 2),
        );
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(matches!(status, ItemStatus::Done { .. }), "{status:?}");
    }
    let bytes = |name: &str| std::fs::read(dir.path().join(name)).unwrap();
    let u16_le = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_le = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let near = |got: &[f32], want: &[f32], what: &str| {
        assert!(
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.02),
            "{what}: {got:?}, want {want:?}"
        );
    };
    // 8-bit mono WAV at 22.05 kHz: two frames, left and right mixed.
    let wav = bytes("mono8.wav");
    assert_eq!(
        (
            u16_le(&wav, 20),
            u16_le(&wav, 22),
            u32_le(&wav, 24),
            u16_le(&wav, 34)
        ),
        (1, 1, 22_050, 8)
    );
    assert_eq!(u32_le(&wav, 40), 1470, "1470 one-byte samples");
    let pcm = FileAudio::open(&dir.path().join("mono8.wav"))
        .unwrap()
        .read(0, 4000)
        .unwrap();
    assert_eq!(
        (pcm.sample_rate, pcm.channels, pcm.frames()),
        (22_050, 1, 1470)
    );
    near(&pcm.samples[100..101], &[-0.125], "mono");
    near(&pcm.samples[1400..1401], &[0.125], "mono");
    // 32-bit float stereo WAV at 96 kHz.
    let wav = bytes("float.wav");
    assert_eq!(
        (
            u16_le(&wav, 20),
            u16_le(&wav, 22),
            u32_le(&wav, 24),
            u16_le(&wav, 34)
        ),
        (3, 2, 96_000, 32)
    );
    let pcm = FileAudio::open(&dir.path().join("float.wav"))
        .unwrap()
        .read(0, 20_000)
        .unwrap();
    assert_eq!(
        (pcm.sample_rate, pcm.channels, pcm.frames()),
        (96_000, 2, 6400)
    );
    near(&pcm.samples[200..202], &[0.25, -0.5], "float");
    near(&pcm.samples[12_600..12_602], &[0.5, -0.25], "float");
    // QuickTime Animation: the lpcm sound description.
    let lpcm = |name: &str| {
        let b = bytes(name);
        let at = b.windows(4).position(|w| w == b"lpcm")?;
        let be = |i: usize| u32::from_be_bytes(b[at + i..at + i + 4].try_into().unwrap());
        let rate = f64::from_bits(u64::from_be_bytes(b[at + 36..at + 44].try_into().unwrap()));
        Some((rate, be(44), be(52), be(56)))
    };
    // Rate, channels, bits, flags (signed integer or float, packed).
    assert_eq!(lpcm("mono16.mov"), Some((44_100.0, 1, 16, 0xC)));
    assert_eq!(lpcm("float.mov"), Some((88_200.0, 2, 32, 0x9)));
    assert_eq!(lpcm("off.mov"), None, "Output Audio Off");
    #[cfg(target_os = "macos")]
    for (name, rate, channels, codec) in [
        ("aac.mp4", 32_000, 1, "aac"),
        ("pcm.mov", 96_000, 2, "pcm_f32le"),
    ] {
        let source = FileAudio::open(&dir.path().join(name)).unwrap();
        let info = source.info();
        assert_eq!(
            (info.sample_rate, info.channels, info.codec.as_str()),
            (rate, channels, codec),
            "{name}"
        );
    }
}

/// Output Audio On writes a silent track for a comp without sound; Auto
/// none.
#[test]
fn output_audio_on_writes_silence() {
    let Some(gpu) = gpu() else { return };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    for (name, output) in [("on.mov", OutputAudio::On), ("auto.mov", OutputAudio::Auto)] {
        let id = q.add_with_format(&info, dir.path(), ExportFormat::QuickTimeAnimation);
        let item = q.item_mut(id).unwrap();
        item.outputs[0].output = dir.path().join(name).to_string_lossy().into_owned();
        item.outputs[0].audio.output = output;
        (item.start, item.end) = (0, 1);
    }
    assert!(q.begin());
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None);
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    while let Some(job) = q.take_next(&frames) {
        let status = render_job(
            &mut renderer,
            &mut evaluator,
            &stage,
            &job,
            &mut |_, _| {},
            None,
        )
        .unwrap();
        assert!(matches!(status, ItemStatus::Done { .. }), "{status:?}");
    }
    let has_sound = |name: &str| {
        std::fs::read(dir.path().join(name))
            .unwrap()
            .windows(4)
            .any(|w| w == b"lpcm")
    };
    assert!(has_sound("on.mov"));
    assert!(!has_sound("auto.mov"));
}

/// A TIFF tag's first value.
fn tiff_tag(bytes: &[u8], tag: u16) -> Option<u32> {
    let le = bytes.get(..2)? == b"II";
    let u16_at = |i: usize| {
        let b = [bytes[i], bytes[i + 1]];
        if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    };
    let u32_at = |i: usize| {
        let b = [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]];
        if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    };
    let ifd = u32_at(4) as usize;
    (0..usize::from(u16_at(ifd))).find_map(|e| {
        let at = ifd + 2 + e * 12;
        (u16_at(at) == tag).then(|| {
            let (kind, count) = (u16_at(at + 2), u32_at(at + 4));
            match (kind, count) {
                (3, 1 | 2) => u32::from(u16_at(at + 8)),
                (3, _) => u32::from(u16_at(u32_at(at + 8) as usize)),
                _ => u32_at(at + 8),
            }
        })
    })
}

/// An OpenEXR header attribute's value.
fn exr_attr<'a>(bytes: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut i = 8;
    loop {
        let end = i + bytes[i..].iter().position(|&b| b == 0)?;
        if end == i {
            return None;
        }
        let kind_end = end + 1 + bytes[end + 1..].iter().position(|&b| b == 0)?;
        let size = u32::from_le_bytes(bytes[kind_end + 1..kind_end + 5].try_into().ok()?);
        let value = &bytes[kind_end + 5..kind_end + 5 + size as usize];
        if &bytes[i..end] == name.as_bytes() {
            return Some(value);
        }
        i = kind_end + 5 + size as usize;
    }
}

/// The pixel type of an OpenEXR file's first channel (1 half, 2 float).
fn exr_channel_type(bytes: &[u8]) -> Option<u32> {
    let list = exr_attr(bytes, "channels")?;
    let name_end = list.iter().position(|&b| b == 0)?;
    Some(u32::from_le_bytes(
        list[name_end + 1..name_end + 5].try_into().ok()?,
    ))
}

/// A GPU that no longer draws (lost here; on macOS also one that ignores
/// the process's work after a GPU timeout): the render fails and says
/// why, instead of writing black frames and reporting Done. The device
/// is lost in a child process, as the other tests share this one's.
#[test]
fn a_render_on_a_gpu_that_no_longer_draws_fails() {
    const CHILD: &str = "BAE_RENDER_QUEUE_LOST_GPU";
    let Some(gpu) = gpu() else { return };
    assert!(gpu_runs_work(&gpu));
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "tests::a_render_on_a_gpu_that_no_longer_draws_fails",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let mut q = RenderQueue::default();
    let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
    let item = q.item_mut(id).unwrap();
    item.outputs[0].output = dir.path().join("f_####.png").to_string_lossy().into();
    (item.start, item.end) = (0, 1);
    assert!(q.begin());
    let frames = |c: &PrimPath| bae_motion::query::comp_info(&stage, c).map(|i| i.frame_count());
    let job = q.take_next(&frames).unwrap();
    let mut renderer = Renderer::new(gpu.clone());
    gpu.simulate_device_loss();
    assert!(!gpu_runs_work(&gpu));
    let error = render_job(
        &mut renderer,
        &mut AnimEvaluator::new(None),
        &stage,
        &job,
        &mut |_, _| {},
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("GPU stopped drawing"), "{error}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Export ▸ Play Sound When Render Finishes: the system's alert sound
/// once every item of the batch has rendered, none when it is off.
#[test]
fn a_finished_render_plays_the_alert_sound() {
    let Some(gpu) = gpu() else {
        return;
    };
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    for sound in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let queue = SharedRenderQueue::default();
        {
            let mut q = queue.lock();
            let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
            let item = q.item_mut(id).unwrap();
            item.outputs[0].output = dir.path().join("f_####.png").to_string_lossy().into();
            (item.start, item.end) = (0, 1);
            q.sound_when_done = sound;
            assert!(q.begin());
        }
        bae_platform::take_launches();
        let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
        run_worker(
            &queue,
            &snapshot,
            gpu.clone(),
            &[],
            None,
            AnimEvaluator::new(None),
            None,
        );
        let played = bae_platform::take_launches().contains(&bae_platform::Launch::Sound);
        assert_eq!(played, sound);
    }
}

/// Use this frame rate: which frames AE 26.2.1 wrote (their number, the
/// first one's number and the time they show).
#[test]
fn another_frame_rate_takes_the_frames_ae_takes() {
    let fps = FrameRate::from_fps;
    for (comp, rate, (start, end), first, count) in [
        (29.97, 30.0, (0, 89), 0, 91),
        (29.97, 24.0, (0, 89), 0, 73),
        (30.0, 25.0, (0, 89), 0, 75),
        (30.0, 24.0, (0, 9), 0, 8),
        (30.0, 24.0, (5, 14), 4, 8),
        (30.0, 29.97, (0, 89), 0, 90),
        (30.0, 60.0, (7, 17), 14, 22),
        (25.0, 30.0, (3, 22), 3, 24),
        (60.0, 24.0, (5, 41), 2, 15),
        (30.0, 12.0, (1, 8), 0, 4),
    ] {
        let frames = Frames::of(fps(comp), Some(fps(rate)), (start, end));
        assert_eq!(
            (frames.first, frames.count),
            (first, count),
            "{comp} to {rate}"
        );
        let times = frames.times();
        assert_eq!(times.len() as i64, count);
        for (i, (number, time)) in times.iter().enumerate() {
            assert_eq!(*number, Some(first + i as i64));
            let want = start as f64 / fps(comp).as_f64() + i as f64 / fps(rate).as_f64();
            assert!((time.as_seconds() - want).abs() < 1e-6);
        }
    }
    // The comp's own rate changes nothing.
    let own = Frames::of(fps(29.97), None, (3, 8));
    assert_eq!(own, Frames::of(fps(29.97), Some(fps(29.97)), (3, 8)));
    assert_eq!((own.first, own.count), (3, 6));
    assert_eq!(own.times()[1].1, fps(29.97).frame_to_time(4));
}

#[test]
fn a_render_at_another_frame_rate() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    assert_eq!(
        (info.frame_rate, info.frame_count()),
        (FrameRate::FPS_30, 30)
    );
    let queue = SharedRenderQueue::default();
    {
        let mut q = queue.lock();
        for (name, format) in [
            ("f_[####].png", ExportFormat::Png),
            ("f.mov", ExportFormat::QuickTimeAnimation),
            ("f.wav", ExportFormat::Wav),
        ] {
            let id = q.add_with_format(&info, dir.path(), format);
            let item = q.item_mut(id).unwrap();
            item.frame_rate = Some(FrameRate::FPS_24);
            item.outputs[0].output = dir.path().join(name).to_string_lossy().into();
            assert_eq!(item.frame_count(), 24);
        }
        assert!(q.begin());
    }
    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    run_worker(
        &queue,
        &snapshot,
        gpu,
        &[],
        None,
        AnimEvaluator::new(None),
        None,
    );
    for item in queue.lock().items() {
        assert!(
            matches!(item.status, ItemStatus::Done { .. }),
            "{:?}",
            item.status
        );
    }
    let at = |name: &str| dir.path().join(name);
    assert!(at("f_0023.png").is_file() && !at("f_0024.png").exists());
    let movie = bae_media::MediaFormats::builtin()
        .open(&at("f.mov"), &Default::default())
        .unwrap();
    let video = movie.info().video.as_ref().unwrap();
    assert_eq!(video.frame_count, Some(24));
    assert_eq!(video.frame_rate, Some(FrameRate::FPS_24));
    // One second of stereo sound.
    let wav = std::fs::metadata(at("f.wav")).unwrap().len();
    assert_eq!((wav - 44) % 48_000, 0, "{wav}");
}

/// Skip existing files, as AE 26.2.1: a frame whose file is there is left
/// alone, an empty file too; a movie that is there is an error. Two
/// renders of one sequence share its frames.
#[test]
fn existing_files_are_skipped_and_shared() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::write(at("f_0002.png"), b"old").unwrap();
    std::fs::write(at("f_0005.png"), b"").unwrap();
    std::fs::write(at("m.mov"), b"old").unwrap();
    let queues = [(); 2].map(|()| SharedRenderQueue::default());
    for queue in &queues {
        let mut q = queue.lock();
        for (name, format) in [
            ("f_[####].png", ExportFormat::Png),
            ("m.mov", ExportFormat::QuickTimeAnimation),
        ] {
            let id = q.add_with_format(&info, dir.path(), format);
            let item = q.item_mut(id).unwrap();
            item.skip_existing = true;
            item.outputs[0].output = at(name).to_string_lossy().into();
        }
        assert!(q.existing_files(&stage).is_empty(), "nothing to ask");
        assert!(q.begin());
    }
    std::thread::scope(|scope| {
        for queue in &queues {
            let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
            let gpu = gpu.clone();
            scope.spawn(move || {
                let evaluator = AnimEvaluator::new(None);
                run_worker(queue, &snapshot, gpu, &[], None, evaluator, None);
            });
        }
    });
    let mut written = 0;
    for queue in &queues {
        let q = queue.lock();
        match &q.items()[0].status {
            ItemStatus::Done { files, first, .. } => {
                written += files;
                assert!(first.is_file(), "{first:?}");
            }
            other => panic!("{other:?}"),
        }
        assert!(
            matches!(&q.items()[1].status, ItemStatus::Failed(m) if m.contains("m.mov")),
            "{:?}",
            q.items()[1].status
        );
    }
    assert_eq!(written, 28, "each frame once");
    // What a render of its own writes.
    let queue = SharedRenderQueue::default();
    {
        let mut q = queue.lock();
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        q.item_mut(id).unwrap().outputs[0].output = at("own_[####].png").to_string_lossy().into();
        assert!(q.begin());
    }
    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    let evaluator = AnimEvaluator::new(None);
    run_worker(&queue, &snapshot, gpu.clone(), &[], None, evaluator, None);
    let own = |n: i32| std::fs::read(at(&format!("own_{n:04}.png"))).unwrap();
    assert_ne!(own(0), own(29), "the picture moves");
    for n in 0..30 {
        let bytes = std::fs::read(at(&format!("f_{n:04}.png")))
            .unwrap_or_else(|e| panic!("frame {n}: {e}"));
        match n {
            2 => assert_eq!(bytes, b"old"),
            5 => assert!(bytes.is_empty()),
            _ => assert!(bytes == own(n), "frame {n} shows another one"),
        }
    }
    assert_eq!(std::fs::read(at("m.mov")).unwrap(), b"old");
    // Starting # goes with the frame: the second of 7, 8, 9 is there.
    std::fs::write(at("s_0008.png"), b"old").unwrap();
    let queue = SharedRenderQueue::default();
    {
        let mut q = queue.lock();
        let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let item = q.item_mut(id).unwrap();
        (item.start, item.end, item.skip_existing) = (0, 2, true);
        item.outputs[0].output = at("s_[####].png").to_string_lossy().into();
        item.outputs[0].start_number = Some(7);
        assert!(q.begin());
    }
    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    let evaluator = AnimEvaluator::new(None);
    run_worker(&queue, &snapshot, gpu, &[], None, evaluator, None);
    assert!(matches!(
        queue.lock().items()[0].status,
        ItemStatus::Done { files: 2, .. }
    ));
    assert_eq!(std::fs::read(at("s_0008.png")).unwrap(), b"old");
    assert!(at("s_0007.png").is_file() && at("s_0009.png").is_file());
    assert!(!at("s_0010.png").exists() && !at("s_0000.png").exists());
}

#[test]
fn a_render_does_not_write_the_same_file_twice() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let queue = SharedRenderQueue::default();
    {
        let mut q = queue.lock();
        for range in [(0, 1), (1, 2), (3, 4)] {
            let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
            let item = q.item_mut(id).unwrap();
            (item.start, item.end) = range;
            item.outputs[0].output = dir.path().join("f_[####].png").to_string_lossy().into();
        }
        assert!(q.begin());
    }
    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    run_worker(
        &queue,
        &snapshot,
        gpu,
        &[],
        None,
        AnimEvaluator::new(None),
        None,
    );
    let q = queue.lock();
    let [a, b, c] = q.items() else {
        panic!("three items");
    };
    assert!(matches!(a.status, ItemStatus::Done { files: 2, .. }));
    assert!(
        matches!(&b.status, ItemStatus::Failed(m) if m.contains("f_[####].png")),
        "{:?}",
        b.status
    );
    assert!(matches!(c.status, ItemStatus::Done { files: 2, .. }));
}

#[test]
fn worker_renders_cancels_and_reports_errors() {
    let Some(gpu) = gpu() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (stage, comp) = project();
    let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
    let queue = SharedRenderQueue::default();
    let (png, tiff, stopped, bad) = {
        let mut q = queue.lock();
        let png = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let tiff = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let stopped = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        let bad = q.add_with_format(&info, dir.path(), ExportFormat::Png);
        q.item_mut(png).unwrap().outputs[0].output =
            dir.path().join("png/f_[####].png").to_string_lossy().into();
        q.add_output(tiff);
        let t = q.item_mut(tiff).unwrap();
        t.log = LogMode::Frames;
        t.outputs[1].output = dir
            .path()
            .join("another/f_####.png")
            .to_string_lossy()
            .into_owned();
        t.outputs[0].set_format(ExportFormat::Tiff);
        t.outputs[0].output = dir.path().join("tif/f_####.tif").to_string_lossy().into();
        (t.start, t.end) = (4, 5);
        q.item_mut(stopped).unwrap().outputs[0].output = dir
            .path()
            .join("stopped/f_####.png")
            .to_string_lossy()
            .into();
        // A regular file where the output folder should be.
        std::fs::write(dir.path().join("blocker"), b"x").unwrap();
        q.item_mut(bad).unwrap().outputs[0].output = dir
            .path()
            .join("blocker/f_####.png")
            .to_string_lossy()
            .into();
        assert!(q.begin());
        (png, tiff, stopped, bad)
    };
    // Stopped before its turn: canceled, nothing written.
    queue
        .lock()
        .item_mut(stopped)
        .unwrap()
        .cancel
        .store(true, Ordering::Relaxed);

    let snapshot = crate::preview_snapshot::PreviewSnapshot::take(&stage);
    let (send, received) = std::sync::mpsc::channel();
    let feedback = RenderFeedback(Arc::new(move |event| send.send(event).unwrap()));
    run_worker(
        &queue,
        &snapshot,
        gpu,
        &[],
        None,
        AnimEvaluator::new(None),
        Some(&feedback),
    );
    let events: Vec<_> = received.try_iter().collect();
    assert!(matches!(events.first(), Some(RenderEvent::Progress(0))));
    assert!(matches!(
        events.last(),
        Some(RenderEvent::Finished { succeeded: false })
    ));

    let q = queue.lock();
    assert!(!q.is_running());
    let status = |id: u64| {
        q.items()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .status
            .clone()
    };
    match status(png) {
        ItemStatus::Done { files, first, .. } => {
            assert_eq!(files, 30, "the work area: frames 0–29 of a 1 s comp");
            assert_eq!(first, dir.path().join("png/f_0000.png"));
        }
        other => panic!("png: {other:?}"),
    }
    match status(tiff) {
        ItemStatus::Done { files, first, .. } => {
            assert_eq!(files, 4);
            assert!(dir.path().join("another/f_0005.png").is_file());
            let item = q.items().iter().find(|i| i.id == tiff).unwrap();
            let text = std::fs::read_to_string(item.log_file.as_ref().unwrap()).unwrap();
            assert!(text.contains("2 · 5 ·"));
            assert_eq!(first, dir.path().join("tif/f_0004.tif"));
            assert!(first.is_file());
        }
        other => panic!("tiff: {other:?}"),
    }
    assert_eq!(
        status(stopped),
        ItemStatus::Stopped {
            done: 0,
            total: 30,
            first: None
        }
    );
    assert!(!dir.path().join("stopped/f_0000.png").exists());
    match status(bad) {
        ItemStatus::Failed(message) => assert!(message.contains("blocker"), "{message}"),
        other => panic!("bad: {other:?}"),
    }
    let mut pngs: Vec<_> = std::fs::read_dir(dir.path().join("png"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    pngs.sort();
    assert_eq!(pngs.len(), 30);
    assert_eq!(pngs.first().map(String::as_str), Some("f_0000.png"));
}
