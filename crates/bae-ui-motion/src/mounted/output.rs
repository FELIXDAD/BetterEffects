//! An export checks its own snapshot and batch before opening an output.
//! Waiting for consent never blocks the window or holds the queue lock.
use super::*;
use bae_package::RenderSpan;
use bae_render::AssetFiles;
use bae_ui::{
    dialog::{self, Outcome},
    tr,
};
use std::sync::mpsc;

pub(crate) struct Check(Arc<Core>);

pub(super) struct Question {
    count: usize,
    bytes: u64,
    possible: bool,
    answer: mpsc::Sender<bool>,
}

impl Mounted {
    pub(crate) fn check(&self) -> Check {
        Check(self.0.clone())
    }
}

impl State {
    pub(super) fn output_question(&mut self, ctx: &egui::Context) -> bool {
        let Some(q) = &self.output else {
            return false;
        };
        let id = egui::Id::new("prepare-mounted-output");
        let answer = dialog::window(ctx, id, tr("Remote Footage"), |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(280., 430.));
            ui.label(tr("Original files still needed: {n}").replace("{n}", &q.count.to_string()));
            if q.possible {
                choice::estimate(ui, q.bytes, self.policy.speed);
                if self.metered {
                    ui.label(tr("Metered connection. Copying uses data."));
                }
            } else {
                ui.label(tr(
                    "Some originals are unavailable. Connect the shared folder or relink them.",
                ));
            }
            dialog::buttons_labeled(ui, q.possible, tr("Copy Then Render"), tr("Cancel"))
        });
        if matches!(answer, Some(Outcome::Ok | Outcome::Cancel))
            || dialog::closed_by_title_bar(ctx, id)
        {
            let yes = answer == Some(Outcome::Ok) && q.possible;
            let _ = q.answer.send(yes);
            self.output = None;
        }
        true
    }
}

const CHECK_FAILED: &str = "Could not check the originals. Reconnect and try again.";
const COPY_FAILED: &str =
    "Could not copy the originals. Check the shared folder and local disk space.";

impl Check {
    pub(crate) fn prepare(
        self,
        snapshot: &PreviewSnapshot,
        ranges: &[RenderSpan],
        files: &mut AssetFiles,
        stopped: impl Fn() -> bool,
    ) -> Result<(), Option<&'static str>> {
        let core = self.0;
        let cancelled = || stopped() || core.closed.load(Ordering::Acquire);
        // A render can begin before the first background scan finishes.
        let start = Instant::now();
        let (profile, ctx, remote) = loop {
            if cancelled() {
                return Err(None);
            }
            let s = core.state.lock();
            if !s.profile.as_os_str().is_empty() {
                let check =
                    s.policy.remote() || s.plan.as_ref().is_some_and(|p| !p.missing.is_empty());
                if !check {
                    return Ok(());
                }
                break (s.profile.clone(), s.ctx.clone(), s.policy.remote());
            }
            if s.error || start.elapsed() > Duration::from_secs(30) {
                return Err(Some(CHECK_FAILED));
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(100));
        };
        let stage = snapshot.restore().map_err(|_| Some(CHECK_FAILED))?;
        let plan = FootagePlan::scan(&stage, files.locator(), Some(ranges));
        if !remote && plan.missing.is_empty() {
            return Ok(());
        }
        let (count, bytes) = plan.pending(&core.cache);
        if count > 0 {
            let ctx = ctx.ok_or(Some(CHECK_FAILED))?;
            let (answer, rx) = mpsc::channel();
            let possible = plan.missing.is_empty();
            {
                let mut s = core.state.lock();
                if s.profile != profile || s.output.is_some() {
                    return Err(Some(CHECK_FAILED));
                }
                s.output = Some(Question {
                    count,
                    bytes,
                    possible,
                    answer,
                });
            }
            ctx.request_repaint();
            loop {
                if cancelled() {
                    core.state.lock().output = None;
                    ctx.request_repaint();
                    return Err(None);
                }
                match rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(true) if possible => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => return Err(None),
                }
            }
            {
                let mut s = core.state.lock();
                if s.profile != profile {
                    return Err(Some(CHECK_FAILED));
                }
                s.choice.role = Role::Export;
                s.choice.paused = false;
                s.preparing = true;
            }
            let result = core.copy(&plan, &profile, true, &cancelled);
            core.state.lock().preparing = false;
            ctx.request_repaint();
            if cancelled() {
                return Err(None);
            }
            if !matches!(result, Ok(true)) {
                return Err(Some(COPY_FAILED));
            }
        }
        if cancelled() {
            return Err(None);
        }
        files.use_originals(plan.available(&core.cache).ok_or(Some(COPY_FAILED))?);
        Ok(())
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Original files still needed: {n}", "还差 {n} 个原片"),
    ("Copy Then Render", "拉完自动导出"),
    (CHECK_FAILED, "无法检查原片，请重新连接后再试。"),
    (
        COPY_FAILED,
        "无法复制原片，请检查共享文件夹和本机剩余空间。",
    ),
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

#[cfg(test)]
fn check_original(case: &str) {
    use bae_model::{AssetFile, AuthorId, CommandRegistry, PrimPath, Time};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("original.png");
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
    if matches!(case, "automatic" | "local") {
        {
            let mut s = mount.0.state.lock();
            s.choice.role = Role::Export;
            if case == "local" {
                s.policy.mode = Mode::Local;
                let mut missing = FootagePlan::default();
                missing.missing.insert(PrimPath::new("/Card").unwrap());
                s.plan = Some(Arc::new(missing));
                std::fs::remove_file(&source).unwrap();
            }
        }
        let mut files = AssetFiles::new(None);
        let start = Instant::now();
        let ranges = [(
            PrimPath::new("/Film").unwrap(),
            Time::ZERO,
            Time::from_seconds(1.),
        )];
        mount
            .check()
            .prepare(&PreviewSnapshot::take(&stage), &ranges, &mut files, || {
                start.elapsed() > Duration::from_secs(2)
            })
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
    for allow in [false, true] {
        let check = mount.check();
        let snapshot = PreviewSnapshot::take(&stage);
        let worker = std::thread::spawn(move || {
            let mut files = AssetFiles::new(None);
            let ranges = [(
                PrimPath::new("/Film").unwrap(),
                Time::ZERO,
                Time::from_seconds(1.),
            )];
            check
                .prepare(&snapshot, &ranges, &mut files, || false)
                .map(|_| files)
        });
        let start = Instant::now();
        loop {
            if let Some(q) = mount.0.state.lock().output.take() {
                assert!(q.possible);
                assert_eq!((q.count, q.bytes), (1, 7));
                assert!(!worker.is_finished());
                q.answer.send(allow).unwrap();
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
                let check = mount.check();
                let snapshot = PreviewSnapshot::take(&stage);
                let start = Instant::now();
                let ranges = [(
                    PrimPath::new("/Film").unwrap(),
                    Time::ZERO,
                    Time::from_seconds(1.),
                )];
                check
                    .prepare(&snapshot, &ranges, &mut files, || {
                        start.elapsed() > Duration::from_secs(2)
                    })
                    .expect("completed copy ignored after disconnect");
            }
            let file = files.file(&asset).unwrap().unwrap();
            assert!(file.starts_with(&mount.0.cache));
            assert_eq!(std::fs::read(file).unwrap(), b"picture");
        } else {
            assert!(matches!(result, Err(None)));
            assert!(!mount.0.cache.exists());
        }
    }
}
