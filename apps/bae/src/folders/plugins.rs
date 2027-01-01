//! Inventory is collected on the folder worker. The UI owns only a snapshot,
//! its filtered indices and the edits made since Preferences opened.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bae_aex::startup::{Failure, Startup};
use bae_platform::AppDirs;
use bae_plugin::{PluginHost, PluginSettings};
use bae_ui::{a11y::Accessible as _, dialog, theme::color, tr, widgets};
use egui::{Ui, vec2};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Ae(PathBuf),
    Script(PathBuf),
    Extension(String),
    Package(String),
}

#[derive(Debug)]
struct Row {
    key: Key,
    name: String,
    path: String,
    search: String,
    enabled: bool,
    issue: String,
    ae: Option<Failure>,
}

impl Row {
    fn new(key: Key, name: String, path: &Path, enabled: bool, extra: &str) -> Self {
        let path = path.display().to_string();
        let search = format!("{name}\n{path}\n{extra}").to_lowercase();
        Self {
            key,
            name,
            path,
            search,
            enabled,
            issue: String::new(),
            ae: None,
        }
    }

    fn kind(&self) -> &'static str {
        match self.key {
            Key::Ae(_) => tr("AE Plug-in"),
            Key::Script(_) => tr("Script"),
            Key::Extension(_) => tr("Extension"),
            Key::Package(_) => tr("BAE Plug-in"),
        }
    }
}

#[derive(Default)]
pub(super) struct Files {
    pub ae: BTreeMap<PathBuf, Vec<String>>,
    pub scripts: HashSet<PathBuf>,
}

#[derive(Debug, Default)]
pub(crate) struct Inventory(Vec<Row>);

impl Inventory {
    pub(super) fn read(
        dirs: &AppDirs,
        files: Files,
        startup: &Startup,
        unused: &mut Vec<bae_aex::catalog::Unused>,
    ) -> Self {
        let settings = PluginSettings::file(&dirs.config).load().value;
        let mut rows = Vec::new();
        let mut issues = HashMap::new();
        // Keep folder errors (for example an inaccessible drive) in the notes.
        unused.retain(|file| {
            if !files.ae.contains_key(&file.path) {
                return true;
            }
            if file.why != bae_aex::startup::DISABLED {
                issues
                    .entry(file.path.clone())
                    .or_insert_with(|| crate::plugin_failures::reason(&file.why));
            }
            false
        });
        for f in startup.choices(files.ae) {
            let path = &f.path;
            let name = file_name(path);
            let mut row = Row::new(
                Key::Ae(path.clone()),
                name,
                path,
                f.enabled,
                &f.effects().join("\n"),
            );
            if !f.why.is_empty() {
                row.issue = crate::plugin_failures::reason(&f.why);
            } else if let Some(issue) = issues.remove(path) {
                row.issue = issue;
            }
            row.ae = Some(f);
            rows.push(row);
        }
        for path in files.scripts {
            rows.push(Row::new(
                Key::Script(path.clone()),
                file_name(&path),
                &path,
                !settings.scripts.contains(&path),
                "",
            ));
        }
        let folders = crate::cep::folders(dirs);
        let found = crate::cep::discover(&folders, crate::cep::debug_mode());
        for bundle in found.bundles {
            for e in bundle
                .extensions
                .into_iter()
                .filter(|e| e.main_path.is_some())
            {
                let name = e.menu.unwrap_or_else(|| e.id.clone());
                rows.push(Row::new(
                    Key::Extension(e.id.clone()),
                    name,
                    &bundle.folder,
                    !settings.extensions.contains(&e.id),
                    &e.id,
                ));
            }
        }
        let report = PluginHost::scan(&bae_plugin::plugin_dirs(dirs));
        for candidate in PluginHost::select(&report.candidates) {
            let plugin = &candidate.manifest.plugin;
            let mut names = plugin.id.clone();
            for effect in &candidate.manifest.effects {
                names.push('\n');
                names.push_str(&effect.name);
            }
            rows.push(Row::new(
                Key::Package(plugin.id.clone()),
                plugin.name.clone(),
                &candidate.path,
                !settings.disabled.contains(&plugin.id),
                &names,
            ));
        }
        // Failures first so the link in the status bar leads straight to them.
        rows.sort_unstable_by(|a, b| {
            a.issue
                .is_empty()
                .cmp(&b.issue.is_empty())
                .then_with(|| a.search.cmp(&b.search))
        });
        Self(rows)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[derive(Default)]
struct Timing {
    source: Option<Arc<Startup>>,
    copied: usize,
    totals: HashMap<PathBuf, Duration>,
    descending: Option<bool>,
}

impl Timing {
    fn refresh(&mut self) -> bool {
        let Some(source) = &self.source else {
            return false;
        };
        let copied = source.copy_times(self.copied, &mut self.totals);
        std::mem::replace(&mut self.copied, copied) != copied
    }

    fn elapsed(&self, row: &Row) -> Option<Duration> {
        match &row.key {
            Key::Ae(path) => self.totals.get(path).copied(),
            _ => None,
        }
    }

    fn sort(&self, rows: &[Row], shown: &mut [usize]) {
        let Some(descending) = self.descending else {
            return;
        };
        // One lookup per match. Untimed files always follow timed ones.
        shown.sort_by_cached_key(|&i| {
            let time = self.elapsed(&rows[i]);
            let key = time.map(|t| if descending { Duration::MAX - t } else { t });
            (time.is_none(), key, &rows[i].search)
        });
    }

    fn header(&mut self, ui: &mut Ui, width: f32) -> bool {
        let title = tr("Startup Time");
        let arrow = match self.descending {
            None => "",
            Some(true) => " ↓",
            Some(false) => " ↑",
        };
        let clicked = cell(ui, width, &format!("{title}{arrow}"))
            .labeled(egui::WidgetType::Button, title)
            .on_hover_text(tr(
                "Sort by time in this startup log. A dash means no time was logged.",
            ))
            .clicked();
        if clicked {
            self.descending = Some(!self.descending.unwrap_or(false));
        }
        clicked
    }

    fn show(&self, ui: &mut Ui, width: f32, row: &Row) {
        if let Some(time) = self.elapsed(row) {
            let ms = time.as_secs_f64() * 1000.0;
            cell(ui, width, &format!("{ms:.2} ms"));
        } else {
            cell(ui, width, "—")
                .on_hover_text(tr("No time was logged for this plug-in at startup."));
        }
    }
}

#[derive(Default)]
struct Table {
    timing: Timing,
    rows: Vec<Row>,
    shown: Vec<usize>,
    query: String,
    edits: HashMap<Key, bool>,
    // Keep the metadata even if a folder is removed from this draft.
    ae_edits: HashMap<PathBuf, Failure>,
    reset_scroll: bool,
    loaded: bool,
}

impl Table {
    fn replace(&mut self, inventory: Inventory) {
        self.rows = inventory.0;
        self.loaded = true;
        self.filter();
    }

    fn filter(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.shown.clear();
        self.shown.extend(
            self.rows
                .iter()
                .enumerate()
                .filter(|(_, row)| query.is_empty() || row.search.contains(&query))
                .map(|(i, _)| i),
        );
        self.timing.sort(&self.rows, &mut self.shown);
        self.reset_scroll = true;
    }

    fn set(&mut self, i: usize, enabled: bool) {
        let row = &self.rows[i];
        if row.enabled == enabled {
            self.edits.remove(&row.key);
            if let Key::Ae(path) = &row.key {
                self.ae_edits.remove(path);
            }
        } else {
            self.edits.insert(row.key.clone(), enabled);
            if let Some(mut choice) = row.ae.clone() {
                choice.enabled = enabled;
                self.ae_edits.insert(choice.path.clone(), choice);
            }
        }
    }

    fn save(&mut self, resources: &bae_app::Resources) -> std::io::Result<()> {
        if self.edits.is_empty() {
            return Ok(());
        }
        let Some(dirs) = resources.get::<AppDirs>() else {
            return Ok(());
        };
        let ae: Vec<_> = self.ae_edits.drain().map(|(_, choice)| choice).collect();
        if !ae.is_empty() {
            let startup = resources
                .get::<Arc<Startup>>()
                .cloned()
                .unwrap_or_else(|| Arc::new(Startup::for_app(dirs)));
            startup.save(&ae)?;
        }
        if self.edits.len() > ae.len() {
            PluginSettings::update(&PluginSettings::file(&dirs.config), |settings| {
                for (key, &enabled) in &self.edits {
                    match key {
                        Key::Ae(_) => {}
                        Key::Package(id) => {
                            settings.set_enabled(id, enabled);
                        }
                        Key::Script(path) => switch(&mut settings.scripts, path, enabled),
                        Key::Extension(id) => switch(&mut settings.extensions, id, enabled),
                    }
                }
            })?;
            if let Some(market) = resources.get::<Arc<bae_ui_market::Service>>() {
                market.read_again();
            }
        }
        Ok(())
    }

    fn show(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(tr("Plug-in Startup"));
            if widgets::search_field(
                ui,
                &mut self.query,
                (ui.available_width() - 200.0).max(85.0),
            )
            .changed()
            {
                self.filter();
            }
            for (label, enabled) in [("Disable All", false), ("Enable All", true)] {
                if dialog::button(ui, tr(label), 88.0)
                    .on_hover_text(tr("Applies to the search results."))
                    .clicked()
                {
                    for i in 0..self.shown.len() {
                        self.set(self.shown[i], enabled);
                    }
                }
            }
        });
        ui.spacing_mut().item_spacing.y = 0.0;
        let widths = [
            62.0,
            (ui.available_width() - 265.0).max(130.0) * 0.53,
            94.0,
            106.0,
        ];
        let changed = self.timing.refresh();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (width, title) in widths.into_iter().zip(["Enabled", "Name", "Type"]) {
                cell(ui, width, tr(title));
            }
            let clicked = self.timing.header(ui, widths[3]);
            if clicked || changed {
                self.timing.sort(&self.rows, &mut self.shown);
                self.reset_scroll |= clicked;
            }
            cell(ui, ui.available_width(), tr("File Path"));
        });
        egui::Frame::new()
            .fill(color::FIELD)
            .corner_radius(4.0)
            .stroke(egui::Stroke::new(1.0, color::FIELD_BORDER))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("plugin_startup")
                    .min_scrolled_height(220.0)
                    .max_height(220.0)
                    .auto_shrink([false, false]);
                if std::mem::take(&mut self.reset_scroll) {
                    area = area.vertical_scroll_offset(0.0);
                }
                if self.shown.is_empty() {
                    ui.label(tr(if self.loaded {
                        "No matching plug-ins."
                    } else {
                        "Reading..."
                    }));
                }
                area.show_rows(ui, HEIGHT, self.shown.len(), |ui, range| {
                    for j in range {
                        let i = self.shown[j];
                        let row = &self.rows[i];
                        let was = self.edits.get(&row.key).copied().unwrap_or(row.enabled);
                        let mut enabled = was;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui(vec2(widths[0], HEIGHT), |ui| {
                                ui.set_min_width(widths[0]);
                                ui.add_space(16.0);
                                widgets::checkbox_named(ui, &mut enabled, "", &row.name, 0.0);
                            });
                            if cell(ui, widths[1], &row.name)
                                .on_hover_text(&row.name)
                                .clicked()
                            {
                                enabled = !enabled;
                            }
                            cell(ui, widths[2], row.kind());
                            self.timing.show(ui, widths[3], row);
                            let label = if row.issue.is_empty() {
                                &row.path
                            } else {
                                tr("Could not load")
                            };
                            let path = cell(ui, ui.available_width(), label);
                            path.on_hover_ui(|ui| {
                                ui.label(&row.path);
                                if !row.issue.is_empty() {
                                    ui.label(&row.issue);
                                }
                            });
                        });
                        if enabled != was {
                            self.set(i, enabled);
                        }
                    }
                });
            });
        ui.add_space(5.0);
        ui.label(
            egui::RichText::new(tr("Changes take effect the next time BAE starts."))
                .color(color::TEXT_DIM),
        );
    }
}

const HEIGHT: f32 = 22.0;

fn cell(ui: &mut Ui, width: f32, text: &str) -> egui::Response {
    ui.allocate_ui(vec2(width, HEIGHT), |ui| {
        ui.set_min_width(width);
        ui.add(
            egui::Label::new(text)
                .truncate()
                .sense(egui::Sense::click()),
        )
    })
    .inner
}

fn switch<T: Clone + Ord>(set: &mut std::collections::BTreeSet<T>, key: &T, enabled: bool) {
    if enabled {
        set.remove(key);
    } else {
        set.insert(key.clone());
    }
}

/// Shared only between the host and its inline drawing callback, both on the
/// UI thread. Workers deliver immutable inventories through the event loop.
#[derive(Clone, Default)]
pub(crate) struct Manager(Arc<Mutex<Table>>);

impl Manager {
    pub fn page(&self) -> bae_ui::settings::HostPage {
        let page = self.clone();
        Box::new(move |ui| {
            ui.scope(|ui| page.0.lock().unwrap().show(ui));
            None
        })
    }

    pub fn replace(&self, inventory: Inventory) {
        self.0.lock().unwrap().replace(inventory);
    }

    pub fn use_times(&self, source: Option<Arc<Startup>>) {
        self.0.lock().unwrap().timing.source = source;
    }

    pub fn close(&self, save: bool, resources: &bae_app::Resources) -> std::io::Result<()> {
        let mut table = std::mem::take(&mut *self.0.lock().unwrap());
        if save {
            table.save(resources)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts(n: usize) -> Inventory {
        Inventory(
            (0..n)
                .map(|i| {
                    let path = PathBuf::from(format!("Folder {i}/Script {i}.jsx"));
                    Row::new(Key::Script(path.clone()), file_name(&path), &path, true, "")
                })
                .collect(),
        )
    }

    #[test]
    fn startup_choices_filter_thousands_and_keep_edits_across_refresh() {
        let mut table = Table::default();
        table.replace(scripts(5000));
        table.query = "sCrIpT 4999".into();
        table.filter();
        assert_eq!(table.shown, [4999]);
        table.set(4999, false);
        table.query = "folder 2/".into();
        table.replace(scripts(5000));
        assert_eq!(table.shown, [2]);
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(dir.path());
        let file = PluginSettings::file(&dirs.config);
        let mut resources = bae_app::Resources::new();
        resources.insert(dirs);
        PluginSettings::enable(&file, "org.example.other", false).unwrap();
        table.save(&resources).unwrap();
        let saved = file.load().value;
        assert!(saved.disabled.contains("org.example.other"));
        assert_eq!(saved.scripts.len(), 1);
        assert!(
            saved
                .scripts
                .contains(Path::new("Folder 4999/Script 4999.jsx"))
        );
    }

    #[test]
    fn startup_times_sort_both_ways_with_unknown_last_and_keep_search() {
        use egui_kittest::{Harness, kittest::Queryable as _};
        let mut table = Table::default();
        for (dir, ms) in [
            ("First", Some(9)),
            ("Second", None),
            ("Third", Some(100)),
            ("Fourth", Some(9)),
        ] {
            let path = PathBuf::from(dir).join("Effect");
            if let Some(ms) = ms {
                table
                    .timing
                    .totals
                    .insert(path.clone(), Duration::from_millis(ms));
            }
            table.rows.push(Row::new(
                Key::Ae(path.clone()),
                "Effect".into(),
                &path,
                true,
                "",
            ));
        }
        table.filter();
        let mut h = Harness::builder()
            .with_size(vec2(570.0, 360.0))
            .build_ui_state(|ui, table: &mut Table| table.show(ui), table);
        h.run_steps(3);
        h.get_by_label("Startup Time").click();
        h.run_steps(3);
        assert_eq!(h.state().shown, [2, 0, 3, 1]);
        h.get_by_label("Startup Time").click();
        h.run_steps(3);
        assert_eq!(h.state().shown, [0, 3, 2, 1]);
        h.state_mut().query = "th".into();
        h.state_mut().filter();
        assert_eq!(h.state().shown, [3, 2]);
    }

    #[test]
    fn startup_choices_keep_ae_edits_after_the_folder_disappears() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(tmp.path());
        let startup = Arc::new(Startup::for_app(&dirs));
        let path = tmp.path().join("Effect.aex");
        let files = BTreeMap::from([(path.clone(), vec!["Example".into()])]);
        let mut row = Row::new(Key::Ae(path.clone()), file_name(&path), &path, true, "");
        row.ae = startup.choices(files).pop();
        let mut table = Table::default();
        table.rows.push(row);
        table.set(0, false);
        table.replace(Inventory::default());
        let mut resources = bae_app::Resources::new();
        resources.insert(dirs);
        resources.insert(startup.clone());
        table.save(&resources).unwrap();
        let saved = startup.choices(BTreeMap::new());
        assert_eq!(saved.len(), 1);
        assert!(!saved[0].enabled);
        assert_eq!(saved[0].effects(), ["Example"]);
    }

    #[test]
    fn startup_choices_only_draw_the_visible_rows() {
        use egui_kittest::Harness;
        let mut table = Table::default();
        table.replace(scripts(5000));
        let mut h = Harness::builder()
            .with_size(vec2(570.0, 360.0))
            .build_ui_state(|ui, table: &mut Table| table.show(ui), table);
        h.run_steps(3);
        let start = std::time::Instant::now();
        h.run_steps(30);
        println!("5000 plug-ins: {:?} per frame", start.elapsed() / 30);
        use egui_kittest::kittest::Queryable as _;
        assert!(
            h.query_all_by_label_contains("Script 4999.jsx")
                .next()
                .is_none()
        );
        assert!(h.query_by_label("Search").is_some());
        h.state_mut().query = "4999".into();
        h.state_mut().filter();
        h.run_steps(2);
        assert!(
            h.query_all_by_label_contains("Script 4999.jsx")
                .next()
                .is_some()
        );
    }
}
