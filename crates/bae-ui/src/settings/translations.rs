//! Only Chinese currently has a plug-in dictionary. Keep AE's page ids and
//! keyboard shortcuts independent of this extra page.
use super::{PAGES, Preferences, Ui, dialog, schema, tr, vec2, widgets};
use bae_prefs::EffectTranslations;

pub(super) static PAGE: schema::Page = schema::Page {
    id: "plugin_translations",
    title: "Plugin Translation",
    items: &[],
};

pub(super) fn pages() -> impl Iterator<Item = (usize, &'static schema::Page)> {
    let zh = crate::i18n::lang() == crate::Lang::Zh;
    PAGES.iter().enumerate().flat_map(move |(i, page)| {
        std::iter::once((i, page))
            .chain((zh && page.id == "appearance").then_some((PAGES.len(), &PAGE)))
    })
}

const COLUMNS: [&str; 4] = [
    "Effect Name",
    "Parameter Name",
    "Pop-up Options",
    "Buttons and Labels",
];

fn choice(
    ui: &mut Ui,
    states: impl Iterator<Item = bool>,
    label: &str,
    name: &str,
) -> Option<bool> {
    let (mut all, any) = states.fold((true, false), |(all, any), v| (all && v, any || v));
    let mixed = any && !all;
    widgets::checkbox_group(ui, &mut all, mixed, label, name, 6.)
        .on_hover_text(name)
        .changed()
        .then_some(all)
}

pub(super) fn show(ui: &mut Ui, draft: &mut Preferences, installed: &[(String, String)]) {
    let mut prefs = draft.effect_translations();
    let vendors = || {
        std::iter::once(("cc", "CC")).chain(
            installed
                .iter()
                .map(|(id, name)| (id.as_str(), name.as_str())),
        )
    };
    let mut changed = false;
    dialog::line(ui, 30., |ui| {
        changed |=
            widgets::checkbox(ui, &mut prefs.enabled, tr("Enable Plug-in Translation")).changed();
        dialog::at_x(ui, 226.);
        for (i, label) in ["All Original", "Parameters Only", "All Chinese"]
            .iter()
            .enumerate()
        {
            let preset = |id: &str| match i {
                0 => [false; 4],
                1 => EffectTranslations::defaults(id),
                _ => [true; 4],
            };
            // With CC alone, Parameters Only matches All Original. Highlight just the latter.
            let current = (i != 1 || !installed.is_empty())
                && vendors().all(|(id, _)| prefs.row(id) == preset(id));
            if dialog::pill(ui, tr(label), current, prefs.enabled).clicked() {
                for (id, _) in vendors() {
                    prefs.vendors.insert(id.into(), preset(id));
                }
                changed = true;
            }
            ui.add_space(8.);
        }
    });
    let centers = [242., 331., 424., 531.];
    ui.add_enabled_ui(prefs.enabled, |ui| {
        dialog::line(ui, 32., |ui| {
            ui.add_space(10.);
            ui.label(tr("Vendor"));
            for (i, label) in COLUMNS.iter().enumerate() {
                let text = tr(label);
                dialog::at_x(ui, centers[i] - widgets::checkbox_width(ui, text) / 2.);
                if let Some(on) = choice(ui, vendors().map(|(id, _)| prefs.row(id)[i]), text, text)
                {
                    for (id, _) in vendors() {
                        prefs
                            .vendors
                            .entry(id.into())
                            .or_insert_with(|| EffectTranslations::defaults(id))[i] = on;
                    }
                    changed = true;
                }
            }
        });
        ui.separator();
        for (id, name) in vendors() {
            let mut row = prefs.row(id);
            dialog::line(ui, 28., |ui| {
                ui.add_space(10.);
                let mut vendor = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(188., 28.))),
                );
                vendor.set_clip_rect(vendor.max_rect().intersect(ui.clip_rect()));
                if let Some(on) = choice(&mut vendor, row.into_iter(), name, name) {
                    row.fill(on);
                }
                for (i, label) in COLUMNS.iter().enumerate() {
                    dialog::at_x(ui, centers[i] - 6.);
                    let title = crate::a11y::context(&[name, tr(label)]);
                    if let Some(on) = choice(ui, std::iter::once(row[i]), "", &title) {
                        row[i] = on;
                    }
                }
            });
            if row != prefs.row(id) {
                prefs.vendors.insert(id.to_owned(), row);
                changed = true;
            }
        }
    });
    if changed {
        draft.set_effect_translations(&prefs);
    }
}
