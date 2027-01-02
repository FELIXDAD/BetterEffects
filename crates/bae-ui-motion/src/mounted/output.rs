//! Only a verified set of originals may reach a local-copy render.
use super::*;
use bae_model::ColdSort as _;
use bae_package::RenderSpan;
use bae_render::AssetFiles;
use bae_ui::{dialog, tr};
use parking_lot::Condvar;

pub(crate) struct Check(
    Arc<Core>,
    bool,
    Option<fn(usize)>,
    Vec<bae_render::ProxyUse>,
);

fn unavailable() -> String {
    tr("Could not prepare originals. Check the shared folder and disk space, then retry.")
        .to_owned()
}

#[derive(Debug, PartialEq)]
enum Answer {
    Copy,
    Direct,
    Cancel,
}

// Both the file worker and the dialog return one value. A single slot
// keeps the render worker interruptible without allocating message queues.
struct Reply<T> {
    value: Mutex<Option<T>>,
    ready: Condvar,
}

impl<T> Reply<T> {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            value: Mutex::new(None),
            ready: Condvar::new(),
        })
    }

    fn send(&self, value: T) {
        *self.value.lock() = Some(value);
        self.ready.notify_one();
    }

    fn wait(
        self: &Arc<Self>,
        stopped: &dyn Fn() -> bool,
        timeout: Option<Duration>,
    ) -> Result<T, String> {
        let start = Instant::now();
        loop {
            if stopped() {
                return Err(String::new());
            }
            let mut slot = self.value.lock();
            if let Some(value) = slot.take() {
                return Ok(value);
            }
            // The producer has gone away, or the mount is unresponsive.
            if Arc::strong_count(self) == 1 || timeout.is_some_and(|d| start.elapsed() >= d) {
                return Err(unavailable());
            }
            self.ready.wait_for(&mut slot, Duration::from_millis(100));
        }
    }
}

pub(super) struct Question {
    count: usize,
    bytes: u64,
    shortage: u64,
    answer: Arc<Reply<Answer>>,
}

impl Mounted {
    /// A windowless render can only use explicit, persisted consent on this network.
    pub fn prepare_saved(
        &self,
        stage: &Stage,
        range: RenderSpan,
        files: &mut AssetFiles,
        progress: Option<fn(usize)>,
    ) -> Result<(), String> {
        if !self.0.settings.is_dir() {
            return Ok(());
        }
        let (network, metered) = (self.0.network)();
        let profile = self.0.settings.join(key(network.as_bytes()));
        let Some(policy) =
            Policy::read(&profile).filter(|p| !metered && p.remote() && p.role == Role::Export)
        else {
            return Ok(());
        };
        {
            let mut s = self.0.state.lock();
            s.profile = profile;
            s.policy = policy;
            s.choice.role = policy.role;
        }
        Check(self.0.clone(), false, progress, Vec::new()).prepare(
            Arc::new(PreviewSnapshot::take(stage)),
            &[range],
            files,
            || false,
        )
    }

    pub(crate) fn check(&self, interactive: bool) -> Check {
        Check(self.0.clone(), interactive, None, Vec::new())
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
            q.answer.send(answer);
            self.output = None;
        }
        true
    }
}

impl Check {
    pub(crate) fn with_proxies(mut self, proxies: Vec<bae_render::ProxyUse>) -> Self {
        self.3 = proxies;
        self
    }

    pub(crate) fn prepare(
        self,
        snapshot: Arc<PreviewSnapshot>,
        ranges: &[RenderSpan],
        files: &mut AssetFiles,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.prepare_batch(snapshot, ranges, files, &stopped)
    }

    fn prepare_batch(
        self,
        snapshot: Arc<PreviewSnapshot>,
        ranges: &[RenderSpan],
        files: &mut AssetFiles,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let core = self.0;
        let cancelled = || stopped() || core.closed.load(Ordering::Acquire);
        let (profile, ctx, automatic, failed) = {
            let s = core.state.lock();
            if s.nearby {
                return Ok(());
            }
            let failed = s.profile.as_os_str().is_empty() || s.error;
            let automatic = s.choice.role == Role::Export;
            if !failed && (!s.policy.remote() || (!automatic && !self.1)) {
                return Ok(());
            }
            (s.profile.clone(), s.ctx.clone(), automatic, failed)
        };
        if failed
            && core
                .route
                .is_some_and(|route| !route(&core.project, core.address.as_deref()))
        {
            return Ok(());
        }
        // Isolate filesystem calls that could hang on an unmounted share.
        let reply = Reply::new();
        let worker = reply.clone();
        let joined = core.address.is_some();
        let locator = if joined {
            // A linked document's relative paths and mappings might name
            // unrelated files beside a later Save As destination.
            bae_package::AssetLocator::default()
        } else {
            files.locator().clone()
        };
        let ranges = ranges.to_vec();
        let root = core.cache.clone();
        let proxies = self.3;
        background(move || {
            let Ok(stage) = snapshot.restore() else {
                return;
            };
            let mut plan = FootagePlan::for_session(
                &stage,
                &locator,
                Some(&ranges),
                joined,
                &|index, source, comp| {
                    use bae_render::ProxyUse;
                    let proxy = match proxies.get(index).copied().unwrap_or_default() {
                        ProxyUse::None => return false,
                        ProxyUse::CompsOnly if !comp => return false,
                        ProxyUse::Current => bae_model::asset::proxy_in_use(&stage, source),
                        _ => bae_model::asset::proxy_of(&stage, source),
                    };
                    proxy
                        .and_then(|path| stage.prim(&path))
                        .is_some_and(|view| FootagePlan::has_proxy(&view, &locator, joined))
                },
            );
            let mut offline = std::collections::HashMap::new();
            let mut missing = Vec::new();
            plan.missing.retain(|path| {
                if let Some(item) = stage.prim(path) {
                    if let Some(cached) = FootagePlan::local_copy(&item, &root) {
                        offline.insert(path.clone(), cached);
                        return false;
                    }
                    if let Some(file) = bae_model::AssetFile::from_prim(&item) {
                        missing.push(file.file_name().to_owned());
                        return true;
                    }
                }
                missing.push(path.to_string());
                true
            });
            missing.cold_sort();
            let pending = plan.pending(&root);
            worker.send((plan, offline, pending, missing));
        });
        let (plan, offline, (count, bytes), missing) =
            reply.wait(&cancelled, Some(Duration::from_secs(30)))?;
        if !missing.is_empty() {
            return Err(format!(
                "{}\n{}",
                tr("Reconnect or relink these originals before rendering."),
                missing.join("\n")
            ));
        }
        if plan.files.is_empty() && offline.is_empty() {
            return Ok(());
        }
        if failed {
            return Err(unavailable());
        }
        if count > 0 {
            if !automatic {
                let Some(ctx) = ctx else {
                    return Err(unavailable());
                };
                let shortage = space::missing(&core.cache, bytes);
                let answer = Reply::new();
                {
                    let mut s = core.state.lock();
                    if s.profile != profile || s.output.is_some() {
                        return Err(unavailable());
                    }
                    s.output = Some(Question {
                        count,
                        bytes,
                        shortage,
                        answer: answer.clone(),
                    });
                }
                ctx.request_repaint();
                match answer.wait(&cancelled, None) {
                    Ok(Answer::Copy) => {}
                    Ok(Answer::Direct) => return Ok(()),
                    Ok(Answer::Cancel) => return Err(String::new()),
                    Err(error) => {
                        core.state.lock().output = None;
                        ctx.request_repaint();
                        return Err(error);
                    }
                }
            }
            {
                let mut s = core.state.lock();
                if s.profile != profile {
                    return Err(unavailable());
                }
                s.preparing = true;
                s.remaining = count;
            }
            // The CLI reports at block boundaries on the copy thread. No
            // separate timer thread or progress messages for interactive jobs.
            let last = std::cell::Cell::new(Instant::now());
            if let Some(report) = self.2 {
                report(count);
            }
            let result = core.copy(&plan, &profile, true, &|| {
                if let Some(report) = self.2
                    && last.get().elapsed() >= Duration::from_secs(10)
                {
                    last.set(Instant::now());
                    let n = core.state.lock().remaining;
                    if n > 0 {
                        report(n);
                    }
                }
                cancelled()
            });
            {
                let mut s = core.state.lock();
                s.preparing = false;
                s.remaining = 0;
            }
            if cancelled() {
                return Err(String::new());
            }
            if !matches!(result, Ok(true)) {
                let shortage = core.state.lock().shortage;
                return Err(space::warning(shortage).unwrap_or_else(unavailable));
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
            return Ok(());
        }
        Err(unavailable())
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    (
        "Could not prepare originals. Check the shared folder and disk space, then retry.",
        "原片未备齐，请检查共享文件夹和磁盘空间后重试。",
    ),
    (
        "Reconnect or relink these originals before rendering.",
        "请连接共享盘或重新链接以下原片，再导出。",
    ),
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
fn stopping_an_active_export_saves_only_checked_blocks_and_can_resume() {
    check_original("stop");
}

#[test]
#[ignore = "set TMPDIR to a volume with less than 10 GB free"]
fn short_cache_volume_refuses_an_export_before_creating_a_partial_file() {
    check_original("short");
}

#[test]
fn available_proxies_skip_only_their_own_queue_item() {
    check_original("proxy");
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
    if case == "stop" {
        std::fs::write(&source, vec![23u8; (3 << 20) + 77]).unwrap();
    } else {
        std::fs::write(&source, b"picture").unwrap();
    }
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
    if matches!(case, "stop" | "short") {
        let mut files = AssetFiles::new(None);
        let item = stage.prim(&PrimPath::new("/Card").unwrap()).unwrap();
        // The resolver normalizes symlinked temp directories and drive prefixes.
        let resolved = files.file(&item).unwrap().unwrap();
        let original = bae_model::asset::mounted::Original::read(&resolved).unwrap();
        let dir = FootagePlan::directory(&mount.0.cache, &resolved);
        let ranges = [(
            PrimPath::new("/Film").unwrap(),
            Time::ZERO,
            Time::from_seconds(1.),
        )];
        mount.0.state.lock().choice.role = Role::Export;
        let prepare = |files: &mut AssetFiles, stop: bool| {
            mount.check(true).prepare(
                Arc::new(PreviewSnapshot::take(&stage)),
                &ranges,
                files,
                || stop && original.remaining(&dir) < original.bytes,
            )
        };
        let error = prepare(&mut files, case == "stop").unwrap_err();
        assert_eq!(mount.remaining(), 0);
        assert!(!mount.0.state.lock().preparing);
        assert!(!original.destination(&dir).exists());
        assert_eq!(files.file(&item).unwrap().unwrap(), resolved);
        if case == "short" {
            let free = bae_platform::disk::available_bytes(&mount.0.cache).unwrap();
            assert!(free < 10_000_000_000, "run on a small temporary volume");
            let shortage = mount.0.state.lock().shortage;
            assert!(shortage > 0 && shortage != u64::MAX);
            assert_eq!(error, space::warning(shortage).unwrap());
            assert!(!mount.0.cache.exists());
            println!("Refused before writing, {free} bytes free, {shortage} more bytes needed");
        } else {
            assert!(error.is_empty());
            assert_eq!(original.remaining(&dir), original.bytes - (1 << 20));
            prepare(&mut files, false).unwrap();
            assert_eq!(
                files.file(&item).unwrap().unwrap(),
                original.destination(&dir)
            );
            assert_eq!(
                std::fs::read(original.destination(&dir)).unwrap(),
                std::fs::read(&source).unwrap()
            );
            println!("Stopped after 1 MiB, resumed to the original bytes");
        }
        return;
    }
    if case == "proxy" {
        use bae_render::ProxyUse;
        let proxy = root.join("offline-proxy.png");
        std::fs::write(&proxy, b"proxy").unwrap();
        let file = AssetFile::from_path(&proxy, None, false).unwrap();
        for (command, params) in [
            (
                "prim.create",
                json!({"path":"/Card/proxy","prim_type":"Asset"}),
            ),
            ("asset.set_file", json!({"path":"/Card/proxy","file":file})),
        ] {
            commands
                .execute(&mut stage, &AuthorId::system(), command, params)
                .unwrap();
        }
        std::fs::remove_file(&source).unwrap();
        mount.0.state.lock().choice.role = Role::Export;
        let span = (
            PrimPath::new("/Film").unwrap(),
            Time::ZERO,
            Time::from_seconds(1.),
        );
        let check = |uses: Vec<ProxyUse>| {
            let ranges = vec![span.clone(); uses.len()];
            mount.check(true).with_proxies(uses).prepare(
                Arc::new(PreviewSnapshot::take(&stage)),
                &ranges,
                &mut AssetFiles::new(None),
                || false,
            )
        };
        check(vec![ProxyUse::All]).unwrap();
        assert!(
            check(vec![ProxyUse::All, ProxyUse::None])
                .unwrap_err()
                .contains("original000.png")
        );
        std::fs::remove_file(&proxy).unwrap();
        assert!(check(vec![ProxyUse::All]).is_err());
        assert!(!mount.0.cache.exists());
        return;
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
            mount
                .prepare_saved(
                    &stage,
                    span.clone(),
                    &mut files,
                    Some(|n| LEFT.store(n, Ordering::Relaxed)),
                )
                .unwrap();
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
            let agent = space::AgentCopies::default();
            let check = |agent: &space::AgentCopies| {
                let mut files = AssetFiles::new(None);
                agent.resolve(&stage, &mount.0.cache, &mut files);
                files.file(&item).unwrap()
            };
            assert_eq!(
                check(&agent).unwrap().canonicalize().unwrap(),
                source.canonicalize().unwrap()
            );
            assert_eq!(agent.scans(), 0);
            assert!(!mount.0.cache.exists());
            let frame = open().file(&item).unwrap().unwrap();
            std::fs::write(&source, b"new take").unwrap();
            assert_eq!(std::fs::read(check(&agent).unwrap()).unwrap(), b"new take");
            assert_eq!(agent.scans(), 0);
            std::fs::remove_file(&source).unwrap();
            let middle = frame.with_file_name("original005.png");
            let held = root.join("held");
            std::fs::rename(&middle, &held).unwrap();
            assert!(check(&agent).is_none());
            assert!(!middle.exists());
            std::fs::rename(&held, &middle).unwrap();
            let agent = space::AgentCopies::default();
            for _ in 0..20 {
                assert_eq!(check(&agent).as_deref(), Some(frame.as_path()));
            }
            assert_eq!(agent.scans(), 1);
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
        let result = mount.check(case != "script").prepare(
            Arc::new(PreviewSnapshot::take(&stage)),
            &ranges,
            &mut files,
            || start.elapsed() > Duration::from_secs(2),
        );
        if case == "missing" {
            assert!(result.unwrap_err().contains("original000.png"));
        } else if case == "failed" {
            assert!(result.is_err());
        } else {
            result.expect("local and unattended renders need no answer");
        }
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
                q.answer.send(answer);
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
fn scripts_do_not_prompt_and_requested_local_exports_stop_on_missing_media() {
    for case in ["script", "missing", "failed"] {
        check_original(case);
    }
}
