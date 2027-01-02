use super::*;
use bae_ui::{
    dialog::{self, Outcome},
    tr,
};
use std::thread;

#[derive(Default)]
pub(super) struct Choice {
    pub role: Role,
    pub remember: bool,
    pub showing: bool,
    last_busy: Option<Instant>,
    pub paused: bool,
    pub working: bool,
    pub failed: bool,
    pub done: u64,
    pub size: u64,
    pub started: bool,
}

impl State {
    fn show_offer(&mut self, now: Instant, busy: bool) -> bool {
        if !self.offer() {
            self.choice.showing = false;
        } else if !self.choice.showing {
            let since = self.choice.last_busy.get_or_insert(now);
            if busy {
                *since = now;
            } else {
                self.choice.showing = now.duration_since(*since) >= Duration::from_secs(2);
            }
        }
        self.choice.showing
    }
    fn offer(&self) -> bool {
        self.policy.remote()
            && self.choice.role == Role::Ask
            && self
                .plan
                .as_ref()
                .is_some_and(|p| !p.files.is_empty() || !p.missing.is_empty())
    }

    fn fetch(&self) -> bool {
        self.policy.remote() && self.choice.role == Role::Export
    }
}

pub(super) fn estimate(ui: &mut egui::Ui, bytes: u64, speed: u64) {
    let gb = format!("{:.2}", bytes as f64 / 1e9);
    ui.label(if speed == 0 {
        tr("Originals: {gb} GB. Time unknown.").replace("{gb}", &gb)
    } else {
        let minutes = bytes.div_ceil(speed).div_ceil(60).max(1);
        tr("Originals: {gb} GB, about {min} min.")
            .replace("{gb}", &gb)
            .replace("{min}", &minutes.to_string())
    });
}

impl Mounted {
    pub(crate) fn asking(&self) -> bool {
        let state = self.0.state.lock();
        state.output.is_some() || (!state.preparing && state.choice.showing)
    }

    pub(crate) fn dialog(&self, ctx: &egui::Context, playing: bool) -> bool {
        self.0.playing.store(playing, Ordering::Relaxed);
        let mut state = self.0.state.lock();
        if state.output_question(ctx) {
            return true;
        }
        if state.preparing {
            return false;
        }
        if state.show_offer(
            Instant::now(),
            playing
                || ctx.input(|i| {
                    i.pointer.any_down()
                        || i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Key { .. }
                                    | egui::Event::Text(_)
                                    | egui::Event::MouseWheel { .. }
                            )
                        })
                }),
        ) {
            let id = egui::Id::new("remote-originals");
            let result = dialog::window(ctx, id, tr("Remote Footage"), |ui| {
                ui.set_width((ctx.content_rect().width() - 60.).clamp(280., 430.));
                ui.label(tr(if state.metered {
                    "Copy originals for local export over this metered connection?"
                } else {
                    "Copy originals in the background for local export?"
                }));
                ui.checkbox(&mut state.choice.remember, tr("Remember this choice"));
                dialog::buttons_labeled(ui, true, tr("Export Here"), tr("Edit Only"))
            });
            if matches!(result, Some(Outcome::Ok | Outcome::Cancel))
                || dialog::closed_by_title_bar(ctx, id)
            {
                state.choice.showing = false;
                state.choice.role = if result == Some(Outcome::Ok) {
                    Role::Export
                } else {
                    Role::Edit
                };
                state.policy.role = if state.choice.remember {
                    state.choice.role
                } else {
                    Role::Ask
                };
                self.persist(&state);
                ctx.request_repaint();
            }
            return true;
        }
        if state.offer() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if state.fetch()
            && !state.clearing
            && !state.choice.started
            && !state.choice.working
            && let Some(plan) = state.plan.clone()
        {
            state.choice.started = true;
            state.choice.working = true;
            state.choice.failed = false;
            let core = self.0.clone();
            let profile = state.profile.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let result = core.copy(&plan, &profile, false, &|| false);
                let mut s = core.state.lock();
                s.choice.working = false;
                if profile != s.profile {
                    return;
                }
                s.choice.failed = result.is_err();
                if s.choice.failed || !plan.missing.is_empty() {
                    s.retry = Some(Instant::now() + Duration::from_secs(30));
                }
                if matches!(result, Ok(false)) && !s.clearing {
                    s.choice.started = false;
                }
                drop(s);
                ctx.request_repaint();
            });
        }
        false
    }

    fn persist(&self, state: &State) {
        let profile = state.profile.clone();
        let core = self.0.clone();
        thread::spawn(move || {
            let _guard = core.writes.lock();
            let state = core.state.lock();
            if state.profile != profile {
                return;
            }
            let policy = state.policy;
            drop(state);
            if save(&profile, policy).is_err() {
                core.state.lock().error = true;
            }
        });
    }

    /// The Project preferences button operates on this project and network,
    /// never on the preferences shared by all projects.
    pub fn preferences(&self, ctx: &egui::Context) -> bool {
        let id = egui::Id::new("mounted-settings");
        let mut s = self.0.state.lock();
        let result = dialog::window(ctx, id, tr("Remote Footage"), |ui| {
            ui.set_width(360.);
            if s.profile.as_os_str().is_empty() {
                ui.label(tr("Checking original files..."));
            } else {
                let before = (s.policy.mode, s.choice.role, s.choice.remember);
                ui.horizontal(|ui| {
                    for (mode, label) in [
                        (Mode::Auto, "Automatic"),
                        (Mode::Local, "Treat as Local"),
                        (Mode::Remote, "Treat as Remote"),
                    ] {
                        ui.radio_value(&mut s.policy.mode, mode, tr(label));
                    }
                });
                if s.metered {
                    ui.label(tr("Metered connection. Copying uses data."));
                }
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.choice.role, Role::Edit, tr("Edit Only"));
                    ui.radio_value(&mut s.choice.role, Role::Export, tr("Export Here"));
                });
                ui.checkbox(&mut s.choice.remember, tr("Remember this choice"));
                if before != (s.policy.mode, s.choice.role, s.choice.remember) {
                    s.policy.role = if s.choice.remember {
                        s.choice.role
                    } else {
                        Role::Ask
                    };
                    s.choice.started = false;
                    self.persist(&s);
                }
                estimate(
                    ui,
                    s.choice.size.saturating_sub(s.choice.done),
                    s.policy.speed,
                );
                space::explain(ui, s.shortage);
                if s.plan.as_ref().is_some_and(|p| !p.missing.is_empty()) {
                    ui.label(tr(
                        "Some originals are unavailable. Connect the shared folder or relink them.",
                    ));
                }
                if s.choice.failed || s.error || s.shortage != 0 {
                    ui.label(tr("Check the shared folder and local disk space."));
                    if ui.button(tr("Retry")).clicked() {
                        s.choice.started = false;
                        s.checked = None;
                        s.probe = None;
                    }
                }
                if s.choice.working {
                    ui.checkbox(&mut s.choice.paused, tr("Pause Copying"));
                    if self.0.playing.load(Ordering::Relaxed) {
                        ui.label(tr("Paused during playback."));
                    }
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
            }
            dialog::button(ui, tr("Close"), 0.).clicked()
        });
        !result.unwrap_or(false)
            && !dialog::closed_by_title_bar(ctx, id)
            && !ctx.input(|i| i.key_pressed(egui::Key::Escape))
    }
}

impl Core {
    pub(super) fn copy(
        &self,
        plan: &FootagePlan,
        profile: &Path,
        output: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> std::io::Result<bool> {
        let _guard = self.writer.lock();
        let (count, bytes) = plan.pending(&self.cache);
        if count == 0 || plan.files.is_empty() {
            return Ok(true);
        }
        let shortage = space::missing(&self.cache, bytes);
        self.state.lock().shortage = shortage;
        if shortage != 0 {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        space::mark(&self.cache)?;
        let _lease = space::lease(&self.cache)?;
        let mut done = 0;
        for file in plan.files.values() {
            let dir = FootagePlan::directory(&self.cache, &file.source);
            if file.ready(&dir) {
                continue;
            }
            let remaining = file.remaining(&dir);
            let step = |at: u64| loop {
                if cancelled() {
                    return false;
                }
                let shortage = space::missing(&self.cache, (file.bytes - at).min(1 << 20));
                if shortage != 0 {
                    self.state.lock().shortage = shortage;
                    return false;
                }
                let mut s = self.state.lock();
                if s.clearing
                    || (!output && s.preparing)
                    || self.closed.load(Ordering::Acquire)
                    || profile != s.profile
                    || (!output && !s.fetch())
                {
                    return false;
                }
                if !output {
                    s.choice.done = done + at.saturating_sub(file.bytes - remaining);
                }
                if output || (!s.choice.paused && !self.playing.load(Ordering::Relaxed)) {
                    return true;
                }
                drop(s);
                thread::sleep(Duration::from_millis(100));
            };
            let finished = step(file.bytes - remaining) && file.fetch(&dir, step)?;
            if self.state.lock().shortage != 0 {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            if !finished {
                return Ok(false);
            }
            if output {
                let mut s = self.state.lock();
                s.remaining = s.remaining.saturating_sub(1);
            }
            done += remaining;
        }
        if plan.record_copies(&self.cache).is_ok() {
            let _ = space::mark(&self.cache);
        }
        if !output {
            self.state.lock().choice.done = done;
        }
        Ok(true)
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Could not check free disk space.", "无法检查磁盘剩余空间。"),
    (
        "Free another {gb} GB to copy the originals.",
        "还需腾出 {gb} GB 才能拉原片。",
    ),
    ("Remote Footage", "异地素材"),
    (
        "Copy originals in the background for local export?",
        "是否在后台复制原片，供本机导出？",
    ),
    (
        "Copy originals for local export over this metered connection?",
        "当前网络按流量计费，仍要复制原片供本机导出吗？",
    ),
    (
        "Originals: {gb} GB. Time unknown.",
        "原片 {gb} GB，暂时无法估时。",
    ),
    (
        "Originals: {gb} GB, about {min} min.",
        "原片 {gb} GB，约需 {min} 分钟。",
    ),
    ("Edit Only", "仅编辑"),
    ("Export Here", "本机导出"),
    ("Remember this choice", "记住这次选择"),
    (
        "Metered connection. Copying uses data.",
        "此网络按流量计费，复制会消耗流量。",
    ),
    ("Treat as Local", "当作本地"),
    ("Treat as Remote", "当作异地"),
    ("Checking original files...", "正在检查原片..."),
    ("Pause Copying", "暂停复制"),
    ("Paused during playback.", "播放时已暂停复制。"),
    (
        "Some originals are unavailable. Connect the shared folder or relink them.",
        "部分原片不在，请连接共享文件夹或重新链接。",
    ),
    (
        "Check the shared folder and local disk space.",
        "请检查共享文件夹和本机剩余空间。",
    ),
];

#[test]
fn edit_only_keeps_the_worker_idle_and_a_metered_profile_needs_consent() {
    let mut s = State::default();
    s.policy.mode = Mode::Remote;
    s.policy.role = Role::Export;
    s.metered = true;
    let mut plan = FootagePlan::default();
    plan.missing
        .insert(bae_model::PrimPath::new("/camera").unwrap());
    s.plan = Some(Arc::new(plan));
    assert!(s.offer());
    assert!(!s.fetch());
    s.choice.role = Role::Edit;
    assert!(!s.offer());
    assert!(!s.fetch());
    s.choice.role = Role::Export;
    assert!(s.fetch());
    s.policy.mode = Mode::Local;
    assert!(!s.fetch());
}

#[test]
fn no_prompt_while_playing_or_dragging_and_clicking_does_not_close_it() {
    let mut s = State::default();
    s.policy.mode = Mode::Remote;
    let mut plan = FootagePlan::default();
    plan.missing
        .insert(bae_model::PrimPath::new("/card").unwrap());
    s.plan = Some(Arc::new(plan));
    let now = Instant::now();
    assert!(!s.show_offer(now, true));
    assert!(!s.show_offer(now + Duration::from_secs(8), true));
    assert!(!s.show_offer(now + Duration::from_millis(9999), false));
    assert!(s.show_offer(now + Duration::from_secs(10), false));
    assert!(s.show_offer(now + Duration::from_secs(11), true));
}

impl Mounted {
    // CI fixture only. Display the actual first-join offer after setup.
    pub fn first_offer(ctx: &egui::Context, home: &std::path::Path) {
        bae_ui::i18n::register_table!(ZH);
        let mount = Self::new(&home.join("film.bae"), &bae_platform::AppDirs::under_root(home), || unreachable!());
        let mut plan = FootagePlan::default();
        plan.missing.insert(bae_model::PrimPath::new("/plate").unwrap());
        {
            let mut s = mount.0.state.lock();
            s.policy.slow = true;
            s.plan = Some(Arc::new(plan));
            s.choice.showing = true;
        }
        assert!(mount.dialog(ctx, false));
    }
}
