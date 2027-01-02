//! A workspace may reopen only the installed files the user already approved.
//! Never hash a package on the window thread or trust a digest from a layout.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use bae_app::Resources;
use serde_json::Value;

use crate::tr;

pub type Approval = Result<String, &'static str>;

/// Supplied by the market. Called once per open, on a worker thread.
pub trait PanelChecks: Send + Sync {
    fn verify(&self, path: Option<&Path>, saved_id: &str) -> Approval;
}

pub const MISSING: &str = "This plug-in is no longer installed.";
pub const DISABLED: &str = "This plug-in is disabled.";
pub const WITHDRAWN: &str = "This plug-in was withdrawn.";
pub const UNVERIFIED: &str = "Reinstall this plug-in to verify its files.";

#[derive(Default)]
pub struct Reopen {
    saved: Option<String>,
    check: Option<Arc<OnceLock<Approval>>>,
    open: bool,
}

impl Reopen {
    pub fn new(state: Option<&Value>) -> Self {
        Self {
            saved: state
                .and_then(|v| v["market_panel"].as_str())
                .map(str::to_owned),
            ..Self::default()
        }
    }

    pub fn save(&self) -> Option<Value> {
        self.saved
            .as_ref()
            .map(|id| serde_json::json!({"market_panel": id}))
    }

    pub fn reset(&mut self) {
        self.open = false;
        self.check = None;
    }

    pub fn ready(
        &mut self,
        ui: &mut egui::Ui,
        resources: &Resources,
        path: Option<&Path>,
        button: &str,
    ) -> bool {
        if self.open {
            return true;
        }
        let ctx = ui.ctx();
        if ctx.cumulative_frame_nr() == 0 {
            ctx.request_repaint();
            return false;
        }
        let result = self.check.get_or_insert_with(|| {
            let cell = Arc::new(OnceLock::new());
            let saved = self.saved.clone().unwrap_or_default();
            let check = resources.get::<Arc<dyn PanelChecks>>().cloned();
            let file = path.map(Path::to_owned);
            let result = cell.clone();
            let ctx = ctx.clone();
            let task = std::thread::Builder::new().name("bae-panel-check".into());
            if task
                .spawn(move || {
                    let status = check
                        .ok_or(DISABLED)
                        .and_then(|service| service.verify(file.as_deref(), &saved));
                    let _ = result.set(status);
                    ctx.request_repaint();
                })
                .is_err()
            {
                let _ = cell.set(Err(UNVERIFIED));
            }
            cell
        });
        let Some(status) = result.get() else {
            ui.spinner();
            return false;
        };
        let id = match status {
            Ok(id) if path.is_some() => id,
            other => {
                let reason = other.as_ref().err().copied().unwrap_or(MISSING);
                ui.label(tr(reason));
                ui.add_enabled(false, egui::Button::new(tr(button)));
                return false;
            }
        };
        self.saved = Some(id.clone());
        self.open = true;
        self.check = None;
        true
    }
}

mod startup;
pub use startup::Startup;
