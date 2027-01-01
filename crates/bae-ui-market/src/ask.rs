//! The question before a plug-in with code is installed.

use std::sync::Arc;

use bae_ui::dialog::{self, Outcome};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::color;
use bae_ui::tr;
use egui::{Color32, RichText, Sense, vec2};

use crate::service::Service;

const WIDTH: f32 = 440.0;
const WARNING: Color32 = Color32::from_rgb(0xf2, 0x8c, 0x1a);

pub(crate) fn ui(ctx: &egui::Context, service: &Arc<Service>) {
    let (name, id, version, grants, whose, draws, native, ae_plugin) = {
        let state = service.state();
        let Some(asked) = state.asked.front() else {
            return;
        };
        let plugin = &asked.staged.manifest().plugin;
        let theirs = asked.staged.package.locale.get(&["plugin", "name"]);
        (
            theirs.unwrap_or(&plugin.name).to_owned(),
            plugin.id.clone(),
            plugin.version.to_string(),
            asked.ask.grants.clone(),
            asked.staged.repository().map(ToString::to_string),
            !asked.staged.manifest().effects.is_empty(),
            asked.ask.level == bae_market::Level::Native,
            !asked.staged.manifest().ae_plugins.is_empty(),
        )
    };
    let window = egui::Id::new("market ask");
    let title = tr(if ae_plugin {
        "AE Plug-in"
    } else {
        "Install Plug-in"
    });
    let shown = dialog::window(ctx, window, title, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 8.0;
        let question = tr(if ae_plugin {
            "{name} {version} includes an AE plug-in. It could:"
        } else if native {
            "{name} {version} can:"
        } else {
            "{name} {version} carries a script. It could:"
        });
        let question = question.replace("{name}", &name);
        let question = question.replace("{version}", &version);
        ui.label(RichText::new(question).color(if ae_plugin {
            WARNING
        } else {
            color::TEXT_STRONG
        }));
        ui.add_space(2.0);
        for grant in &grants {
            permission(ui, grant.serious, &grant.sentence());
        }
        if let Some(whose) = &whose {
            let text = tr("It is {repository}'s, from GitHub. Nobody at BAE has looked at it.");
            permission(ui, true, &text.replace("{repository}", whose));
            if draws {
                permission(ui, true, tr(bae_market::github::MAY_HANG));
            }
        }
        ui.add_space(2.0);
        let hint = match native {
            _ if ae_plugin => {
                "Only install trusted plug-ins and enable them in Installed when ready."
            }
            true => "Install it only from somebody you trust. Another version asks again.",
            false => "BAE lets it do nothing else. Another version that wants more asks again.",
        };
        let hint = tr(hint);
        ui.add(egui::Label::new(RichText::new(hint).color(color::TEXT_DIM)).wrap());
        ui.label(RichText::new(&id).color(color::TEXT_DISABLED));
        ui.add_space(8.0);
        dialog::buttons_labeled(ui, true, tr("Allow and Install"), tr("Cancel"))
    });
    match shown {
        Some(Outcome::Ok) => service.answer(true),
        Some(Outcome::Cancel) => service.answer(false),
        _ if dialog::closed_by_title_bar(ctx, window) => service.answer(false),
        _ => {}
    }
}

pub(crate) fn permission(ui: &mut egui::Ui, serious: bool, text: &str) {
    let (icon, ink) = match serious {
        true => (Icon::Alert, WARNING),
        false => (Icon::Info, color::ICON),
    };
    line(ui, icon, ink, text);
}

pub(crate) fn line(ui: &mut egui::Ui, icon: Icon, ink: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        icons::paint(ui.painter(), rect, icon, ink);
        ui.add(egui::Label::new(text).wrap());
    });
}
