//! Asks whether Microsoft's current software graphics card may be fetched, on a computer
//! without a graphics card whose Windows has an old one, and shows the download
//! (`crate::software_card`). It is used from the next start of BAE on.

use bae_ui::dialog::{self, Outcome};

use crate::i18n::tr;

/// The command that opens the window again: the notice after a "no" has it.
pub const FETCH: &str = "app.fetch_software_card";
/// What the shell does once it is there.
pub const RESTART: &str = "software_card.restart";

pub const TITLE: &str = "No Graphics Card";
pub const WHY: &str = "This computer has no graphics card, and the part of Windows that draws instead is too old. Some effects, lights and layer styles are not drawn, or make BAE stop. Download the new one from Microsoft?";
pub const WHERE: &str = "Free. It is kept in a folder of BAE's; Windows itself is not changed.";
pub const FAILED: &str = "That did not work. Check the internet connection and try again: a download goes on where it stopped.";
pub const DONE: &str = "It is there. BAE uses it after a restart.";
pub const TERMS: &str = "Microsoft's licence terms";
/// Its page at Microsoft's NuGet, for the version that is fetched.
const TERMS_AT: &str = "https://www.nuget.org/packages/Microsoft.Direct3D.WARP/1.0.23/License";
/// After a "no".
pub const LEFT: &str =
    "No graphics card: some effects may be missing or make BAE stop. Save often.";

#[cfg(all(windows, target_arch = "x86_64"))]
#[derive(Default)]
struct Fetching {
    progress: std::sync::Arc<bae_media::component::Progress>,
    /// Whether it is there now.
    done: std::sync::Arc<std::sync::OnceLock<bool>>,
}

/// What came of the window.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// Not now: asked no more, only told.
    No,
    /// It is there: BAE starts again, or later.
    Restart,
    Later,
}

#[derive(Default)]
pub struct SoftwareCard {
    #[cfg(all(windows, target_arch = "x86_64"))]
    fetching: Option<Fetching>,
    failed: bool,
    done: bool,
}

impl SoftwareCard {
    /// Draws the window; the choice once it closes.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Choice> {
        self.look();
        let id = egui::Id::new("bae.software-card");
        let busy = self.is_busy();
        let shown = dialog::window(ctx, id, tr(TITLE), |ui| {
            ui.set_max_width(440.0);
            if self.done {
                ui.label(tr(DONE));
                return dialog::buttons_labeled(ui, true, tr("Restart BAE"), tr("Not Now"));
            }
            ui.label(tr(WHY));
            ui.add_space(4.0);
            if self.failed {
                ui.strong(tr(FAILED));
            }
            self.progress(ui);
            ui.horizontal_wrapped(|ui| {
                ui.weak(tr(WHERE));
                ui.hyperlink_to(tr(TERMS), TERMS_AT);
            });
            let fetch = tr("Download ({size} MB)").replace("{size}", &megabytes());
            dialog::buttons_labeled(ui, !busy, &fetch, tr("Not Now"))
        });
        match shown {
            Some(Outcome::Ok) if self.done => Some(Choice::Restart),
            Some(Outcome::Ok) => {
                self.fetch(ctx);
                None
            }
            Some(Outcome::Cancel) => {
                self.stop();
                Some(if self.done { Choice::Later } else { Choice::No })
            }
            _ => None,
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn megabytes() -> String {
    format!("{:.0}", crate::software_card::DOWNLOAD as f64 / 1e6)
}
#[cfg(not(all(windows, target_arch = "x86_64")))]
fn megabytes() -> String {
    "16".to_owned()
}

#[cfg(all(windows, target_arch = "x86_64"))]
impl SoftwareCard {
    fn is_busy(&self) -> bool {
        self.fetching.is_some()
    }

    fn look(&mut self) {
        let Some(fetching) = &self.fetching else {
            return;
        };
        if let Some(&there) = fetching.done.get() {
            self.failed = !there && !fetching.progress.canceled();
            self.done = there;
            self.fetching = None;
        }
    }

    fn fetch(&mut self, ctx: &egui::Context) {
        let fetching = Fetching::default();
        let (progress, done) = (fetching.progress.clone(), fetching.done.clone());
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("bae-software-card".into())
            .spawn(move || {
                let result = crate::software_card::install(&progress);
                if let Err(error) = &result
                    && !progress.canceled()
                {
                    tracing::warn!("cannot fetch the software card: {error}");
                }
                let _ = done.set(result.is_ok());
                ctx.request_repaint();
            });
        self.failed = spawned.is_err();
        self.fetching = spawned.is_ok().then_some(fetching);
    }

    fn stop(&self) {
        if let Some(fetching) = &self.fetching {
            fetching.progress.cancel();
        }
    }

    fn progress(&self, ui: &mut egui::Ui) {
        let Some(fetching) = &self.fetching else {
            return;
        };
        let total = crate::software_card::DOWNLOAD as f64;
        let have = fetching.progress.have() as f64;
        ui.add(egui::ProgressBar::new((have / total) as f32));
        ui.label(
            tr("Downloading: {have} of {total} MB")
                .replace("{have}", &format!("{:.1}", have / 1e6))
                .replace("{total}", &format!("{:.1}", total / 1e6)),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
#[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)] // (Windows fetches.)
impl SoftwareCard {
    fn is_busy(&self) -> bool {
        false
    }
    fn look(&mut self) {}
    fn fetch(&mut self, _: &egui::Context) {}
    fn stop(&self) {}
    fn progress(&self, _: &mut egui::Ui) {}
}
