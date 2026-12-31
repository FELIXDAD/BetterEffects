//! A missing or slow mount must never prevent an ordinary render.
use super::*;
use bae_package::RenderSpan;
use bae_render::AssetFiles;
use bae_ui::{dialog, tr};
use std::sync::mpsc;

pub(crate) struct Check(Arc<Core>, bool, Option<fn(usize)>);

/// Windowed MCP follows this session's choice, including one-time consent.
#[derive(Clone, Default)]
pub struct ActiveMount(Arc<Mutex<std::sync::Weak<Core>>>);

impl ActiveMount {
    pub fn follow(&self, mounted: &Mounted) {
        *self.0.lock() = Arc::downgrade(&mounted.0);
    }

    pub fn prepare(&self, stage: &Stage, range: RenderSpan, files: &mut AssetFiles) {
        let Some(core) = self.0.lock().upgrade() else {
            return;
        };
        if files.location() != Some(core.project.as_path()) || core.closed.load(Ordering::Acquire) {
            return;
        }
        {
            let state = core.state.lock();
            if state.choice.role != Role::Export || !state.policy.remote() {
                return;
            }
        }
        let _ = Check(core, false, None).prepare(
            Arc::new(PreviewSnapshot::take(stage)),
            &[range],
            files,
            || false,
        );
    }
}
#[derive(Debug, PartialEq)]
enum Answer {
    Copy,
    Direct,
    Cancel,
}

pub(super) struct Question {
    count: usize,
    bytes: u64,
    shortage: u64,
    answer: mpsc::Sender<Answer>,
}

impl Mounted {
    /// A windowless render can only use explicit, persisted consent on this network.
    pub fn prepare_saved(
        &self,
        stage: &Stage,
        range: RenderSpan,
        files: &mut AssetFiles,
        progress: Option<fn(usize)>,
    ) {
        if !self.0.settings.is_dir() {
            return;
        }
        let (network, metered) = (self.0.network)();
        let profile = self.0.settings.join(key(network.as_bytes()));
        let Some(policy) = std::fs::read(&profile)
            .ok()
            .and_then(|b| serde_json::from_slice::<Policy>(&b).ok())
            .filter(|p| !metered && p.remote() && p.role == Role::Export)
        else {
            return;
        };
        {
            let mut s = self.0.state.lock();
            s.profile = profile;
            s.policy = policy;
            s.choice.role = policy.role;
        }
        let _ = Check(self.0.clone(), false, progress).prepare(
            Arc::new(PreviewSnapshot::take(stage)),
            &[range],
            files,
            || false,
        );
    }

    pub(crate) fn check(&self, interactive: bool) -> Check {
        Check(self.0.clone(), interactive, None)
    }
    pub(crate) fn remaining(&self) -> usize {
        self.0.state.lock().remaining
    }
}

impl State {
    pub(super) fn output_question(&mut self, ctx: &egui::Context) -> bool {
        let Some(q) = &self.output else {
            return false;
        };
        let id = egui::Id::new("prepare-mounted-output");
        let answer = dialog::window(ctx, id, tr("Remote Footage"), |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(280., 450.));
            ui.label(tr("Original files still needed: {n}").replace("{n}", &q.count.to_string()));
            choice::estimate(ui, q.bytes, self.policy.speed);
            space::explain(ui, q.shortage);
            if self.metered {
                ui.label(tr("Metered connection. Copying uses data."));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled_ui(q.shortage == 0, |ui| {
                        dialog::button(ui, tr("Copy Then Render"), 0.)
                    })
                    .inner
                    .clicked()
                {
                    Some(Answer::Copy)
                } else if dialog::button(ui, tr("Render Directly"), 0.).clicked() {
                    Some(Answer::Direct)
                } else if dialog::button(ui, tr("Cancel"), 0.).clicked() {
                    Some(Answer::Cancel)
                } else {
                    None
                }
            })
            .inner
        })
        .flatten()
        .or_else(|| {
            (dialog::closed_by_title_bar(ctx, id)
                || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
            .then_some(Answer::Cancel)
        });
        if let Some(answer) = answer {
            let _ = q.answer.send(answer);
            self.output = None;
        }
        true
    }
}

impl Check {
    pub(crate) fn prepare(
        self,
        snapshot: Arc<PreviewSnapshot>,
        ranges: &[RenderSpan],
        files: &mut AssetFiles,
        stopped: impl Fn() -> bool,
    ) -> Result<(), ()> {
        let core = self.0;
        let cancelled = || stopped() || core.closed.load(Ordering::Acquire);
        let (profile, ctx, automatic) = {
            let s = core.state.lock();
            if s.profile.as_os_str().is_empty() || s.error {
                tracing::warn!("Original file check unavailable; rendering directly");
                return Ok(());
            }
            let automatic = s.choice.role == Role::Export;
            if !s.policy.remote() || (!automatic && !self.1) {
                return Ok(());
            }
            (s.profile.clone(), s.ctx.clone(), automatic)
        };
        // Isolate filesystem calls that could hang on an unmounted share.
        let (tx, rx) = mpsc::channel();
        let locator = files.locator().clone();
        let ranges = ranges.to_vec();
        let root = core.cache.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            let Ok(stage) = snapshot.restore() else {
                return;
            };
            let mut plan = FootagePlan::scan(&stage, &locator, Some(&ranges));
            let mut offline = std::collections::HashMap::new();
            plan.missing.retain(|path| {
                let Some(item) = stage.prim(path) else {
                    return true;
                };
                let asset = bae_package::AssetEntry::from_prim(&item);
                let Some(file) = asset.file else { return true };
                if asset.sequence.is_some() || file.mtime_ms.is_none() {
                    return true;
                }
                let src = Path::new(&file.original);
                let Some(name) = src.file_name() else {
                    return true;
                };
                let cached = FootagePlan::directory(&root, src).join("files").join(name);
                if bae_model::AssetFile::from_path(&cached, None, false).is_ok_and(|f| {
                    f.size == file.size
                        && f.mtime_ms
                            .zip(file.mtime_ms)
                            .is_some_and(|(a, b)| a.abs_diff(b) <= 2000)
                }) {
                    offline.insert(path.clone(), cached);
                    return false;
                }
                true
            });
            let pending = plan.pending(&root);
            let _ = tx.send((plan, offline, pending));
        });
        let start = Instant::now();
        let (plan, offline, (count, bytes)) = loop {
            if cancelled() {
                return Err(());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(found) => break found,
                Err(mpsc::RecvTimeoutError::Timeout)
                    if start.elapsed() < Duration::from_secs(30) =>
                {
                    continue;
                }
                _ => {
                    tracing::warn!("Original file check failed or timed out; rendering directly");
                    return Ok(());
                }
            }
        };
        if !plan.missing.is_empty() {
            return Ok(());
        }
        if count > 0 {
            if !automatic {
                let Some(ctx) = ctx else { return Ok(()) };
                let shortage = space::missing(&core.cache, bytes);
                let (answer, rx) = mpsc::channel();
                {
                    let mut s = core.state.lock();
                    if s.profile != profile || s.output.is_some() {
                        return Ok(());
                    }
                    s.output = Some(Question {
                        count,
                        bytes,
                        shortage,
                        answer,
                    });
                }
                ctx.request_repaint();
                loop {
                    if cancelled() {
                        core.state.lock().output = None;
                        ctx.request_repaint();
                        return Err(());
                    }
                    match rx.recv_timeout(Duration::from_millis(150)) {
                        Ok(Answer::Copy) => break,
                        Ok(Answer::Direct) => return Ok(()),
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        _ => return Err(()),
                    }
                }
            }
            {
                let mut s = core.state.lock();
                if s.profile != profile {
                    return Ok(());
                }
                s.preparing = true;
                s.remaining = count;
            }
            let copy = || core.copy(&plan, &profile, true, &cancelled);
            let result = if let Some(report) = self.2 {
                report(count);
                std::thread::scope(|scope| {
                    let (done, wait) = mpsc::channel::<()>();
                    let state = &core.state;
                    scope.spawn(move || {
                        while let Err(mpsc::RecvTimeoutError::Timeout) =
                            wait.recv_timeout(Duration::from_secs(10))
                        {
                            let n = state.lock().remaining;
                            if n > 0 {
                                report(n)
                            }
                        }
                    });
                    let result = copy();
                    drop(done);
                    result
                })
            } else {
                copy()
            };
            {
                let mut s = core.state.lock();
                s.preparing = false;
                s.remaining = 0;
            }
            if cancelled() {
                return Err(());
            }
            if !matches!(result, Ok(true)) {
                tracing::warn!("Original file copy interrupted; rendering directly");
                return Ok(());
            }
        }
        if let Ok(lease) = space::lease(&core.cache)
            && let Some(mut paths) = plan.available(&core.cache)
            && (!paths.is_empty() || !offline.is_empty())
            && offline.values().all(|file| file.is_file())
        {
            files.hold_originals(lease);
            paths.extend(offline);
            files.use_originals(paths);
        }
        Ok(())
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Original files still needed: {n}", "还差 {n} 个原片"),
    ("Copy Then Render", "拉完自动导出"),
    ("Render Directly", "直接导出"),
    ("Copying originals, {n} left", "正在拉原片，还差 {n} 个"),
];

#[test]
fn the_queue_cannot_start_until_the_local_original_is_complete() {
    check_original("confirm");
}

#[test]
fn a_new_render_after_disconnect_still_uses_the_completed_original() {
    check_original("restart");
}

#[test]
fn a_local_render_with_missing_footage_keeps_the_usual_missing_item_handling() {
    check_original("local");
}

#[test]
fn an_unattended_render_copies_without_waiting_for_a_dialog() {
    check_original("automatic");
}

#[test]
fn clearing_from_another_window_keeps_every_frame_until_both_exports_finish() {
    check_original("clear");
}

#[test]
fn command_line_render_uses_only_this_network_and_its_remembered_export_choice() {
    check_original("cli");
}

#[test]
fn agent_frames_use_only_complete_copies_and_check_a_revision_once() {
    check_original("agent");
}

#[cfg(test)]
fn check_original(case: &str) {
    use bae_model::{AssetFile, AuthorId, CommandRegistry, PrimPath, Time};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("original000.png");
    std::fs::write(&source, b"picture").unwrap();
    let reference = AssetFile::from_path(&source, None, false).unwrap();
    let mut stage = Stage::new();
    let mut commands = CommandRegistry::with_builtins();
    bae_package::register_commands(&mut commands);
    for (id, params) in [
        ("prim.create", json!({"path":"/Film","prim_type":"Comp"})),
        (
            "prim.create",
            json!({"path":"/Film/layers","prim_type":"Folder"}),
        ),
        (
            "prim.create",
            json!({"path":"/Film/layers/one","prim_type":"Layer"}),
        ),
        ("prim.create", json!({"path":"/Card","prim_type":"Asset"})),
        ("asset.set_file", json!({"path":"/Card","file":reference})),
        (
            "attr.set",
            json!({"path":"/Film/layers/one","attr":"source","value":{"type":"prim_ref","value":"/Card"}}),
        ),
        (
            "attr.set",
            json!({"path":"/Film/layers/one","attr":"out_point","value":{"type":"time","value":Time::FLICKS_PER_SECOND}}),
        ),
    ] {
        commands
            .execute(&mut stage, &AuthorId::system(), id, params)
            .unwrap();
    }
    let mount = Mounted::new(
        &root.join("Film.bae"),
        &bae_platform::AppDirs::under_root(root),
        || ("test".into(), false),
    );
    {
        let mut s = mount.0.state.lock();
        s.ctx = Some(egui::Context::default());
        s.profile = root.join("profile");
        s.policy.mode = Mode::Remote;
        s.choice.role = Role::Edit;
    }
    if case == "cli" {
        let span = (
            PrimPath::new("/Film").unwrap(),
            Time::ZERO,
            Time::from_seconds(1.),
        );
        let item = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
        for (network, role, mode, expected) in [
            ("other", Role::Export, Mode::Remote, false),
            ("test", Role::Edit, Mode::Remote, false),
            ("test", Role::Export, Mode::Local, false),
            ("test", Role::Export, Mode::Remote, true),
        ] {
            let mount = Mounted::new(
                &root.join("Film.bae"),
                &bae_platform::AppDirs::under_root(root),
                || ("test".into(), false),
            );
            let profile = mount.0.settings.join(key(network.as_bytes()));
            save(
                &profile,
                Policy {
                    mode,
                    role,
                    ..Default::default()
                },
            )
            .unwrap();
            let mut files = AssetFiles::new(None);
            use std::sync::atomic::AtomicUsize;
            static LEFT: AtomicUsize = AtomicUsize::new(0);
            mount.prepare_saved(
                &stage,
                span.clone(),
                &mut files,
                Some(|n| LEFT.store(n, Ordering::Relaxed)),
            );
            assert_eq!(LEFT.swap(0, Ordering::Relaxed), usize::from(expected));
            assert_eq!(
                files
                    .file(&item)
                    .unwrap()
                    .unwrap()
                    .starts_with(&mount.0.cache),
                expected
            );
            assert!(mount.0.state.lock().output.is_none());
        }
        return;
    }
    if matches!(case, "clear" | "agent") {
        commands
            .execute(
                &mut stage,
                &AuthorId::system(),
                "attr.set",
                json!({"path":"/Card","attr":"kind","value":{"type":"string","value":"sequence"}}),
            )
            .unwrap();
        for n in 0..12u8 {
            std::fs::write(root.join(format!("original{n:03}.png")), [n]).unwrap();
        }
        mount.0.state.lock().choice.role = Role::Export;
        let open = || {
            let mut files = AssetFiles::new(None);
            let ranges = [(
                PrimPath::new("/Film").unwrap(),
                Time::ZERO,
                Time::from_seconds(1.),
            )];
            mount
                .check(false)
                .prepare(
                    Arc::new(PreviewSnapshot::take(&stage)),
                    &ranges,
                    &mut files,
                    || false,
                )
                .unwrap();
            files
        };
        if case == "agent" {
            let item = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
            let span = (
                PrimPath::new("/Film").unwrap(),
                Time::ZERO,
                Time::from_flicks(1),
            );
            let check = |mount: &Mounted, cached: bool| {
                let mut files = AssetFiles::new(None);
                mount
                    .check(false)
                    .prepare(
                        Arc::new(PreviewSnapshot::take(&stage)),
                        std::slice::from_ref(&span),
                        &mut files,
                        || false,
                    )
                    .unwrap();
                assert_eq!(
                    files
                        .file(&item)
                        .unwrap()
                        .unwrap()
                        .starts_with(&mount.0.cache),
                    cached
                );
            };
            check(&mount, false);
            assert!(!mount.0.cache.exists());
            let frame = open().file(&item).unwrap().unwrap();
            let middle = frame.with_file_name("original005.png");
            let held = root.join("held");
            std::fs::rename(&middle, &held).unwrap();
            check(&mount, false);
            assert!(!middle.exists());
            std::fs::rename(&held, &middle).unwrap();
            for _ in 0..20 {
                check(&mount, true);
            }
            return;
        }
        let first = open();
        let second = open();
        let item = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
        let frame = second.file(&item).unwrap().unwrap();
        assert!(frame.starts_with(&mount.0.cache));
        let mut movie = Vec::new();
        for n in 0..12 {
            if n == 4 {
                space::clean(mount.0.cache.parent().unwrap(), true);
            }
            movie.extend(
                std::fs::read(frame.with_file_name(format!("original{n:03}.png"))).unwrap(),
            );
        }
        assert_eq!(movie, (0..12).collect::<Vec<u8>>());
        drop(first);
        assert!(frame.exists());
        drop(second);
        assert!(!frame.exists());
        assert!(!mount.0.cache.exists(), "an empty cache directory remained");
        return;
    }
    if matches!(
        case,
        "automatic" | "local" | "script" | "missing" | "failed"
    ) {
        {
            let mut s = mount.0.state.lock();
            s.choice.role = if case == "script" {
                Role::Ask
            } else {
                Role::Export
            };
            if case == "failed" {
                s.error = true;
            }
            if case == "missing" {
                std::fs::remove_file(&source).unwrap();
            }
            if case == "local" {
                s.policy.mode = Mode::Local;
                let mut missing = FootagePlan::default();
                missing.missing.insert(PrimPath::new("/Card").unwrap());
                s.plan = Some(Arc::new(missing));
                std::fs::remove_file(&source).unwrap();
            }
        }
        mount.0.playing.store(true, Ordering::Relaxed);
        let mut files = AssetFiles::new(None);
        let start = Instant::now();
        let ranges = [(
            PrimPath::new("/Film").unwrap(),
            Time::ZERO,
            Time::from_seconds(1.),
        )];
        mount
            .check(case != "script")
            .prepare(
                Arc::new(PreviewSnapshot::take(&stage)),
                &ranges,
                &mut files,
                || start.elapsed() > Duration::from_secs(2),
            )
            .expect("render must continue without an answer");
        assert!(mount.0.state.lock().output.is_none());
        if case == "automatic" {
            let item = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
            assert_eq!(
                std::fs::read(files.file(&item).unwrap().unwrap()).unwrap(),
                b"picture"
            );
            assert!(
                files
                    .file(&item)
                    .unwrap()
                    .unwrap()
                    .starts_with(&mount.0.cache)
            );
        } else {
            assert!(!mount.0.cache.exists());
        }
        return;
    }
    for answer in [Answer::Cancel, Answer::Direct, Answer::Copy] {
        let allow = answer == Answer::Copy;
        let direct = answer == Answer::Direct;
        let check = mount.check(true);
        let snapshot = PreviewSnapshot::take(&stage);
        let worker = std::thread::spawn(move || {
            let mut files = AssetFiles::new(None);
            let ranges = [(
                PrimPath::new("/Film").unwrap(),
                Time::ZERO,
                Time::from_seconds(1.),
            )];
            check
                .prepare(Arc::new(snapshot), &ranges, &mut files, || false)
                .map(|_| files)
        });
        let start = Instant::now();
        loop {
            if let Some(q) = mount.0.state.lock().output.take() {
                assert_eq!((q.count, q.bytes), (1, 7));
                assert!(!worker.is_finished());
                q.answer.send(answer).unwrap();
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5) && !worker.is_finished());
            std::thread::sleep(Duration::from_millis(5));
        }
        let result = worker.join().unwrap();
        if allow {
            std::fs::remove_file(&source).unwrap();
            let asset = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
            let mut files = result.unwrap();
            if case == "restart" {
                files = AssetFiles::new(None);
                let check = mount.check(true);
                let snapshot = PreviewSnapshot::take(&stage);
                let start = Instant::now();
                let ranges = [(
                    PrimPath::new("/Film").unwrap(),
                    Time::ZERO,
                    Time::from_seconds(1.),
                )];
                check
                    .prepare(Arc::new(snapshot), &ranges, &mut files, || {
                        start.elapsed() > Duration::from_secs(2)
                    })
                    .expect("completed copy ignored after disconnect");
            }
            let file = files.file(&asset).unwrap().unwrap();
            assert!(file.starts_with(&mount.0.cache));
            assert_eq!(std::fs::read(file).unwrap(), b"picture");
        } else {
            assert_eq!(result.is_ok(), direct);
            assert!(!mount.0.cache.exists());
        }
    }
}

#[test]
fn scripts_do_not_wait_for_consent_and_an_unavailable_mount_never_blocks_rendering() {
    for case in ["script", "missing", "failed"] {
        check_original(case);
    }
}
