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
const READY: &str = "Model ready";
const FAILED: &str = "Model unavailable. Using current algorithm.";
const ASK: &str = "Download the Roto model (34 MB) from GitHub or rimlight.studio? You can keep using the current algorithm and download it later in Preferences > Updates.";
pub const ZH: &[(&str, &str)] = &[
    (
        ASK,
        "从 GitHub 或 rimlight.studio 下载 Roto 模型（34 MB）吗？可以继续用当前算法，稍后在“首选项 > 更新”中下载。",
    ),
    (READY, "模型已就绪"),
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
    owner: Option<bae_model::PrimPath>,
    revision: u64,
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
            GET => {
                if self.loaded.is_none() {
                    self.start(Action::Download);
                }
            }
            REMOVE => {
                self.loaded = None;
                if self.job.is_some() {
                    self.stop.store(true, Ordering::Relaxed);
                } else {
                    self.start(Action::Remove);
                }
            }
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

    fn update_owner(&mut self, stage: &bae_model::Stage, requested: bool) {
        if (requested || self.owner.is_some()) && self.revision != stage.revision() {
            self.revision = stage.revision();
            self.owner = bae_effects::roto_model_owner(stage, self.owner.as_ref());
            if self.owner.is_none() {
                self.loaded = None;
                self.used = false;
            }
        }
    }

    fn accept(&mut self, bytes: Vec<u8>) {
        // The last effect may have gone away while the worker was verifying.
        if self.owner.is_some() {
            self.loaded = Some(bytes);
            self.used = true;
        }
    }

    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        prefs: &mut SettingsDialog,
        stage: &bae_model::Stage,
    ) -> Option<PendingAlert> {
        let page = prefs.is_open() && prefs.page() == "updates";
        self.update_owner(
            stage,
            bae_effects::ROTO_MODEL_NEEDED.swap(false, Ordering::Relaxed),
        );
        if self.job.is_none()
            && !self.used
            && self.owner.is_some()
            && !ctx.input(|i| i.pointer.any_down())
        {
            self.used = true;
            self.start(Action::Use);
        } else if page && self.status.is_empty() {
            self.start(Action::Inspect);
        }
        let mut offer = false;
        if let Some(job) = self.job.take() {
            if !job.is_finished() || (self.owner.is_some() && ctx.input(|i| i.pointer.any_down())) {
                self.job = Some(job);
            } else {
                let result = job.join().unwrap_or(Err(Problem::Interrupted));
                if self.stop.load(Ordering::Relaxed) {
                    self.start(Action::Remove);
                } else {
                    self.status = match result {
                        Ok(State::Ready(bytes)) => {
                            self.accept(bytes);
                            READY
                        }
                        Ok(State::Installed) => {
                            self.used = false;
                            if self.owner.is_some() {
                                ctx.request_repaint();
                            }
                            READY
                        }
                        Ok(state) => {
                            offer = self.owner.is_some() && matches!(state, State::Ask);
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
            prefs.set_button_enabled(GET, self.job.is_none() && self.status != READY);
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

#[test]
fn roto_model_releases_the_last_owner_and_ignores_a_late_load() {
    use bae_model::{AttrSpec, AuthorId, ModelError, Op, PrimPath, PrimType, Stage, Value};
    let mut stage = Stage::new();
    let author = AuthorId::new("user:test").unwrap();
    let path = PrimPath::new("/matte").unwrap();
    stage
        .transact::<_, ModelError>(&author, "Paint", |tx| {
            tx.apply(Op::CreatePrim {
                path: path.clone(),
                specifier: Default::default(),
                prim_type: Some(PrimType::EFFECT),
                index: None,
            })?;
            for (attr, value) in [
                ("match_name", Value::String("ADBE Samurai".into())),
                ("param:50011", Value::Int(1)),
                ("param:0000", Value::FloatList(vec![1.; 6])),
            ] {
                tx.apply(Op::SetAttr {
                    path: path.clone(),
                    attr: attr.into(),
                    spec: Some(AttrSpec::with_value(value)),
                })?;
            }
            Ok(())
        })
        .unwrap();
    let mut model = Model::default();
    model.update_owner(&stage, false);
    assert!(model.owner.is_none());
    model.update_owner(&stage, true);
    assert_eq!(model.owner, Some(path));
    model.accept(vec![1]);
    assert!(model.loaded.is_some());
    model.request(REMOVE);
    assert!(model.loaded.is_none());
    model.accept(vec![1]);
    assert!(model.loaded.is_some());
    stage.undo(&author).unwrap();
    model.update_owner(&stage, false);
    assert!(model.owner.is_none() && model.loaded.is_none() && !model.used);
    model.accept(vec![1]);
    assert!(model.loaded.is_none());
}
