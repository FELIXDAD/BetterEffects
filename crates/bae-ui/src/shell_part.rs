//! What a workspace's library has to do with the program as a whole, whichever workspace is in
//! front: settings of sound, the screen's colors, installed fonts, files dropped on the window.
//! What goes by the workspace in front (selection, playing, menus) is [`crate::Craft`]'s.
//!
//! A module registers its part in `bae_app::Registry<dyn ShellPart>`; the shell calls all of
//! them, on the UI thread. Every method does nothing unless said otherwise.

use std::any::Any;
use std::path::{Path, PathBuf};

use bae_app::{App, Resources};
use bae_model::Stage;

use crate::{Invocation, Opened};

/// The extended (HDR) range a window's picture is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtendedDisplay {
    /// Linear Rec.709 primaries (EDR on macOS, scRGB on Windows).
    LinearSrgb,
    /// Display P3 primaries with the sRGB curve, extended range (macOS).
    DisplayP3,
}

/// What a command does to the Home screen, over which only some work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverHome {
    /// It does not work there.
    #[default]
    No,
    Works,
    /// It opens, starts or imports a project: Home goes away.
    OpensProject,
}

/// Where sound goes now, for Preferences ▸ Audio Hardware.
#[derive(Clone, Debug, Default)]
pub struct AudioOutput {
    /// What is said of the device in use.
    pub info: String,
    pub buffer_ms: Option<f64>,
    pub default_name: String,
    pub outputs: Vec<String>,
    /// Another device is being opened: ask again soon.
    pub pending: bool,
}

/// A small project that shows what the workspace can do, for pictures of it.
#[derive(Clone, Debug)]
pub struct Demo {
    /// The commands that make it.
    pub steps: Vec<Invocation>,
}

pub trait ShellPart: Send + Sync + 'static {
    /// The program starts, its preferences are there (`bae_prefs::PrefsStore`).
    fn started(&self, app: &App) {
        let _ = app;
    }

    /// It has a window the user works in, not one of a test: the system's clipboard and dialogs
    /// are theirs. What the shell offers for that is among the app's resources.
    fn in_window(&self, app: &mut App) {
        let _ = app;
    }

    /// The window's picture is in this range now; `None`: 8 bits a channel.
    fn screen(&self, space: Option<ExtendedDisplay>) {
        let _ = space;
    }

    /// Fonts were installed or removed.
    fn fonts_changed(&self) {}

    /// Another project is open. `place`: its file. (Before [`crate::Craft::project_opened`].)
    fn project_opened(&self, app: &App, project: &Opened<'_>, place: Option<&Path>) {
        let _ = (app, project, place);
    }

    /// The project that was just opened is an After Effects one: `report`, an
    /// `bae_interop_ae::ImportReport`, says what of it was not read. `true`: it is seen to that
    /// the user hears of it.
    fn read_from_ae(&self, app: &App, report: &dyn Any) -> bool {
        let _ = (app, report);
        false
    }

    /// Where sound goes. `look`: look for devices again (the page was just opened).
    fn audio_output(&self, look: bool) -> Option<AudioOutput> {
        let _ = look;
        None
    }

    /// Whether `file`, dropped where no panel takes it, is opened (it is no footage).
    fn opens_on_drop(&self, file: &Path) -> bool {
        let _ = file;
        false
    }

    /// The command that imports `files` (dropped on the program's icon).
    fn import(&self, files: &[PathBuf]) -> Option<Invocation> {
        let _ = files;
        None
    }

    fn over_home(&self, command: &str) -> OverHome {
        let _ = command;
        OverHome::No
    }

    /// Whether nothing is said when nobody takes the command `command` (the arrow keys).
    fn is_quiet(&self, command: &str) -> bool {
        let _ = command;
        false
    }

    /// The letter that opens the menu titled `title` with Alt (Windows).
    fn mnemonic(&self, title: &str) -> Option<char> {
        let _ = title;
        None
    }

    fn demo(&self) -> Option<Demo> {
        None
    }

    /// Opens what [`ShellPart::demo`] made.
    fn show_demo(&self, resources: &Resources, stage: &Stage) {
        let _ = (resources, stage);
    }

    /// A command only pictures without a window use: what is selected in them, at which time.
    fn pose(&self, resources: &Resources, stage: &Stage, command: &Invocation) -> bool {
        let _ = (resources, stage, command);
        false
    }
}

/// The parts of a program.
pub type ShellParts = bae_app::Registry<dyn ShellPart>;

/// Every part `app` has.
pub fn parts(app: &App) -> Vec<std::sync::Arc<dyn ShellPart>> {
    app.get_registry::<dyn ShellPart>()
        .map(|all| all.snapshot().iter().map(|e| e.item().clone()).collect())
        .unwrap_or_default()
}
