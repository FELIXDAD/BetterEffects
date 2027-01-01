//! No I/O on the render thread or on the first pen event.
use super::workspace::PendingAlert;
use bae_ui::dialog::{Alert, AlertButton, AlertKind};
use bae_ui::{Invocation, settings::SettingsDialog, tr};
use bae_update::roto::{self, Action, State};
use bae_update::{Problem, Product};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{path::PathBuf, sync::Arc, thread::JoinHandle};

pub const GET: &str = "updates.roto_get";
pub const REMOVE: &str = "updates.roto_remove";
const FAILED: &str = "Model unavailable. Using current algorithm.";
const ASK: &str = "Download the Roto model (34 MB) from GitHub or rimlight.studio? You can keep using the current algorithm and download it later in Preferences > Updates.";
pub const ZH: &[(&str, &str)] = &[
    (
        ASK,
        "从 GitHub 或 rimlight.studio 下载 Roto 模型（34 MB）吗？可以继续用当前算法，稍后在“首选项 > 更新”中下载。",
    ),
    ("Model ready", "模型已就绪"),
    ("Using current algorithm", "使用当前算法"),
    (FAILED, "模型不可用，继续用当前算法。"),
    ("Downloading…", "正在下载…"),
    ("Checking model…", "正在检查模型…"),
];

#[derive(Default)]
pub struct Model {
    data: Option<PathBuf>,
    job: Option<JoinHandle<Result<State, Problem>>>,
    stop: Arc<AtomicBool>,
    used: bool,
    loaded: Option<Vec<u8>>,
    status: &'static str,
}

impl Model {
    pub fn new(dirs: Option<&bae_platform::AppDirs>) -> Self {
        Self {
            data: dirs.map(|d| d.data.clone()),
            ..Self::default()
        }
    }
    pub fn request(&mut self, id: &str) -> bool {
        match id {
            GET => self.start(Action::Download),
            REMOVE if self.job.is_some() => self.stop.store(true, Ordering::Relaxed),
            REMOVE => self.start(Action::Remove),
            _ => return false,
        }
        true
    }

    fn start(&mut self, action: Action) {
        let Some(data) = self.data.clone() else {
            return;
        };
        if self.job.is_some() {
            return;
        }
        self.stop.store(false, Ordering::Relaxed);
        let stop = self.stop.clone();
        self.status = match action {
            Action::Download => "Downloading…",
            Action::Remove => "Using current algorithm",
            _ => "Checking model…",
        };
        let worker = move || {
            let product = Product::bae(env!("CARGO_PKG_VERSION"));
            roto::run(&data, action, &product, &stop)
        };
        self.job = std::thread::Builder::new().spawn(worker).ok();
        if self.job.is_none() {
            self.status = FAILED;
        }
    }

    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        prefs: &mut SettingsDialog,
    ) -> Option<PendingAlert> {
        let page = prefs.is_open() && prefs.page() == "updates";
        let needed = bae_effects::ROTO_MODEL_NEEDED.load(Ordering::Relaxed);
        if self.job.is_none() && !self.used && needed && !ctx.input(|i| i.pointer.any_down()) {
            self.used = true;
            if self.loaded.is_none() {
                self.start(Action::Use);
            }
        } else if page && self.status.is_empty() {
            self.start(Action::Inspect);
        }
        let mut offer = false;
        if let Some(job) = self.job.take() {
            if !job.is_finished() || ctx.input(|i| i.pointer.any_down()) {
                self.job = Some(job);
            } else {
                let result = job.join().unwrap_or(Err(Problem::Interrupted));
                if self.stop.load(Ordering::Relaxed) {
                    self.start(Action::Remove);
                } else {
                    self.loaded = None;
                    self.status = match result {
                        Ok(State::Ready(bytes)) => {
                            self.loaded = Some(bytes);
                            "Model ready"
                        }
                        Ok(state) => {
                            offer = matches!(state, State::Ask);
                            "Using current algorithm"
                        }
                        Err(e) => {
                            tracing::warn!("Roto model: {e:?}");
                            FAILED
                        }
                    };
                }
            }
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if page {
            prefs.set_info("<RotoStatus>", tr(self.status));
            prefs.set_button_enabled(GET, self.job.is_none() && self.loaded.is_none());
        }
        offer.then(|| {
            let later = AlertButton::new(tr("Not Now")).default().cancel();
            let get = AlertButton::new(tr("Download"));
            PendingAlert {
                alert: Alert::new(AlertKind::Info, tr(ASK), vec![get, later]),
                then: vec![Some(Invocation::new(GET)), None],
            }
        })
    }
}
