//! Open the chooser with discovery suspended. Continuing replays the original
//! open request after the single-instance lock has been released.

use crate::i18n::tr;
use bae_platform::{
    AppDirs, GlobalOptions,
    discovered::{
        self, Discoveries,
        incident::{Incident, PACKAGE},
    },
};
use bae_ui::dialog;
use std::{io, path::PathBuf, sync::Arc};

pub const START_IN_SAFE_MODE: &str = "crash_repair.start_in_safe_mode";
pub const CONTINUE: &str = "crash_repair.continue";
pub const MESSAGE: &str = "We detected a crash in your last session. Crashes can potentially be caused by plug-ins, scripts, extensions or faulty preferences.";
pub const SAFE: &str = "We recommend starting a Safe Mode session to diagnose the problem. During a Safe Mode session, scripts and extensions will not be loaded and third-party effects will be disabled.";
pub const CARD_MESSAGE: &str =
    "The graphics driver stopped in your last session, and BAE had to end.";
pub const MEMORY: &str = "BAE ran out of memory in your last session.";
pub const COPY_SAVED: &str = "A copy of your project was saved at: {path}.";
pub const BACKUP: &str = "Reset preferences? To restore them, quit BAE and replace the preferences file with this backup: {path}";
pub const SKIP_SHIFT: &str = "BAE_REPAIR_CONTINUE";

pub struct Pending {
    pub paths: Vec<PathBuf>,
    pub shift: bool,
}

pub fn prepare(app: &mut bae_app::App, dirs: &AppDirs, global: &mut GlobalOptions, shift: bool) {
    if global.safe_mode {
        return;
    }
    let crash = app.remove_resource::<crate::emergency::PreviousCrash>();
    let incident = Incident::begin(
        dirs,
        crate::session::ended_badly().is_some() || crash.is_some(),
    );
    let startup = crash.is_none() && incident.is_none();
    if startup && (!shift || std::env::var_os(SKIP_SHIFT).is_some()) {
        return;
    }
    let (copy, card, memory) = crash
        .map(|c| (c.copy, c.card, c.memory))
        .unwrap_or_default();
    app.insert_resource(CrashRepair {
        copy,
        card,
        memory,
        startup,
        incident: if card || memory { None } else { incident },
        ..Default::default()
    });
    app.insert_resource(Pending {
        paths: std::mem::take(&mut global.open),
        shift: startup,
    });
    global.safe_mode = true;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    StartInSafeMode,
    OpenCopy(PathBuf),
    Continue,
}

#[derive(Default)]
pub struct CrashRepair {
    pub copy: Option<PathBuf>,
    pub card: bool,
    pub memory: bool,
    pub startup: bool,
    pub incident: Option<Incident>,
    pub manage: bool,
    pub backup: Option<PathBuf>,
    pub error: bool,
}

fn disable(note: &Incident, dirs: &AppDirs, resources: &bae_app::Resources) -> bool {
    let product = &note.product;
    match product.kind {
        PACKAGE => bae_market::Store::new(dirs)
            .enable(&product.id, false)
            .is_ok(),
        discovered::NATIVE => product
            .files
            .first()
            .is_some_and(|path| bae_aex::startup::Startup::disable_file(dirs, path).is_ok()),
        discovered::PANEL | discovered::SCRIPT | discovered::CEP => {
            let Some(list) = resources.get::<Discoveries>() else {
                return false;
            };
            if list.get().excluded(&product.id) {
                return true;
            }
            list.publish(&[], vec![product.clone()]);
            list.set_removed(&[product.id.clone()].into(), true)
        }
        _ => false,
    }
}

fn reset(
    dirs: &AppDirs,
    backup: &std::path::Path,
    store: &bae_prefs::PrefsStore,
) -> io::Result<()> {
    let file = dirs.config_file(bae_prefs::FILE_NAME);
    if !file.try_exists()? {
        store.save()?;
    }
    let mut source = std::fs::File::open(&file)?;
    let mut dest = std::fs::File::create_new(backup)?;
    io::copy(&mut source, &mut dest)?;
    dest.sync_all()?;
    store.set(store.current().factory_defaults())
}

impl CrashRepair {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        resources: &bae_app::Resources,
        prefs: &bae_prefs::PrefsStore,
    ) -> Option<Choice> {
        let id = egui::Id::new("bae.crash-repair-options");
        let title = if self.startup {
            "Startup Repair Options"
        } else {
            "Crash Repair Options"
        };
        let dirs = resources.get::<AppDirs>();
        let shown = dialog::window(ctx, id, tr(title), |ui| {
            let width = (ctx.content_rect().width() - 60.).clamp(280., 640.);
            ui.set_width(width);
            if self.error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    tr("Could not save this change. Check the settings folder and try again."),
                );
            }
            if let Some(path) = &self.backup {
                ui.label(tr(BACKUP).replace("{path}", &path.display().to_string()));
                match dialog::buttons_labeled(ui, true, tr("Reset Preferences"), tr("Cancel")) {
                    dialog::Outcome::Ok => {
                        if dirs.is_some_and(|dirs| reset(dirs, path, prefs).is_ok()) {
                            return Some(Choice::Continue);
                        }
                        self.error = true;
                        self.backup = None;
                    }
                    dialog::Outcome::Cancel => self.backup = None,
                    dialog::Outcome::None => {}
                }
                return None;
            }
            if !self.startup {
                ui.label(tr(if self.card {
                    CARD_MESSAGE
                } else if self.memory {
                    MEMORY
                } else {
                    MESSAGE
                }));
            }
            ui.label(tr(SAFE));
            let mut choice = None;
            let repeated = self.incident.as_ref().is_some_and(|note| note.repeated);
            let mut disable_it = false;
            if let Some(note) = &self.incident {
                ui.horizontal_wrapped(|ui| {
                    let what = if note.helper {
                        "Plug-in process crashed: {name} ({step})"
                    } else {
                        "Running at the time of the crash: {name} ({step})"
                    };
                    ui.label(
                        tr(what)
                            .replace("{name}", &note.product.name)
                            .replace("{step}", tr(&note.step)),
                    );
                    disable_it =
                        dialog::pill(ui, tr("Disable and Continue"), repeated, true).clicked();
                });
            }
            if let Some(copy) = &self.copy {
                ui.label(tr(COPY_SAVED).replace("{path}", &copy.display().to_string()));
            }
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                let mut button = |label, default| {
                    dialog::pill_width(ui, tr(label), default, true, 72.).clicked()
                };
                if button("Start in Safe Mode", false) {
                    choice = Some(Choice::StartInSafeMode);
                }
                if button("Reset Preferences", false)
                    && let Some(dirs) = dirs
                {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis();
                    self.backup =
                        Some(dirs.config_file(&format!("{}.{ts}.bak", bae_prefs::FILE_NAME)));
                }
                if button("Manage Plugins", false) {
                    if let Some(market) = resources.get::<Arc<bae_ui_market::Service>>() {
                        market.state().show_installed = true;
                    }
                    self.manage = true;
                }
                if let Some(copy) = &self.copy
                    && button("Open Project", false)
                {
                    choice = Some(Choice::OpenCopy(copy.clone()));
                }
                if button("Continue", !repeated) {
                    choice = Some(Choice::Continue);
                }
            });
            if choice.is_none() && !self.manage && self.backup.is_none() {
                match dialog::keys(ctx, true) {
                    dialog::Outcome::Ok if repeated => disable_it = true,
                    dialog::Outcome::Ok | dialog::Outcome::Cancel => {
                        choice = Some(Choice::Continue)
                    }
                    dialog::Outcome::None => {}
                }
            }
            if disable_it && let Some(note) = &self.incident {
                if dirs.is_some_and(|dirs| disable(note, dirs, resources)) {
                    return Some(Choice::Continue);
                }
                self.error = true;
            }
            choice
        });
        match shown {
            Some(choice) => choice,
            None if dialog::closed_by_title_bar(ctx, id) => Some(Choice::Continue),
            None => None,
        }
    }
}

#[test]
fn startup_repair_backs_up_preferences_before_reset_and_never_overwrites_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path().join("home"));
    dirs.create_all().unwrap();
    let config = dirs.config_file(bae_prefs::FILE_NAME);
    let backup = dirs.config_file("before.bak");
    let (store, _) = bae_prefs::PrefsStore::open(&config);
    let mut prefs = (*store.current()).clone();
    prefs.set(bae_prefs::keys::LANGUAGE, "zh");
    store.set(prefs).unwrap();
    store.save().unwrap();
    let before = std::fs::read(&config).unwrap();
    std::fs::write(&backup, b"keep").unwrap();
    assert!(reset(&dirs, &backup, &store).is_err());
    assert_eq!(std::fs::read(&config).unwrap(), before);
    assert_eq!(std::fs::read(&backup).unwrap(), b"keep");
    let fresh = dirs.config_file("fresh.bak");
    reset(&dirs, &fresh, &store).unwrap();
    assert_eq!(std::fs::read(&fresh).unwrap(), before);
    assert_eq!(
        store.current().as_ref(),
        &store.current().factory_defaults()
    );
}
