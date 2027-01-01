//! Preferences ▸ Plug-in & Script Folders: where BAE looks for plug-ins and scripts and how many
//! are in each folder, the folders the user adds, the plug-ins found that are not used and why,
//! and searching again while BAE runs.

pub(crate) mod plugins;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bae_aex::catalog::Unused;
use bae_aex::{ExcludedFolders, Whose};
use bae_platform::AppDirs;
use bae_prefs::{Preferences, keys};
use bae_ui::settings::{Note, TableRow};
use bae_ui_motion::scripts::{ScriptMenus, script_files};

use crate::i18n::tr;

/// The page, and its table and buttons (`bae_prefs::pages`).
pub const PAGE: &str = "folders";
pub const TABLE: &str = "BAE looks for plug-ins and scripts in these folders, the first first:";
/// The title of the plug-ins that are not used.
pub const UNUSED: &str = "Found, but not used:";
pub const ADD: &str = "folders.add";
pub const REMOVE: &str = "folders.remove";
pub const OPEN: &str = "folders.open";
pub const AGAIN: &str = "folders.again";
/// Buttons for the row chosen.
pub const ROW_BUTTONS: &[&str] = &[REMOVE, OPEN];
/// The page is shown: the list is asked for.
pub const LIST: &str = "folders.list";

/// A folder BAE looks in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    pub kind: Kind,
    /// How many are in it; `None`: it is not there.
    pub found: Option<usize>,
    pub whose: Whose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scripts,
    Plugins,
    Extensions,
}

/// The folders added in `prefs`.
pub fn added(prefs: &Preferences) -> Vec<PathBuf> {
    let lines = prefs.str(keys::ADDED_FOLDERS).lines().map(str::trim);
    lines.filter(|l| !l.is_empty()).map(PathBuf::from).collect()
}

fn setting(folders: &[PathBuf]) -> String {
    let lines: Vec<_> = folders.iter().map(|f| f.to_string_lossy()).collect();
    lines.join("\n")
}

/// The setting with `folder` too.
pub fn with(prefs: &Preferences, folder: &Path) -> String {
    let mut folders = added(prefs);
    if !folders.iter().any(|f| f == folder) {
        folders.push(folder.to_owned());
    }
    setting(&folders)
}

/// The setting without the folder that `path`, a row's, is of (of an After Effects the list
/// has the folders in it).
pub fn without(prefs: &Preferences, path: &Path) -> String {
    let mut folders = added(prefs);
    // (The nearest: one may be in another.)
    let of = |f: &&PathBuf| path.starts_with(f);
    let of = folders
        .iter()
        .filter(of)
        .max_by_key(|f| f.components().count());
    if let Some(of) = of.cloned() {
        folders.retain(|f| *f != of);
    }
    setting(&folders)
}

/// List and inventory share one directory walk, off the UI thread.
fn list(
    dirs: &AppDirs,
    added: &[PathBuf],
    excluded: &ExcludedFolders,
    files: &mut plugins::Files,
) -> Vec<Folder> {
    let mut all = Vec::new();
    for (kind, mut paths) in [
        (Kind::Plugins, bae_aex::plugin_folders(dirs, added)),
        (Kind::Scripts, bae_aex::script_folders(dirs, added)),
    ] {
        excluded.filter(&mut paths);
        for (whose, path) in paths {
            let found = path.is_dir().then(|| {
                if kind == Kind::Scripts {
                    let paths = script_files(&path);
                    let count = paths.len();
                    files.scripts.extend(paths);
                    count
                } else {
                    let paths = bae_aex::plugin_files(&path);
                    let mut count = paths.len();
                    for path in paths {
                        if !bae_aex::is_adobes(&path) {
                            files.ae.entry(path).or_default();
                        }
                    }
                    if whose == Whose::Bae {
                        count += bae_plugin::PluginHost::discover(&path).len();
                    }
                    count
                }
            });
            all.push(Folder {
                kind,
                whose,
                path,
                found,
            });
        }
    }
    // A folder of the user's is looked through for both: one line, for what is in it.
    let both = all.clone();
    all.retain(|f| {
        let more = |o: &&Folder| o.path == f.path && o.kind != f.kind;
        let other = both.iter().find(more).map(|o| o.found);
        let empty = f.found.is_none_or(|n| n == 0);
        let needless = other.is_some_and(|o| f.kind == Kind::Scripts || o.is_some_and(|n| n > 0));
        !(f.whose == Whose::Added && empty && needless)
    });
    // One that does not answer was passed over: it is there to be removed.
    for folder in added {
        if !all.iter().any(|f| f.path.starts_with(folder)) {
            all.push(Folder {
                path: folder.clone(),
                kind: Kind::Plugins,
                found: None,
                whose: Whose::Added,
            });
        }
    }
    let roots = excluded.extensions(crate::cep::folders(dirs));
    let found = crate::cep::discover(&roots, crate::cep::debug_mode());
    for path in roots.into_iter().filter(|p| p.is_dir()) {
        let count = found
            .bundles
            .iter()
            .filter(|b| b.folder.parent() == Some(path.as_path()))
            .flat_map(|b| &b.extensions)
            .filter(|e| e.main_path.is_some())
            .count();
        all.push(Folder {
            path,
            kind: Kind::Extensions,
            whose: Whose::AfterEffects,
            found: Some(count),
        });
    }
    files.extensions = found.bundles;
    all
}

/// Takes the folders `added` in the preferences when BAE starts. The scripts in them come into
/// the menus once they are read, on a thread of its own: a folder may be on a server that is
/// away.
pub fn begin(
    menus: Option<ScriptMenus>,
    dirs: AppDirs,
    added: Vec<PathBuf>,
    version: &str,
) -> Option<std::thread::JoinHandle<()>> {
    let changed = bae_aex::prefer_ae(version);
    if !changed && added.is_empty() {
        return None;
    }
    bae_aex::set_added_folders(added.clone());
    search_later(menus?, move || bae_aex::script_folders(&dirs, &added))
}

/// The scripts in what `folders` finds, in the menus once they are read.
pub fn search_later(
    menus: ScriptMenus,
    folders: impl FnOnce() -> Vec<(Whose, PathBuf)> + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    let thread = std::thread::Builder::new().name("bae-added-scripts".into());
    match thread.spawn(move || _ = menus.search(folders)) {
        Ok(thread) => Some(thread),
        Err(e) => {
            tracing::warn!("the scripts of the folders added are not read: {e}");
            None
        }
    }
}

/// `folders` as the table shows them.
pub fn rows(folders: &[Folder]) -> Vec<TableRow> {
    let row = |f: &Folder| TableRow {
        cells: vec![
            f.path.display().to_string(),
            tr(match f.kind {
                Kind::Scripts => "Scripts",
                Kind::Plugins => "Plug-ins",
                Kind::Extensions => "Extensions",
            })
            .to_owned(),
            f.found.map_or_else(|| "—".to_owned(), |n| n.to_string()),
            match f.whose {
                Whose::Bae => "BAE".to_owned(),
                Whose::AfterEffects => "After Effects".to_owned(),
                Whose::Added => tr("Added by You").to_owned(),
                Whose::Environment => bae_aex::PLUGIN_PATH_ENV.to_owned(),
            },
        ],
        buttons: match f.whose {
            Whose::Added => ROW_BUTTONS,
            Whose::AfterEffects if f.found.is_none() => &[REMOVE],
            Whose::AfterEffects => ROW_BUTTONS,
            // (BAE's own are made when they are opened.)
            Whose::Bae => &[OPEN],
            _ if f.found.is_some() => &[OPEN],
            _ => &[],
        },
    };
    folders.iter().map(row).collect()
}

/// The plug-ins that are not used as the page shows them, each file once.
pub fn notes(unused: &[Unused]) -> Vec<Note> {
    let mut notes: Vec<Note> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for unused in unused {
        let path = unused.path.display().to_string();
        if seen.insert(&unused.path) {
            notes.push(Note {
                name: unused.name(),
                text: if unused.why == bae_aex::startup::DISABLED {
                    tr("You disabled it.").into()
                } else {
                    crate::plugin_failures::reason(&unused.why)
                },
                path,
            });
        }
    }
    notes.sort_by_key(|n| n.name.to_lowercase());
    notes
}

/// What a worker says.
#[derive(Debug)]
pub enum Told {
    Superseded,
    List(Vec<Folder>, Vec<Unused>, plugins::Inventory),
    /// A search is over: a notice.
    Searched(String),
}

/// Lists the folders and searches them again, on threads of its own.
#[derive(Clone)]
pub struct Searcher {
    dirs: AppDirs,
    /// Not in Safe Mode, which has no plug-ins.
    plug_ins: Option<bae_aex::Again>,
    scripts: Option<ScriptMenus>,
    startup: Option<Arc<bae_aex::startup::Startup>>,
    generation: Arc<std::sync::atomic::AtomicUsize>,
    tell: Arc<dyn Fn(Told) + Send + Sync>,
}

impl Searcher {
    pub fn new(app: &bae_app::App, tell: impl Fn(Told) + Send + Sync + 'static) -> Option<Self> {
        Some(Self {
            dirs: app.resource::<AppDirs>()?.clone(),
            plug_ins: app.resource::<bae_aex::Again>().cloned(),
            scripts: app.resource::<ScriptMenus>().cloned(),
            startup: app.resource::<Arc<bae_aex::startup::Startup>>().cloned(),
            generation: Arc::default(),
            tell: Arc::new(tell),
        })
    }

    fn run(&self, name: &str, work: impl FnOnce(&Self) -> Told + Send + 'static) {
        let me = self.clone();
        let thread = std::thread::Builder::new().name(name.into());
        let started = thread.spawn(move || {
            let told = work(&me);
            (me.tell)(told);
        });
        if let Err(e) = started {
            tracing::warn!("the plug-in and script folders are not read: {e}");
        }
    }

    /// Tells the folders there are with those `added`.
    pub fn list(&self, added: Vec<PathBuf>, draft: Option<ExcludedFolders>) {
        use std::sync::atomic::Ordering;
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.run("bae-folders", move |me| {
            let mut files = plugins::Files::default();
            let mut settings = bae_plugin::PluginSettings::file(&me.dirs.config)
                .load()
                .value;
            let excluded = draft.unwrap_or_else(|| {
                ExcludedFolders(Arc::new(std::mem::take(&mut settings.excluded_folders)))
            });
            let folders = list(&me.dirs, &added, &excluded, &mut files);
            if let Some(again) = &me.plug_ins {
                for (path, names) in again.effect_files() {
                    if let Some(current) = files.ae.get_mut(&path) {
                        *current = names;
                    }
                }
            }
            let mut unused = bae_aex::unused(me.plug_ins.as_ref());
            if !excluded.0.is_empty() {
                unused.retain(|file| {
                    files.ae.contains_key(&file.path)
                        || !excluded.0.iter().any(|root| file.path.starts_with(root))
                });
            }
            let startup = me
                .startup
                .clone()
                .unwrap_or_else(|| Arc::new(bae_aex::startup::Startup::for_app(&me.dirs)));
            let inventory = plugins::Inventory::read(
                &me.dirs,
                files,
                &startup,
                &mut unused,
                &settings,
                excluded,
            );
            if generation != me.generation.load(Ordering::Relaxed) {
                return Told::Superseded;
            }
            Told::List(folders, unused, inventory)
        });
    }

    /// Looks for plug-ins and scripts again, from now on also in those `added`.
    pub fn search(&self, added: Vec<PathBuf>) {
        bae_aex::set_added_folders(added.clone());
        self.run("bae-search-again", move |me| {
            let folders = || bae_aex::script_folders(&me.dirs, &added);
            let scripts = me.scripts.as_ref().map_or(0, |menus| menus.search(folders));
            let plug_ins = me.plug_ins.as_ref().map(|p| p.search()).unwrap_or_default();
            tracing::info!("searched the folders again: {plug_ins:?}, {scripts} scripts");
            let text = tr("Effects: {found} new, {gone} gone. Scripts in the menus: {scripts}.");
            let text = text.replace("{found}", &plug_ins.found.to_string());
            let text = text.replace("{gone}", &plug_ins.gone.to_string());
            Told::Searched(text.replace("{scripts}", &scripts.to_string()))
        });
    }

    /// Opens the folder of a row: one of BAE's own is made first.
    pub fn open(&self, path: &Path) {
        let own = [
            bae_platform::OwnFolder::PlugIns,
            bae_platform::OwnFolder::Scripts,
        ];
        let mut own = own.into_iter().flat_map(|what| self.dirs.own_folders(what));
        if own.any(|f| f == path)
            && let Err(e) = std::fs::create_dir_all(path)
        {
            tracing::warn!("{}: {e}", path.display());
        }
        bae_platform::reveal(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_added_and_removed() {
        let mut prefs = Preferences::default();
        assert!(added(&prefs).is_empty());
        // (One that is there already changes nothing.)
        for (folder, new) in [("/a/one", true), ("/b/ae", true), ("/a/one", false)] {
            let text = with(&prefs, Path::new(folder));
            assert_eq!(prefs.set(keys::ADDED_FOLDERS, text), new, "{folder}");
        }
        assert_eq!(added(&prefs), [Path::new("/a/one"), Path::new("/b/ae")]);
        // The line of an After Effects is that of a folder in it.
        let text = without(&prefs, Path::new("/b/ae/Plug-ins"));
        assert_eq!(text, "/a/one");
        // One in another: only its own line goes.
        for folder in ["/a/one/deeper", "/a"] {
            let text = with(&prefs, Path::new(folder));
            prefs.set(keys::ADDED_FOLDERS, text);
        }
        let text = without(&prefs, Path::new("/a/one/deeper"));
        assert_eq!(text, "/a/one\n/b/ae\n/a");
        assert_eq!(
            without(&prefs, Path::new("/elsewhere")),
            prefs.str(keys::ADDED_FOLDERS)
        );
    }

    /// BAE's own folders are listed before they are there; one the user added is one line, for
    /// what is in it; a copied After Effects is known by its program.
    #[test]
    fn the_list_says_what_is_in_each_folder() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(root.path().join("home"));
        let make = |path: &str, folder: bool| {
            let path = root.path().join(path);
            let parent = if folder {
                &path
            } else {
                path.parent().unwrap()
            };
            std::fs::create_dir_all(parent).unwrap();
            if !folder {
                std::fs::write(&path, "1").unwrap();
            }
            path
        };
        make("scripts/a.jsx", false);
        make("scripts/ScriptUI Panels/p.jsx", false);
        make("empty", true);
        let (inner, program) = match cfg!(windows) {
            true => ("ae/Support Files", "ae/Support Files/AfterFX.exe"),
            false => ("ae", "ae/Adobe After Effects 2026.app"),
        };
        make(program, false);
        make(&format!("{inner}/Scripts/b.jsx"), false);
        make(&format!("{inner}/Plug-ins"), true);
        let mine = ["scripts", "empty", "ae"].map(|f| root.path().join(f));
        let all = list(
            &dirs,
            &mine,
            &ExcludedFolders::default(),
            &mut plugins::Files::default(),
        );
        let own: Vec<_> = all.iter().filter(|f| f.whose == Whose::Bae).collect();
        assert!(
            own.iter()
                .any(|f| f.path == dirs.user_plugins && f.found.is_none())
        );
        let of: Vec<_> = (all.iter().filter(|f| f.whose == Whose::Added))
            .map(|f| (f.path.clone(), f.kind == Kind::Scripts, f.found))
            .collect();
        let inner = root.path().join(inner);
        assert_eq!(
            of,
            [
                (mine[1].clone(), false, Some(0)),
                (inner.join("Plug-ins"), false, Some(0)),
                (mine[0].clone(), true, Some(2)),
                (inner.join("Scripts"), true, Some(1)),
            ]
        );
        let rows = rows(&all);
        let buttons = |path: &Path| {
            let path = path.display().to_string();
            rows.iter().find(|r| r.cells[0] == path).unwrap().buttons
        };
        assert_eq!(buttons(&mine[1]), ROW_BUTTONS);
        assert_eq!(buttons(&dirs.user_plugins), [OPEN]);
    }
}
