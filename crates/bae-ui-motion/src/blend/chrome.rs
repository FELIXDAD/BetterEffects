//! The single top bar: menus, workspace tabs, scene and view layer.
//! Traffic lights stay clickable (the left 68 pt of the 24 pt title).

use super::{text, theme, widgets};
use crate::common;
use bae_motion::query;
use bae_ui::action::ids;
use bae_ui::{PanelContext, i18n};
use egui::{Align, Context, Id, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use serde_json::json;

const WORKSPACES: &[(&str, bool)] = &[
    ("Layout", false),
    ("Modeling", true),
    ("Sculpting", false),
    ("UV Editing", true),
    ("Texture Paint", false),
    ("Shading", false),
    ("Animation", false),
    ("Rendering", true),
    ("Compositing workspace", false),
    ("Geometry Nodes", false),
    ("Scripting", false),
];

const FACES: &[(&str, &str)] = &[
    ("motion", "BetterEffects"),
    ("draw", "BetterArtboard"),
    ("edit", "BetterProduction"),
    ("photo", "BetterPhotoStudio"),
    ("leonardo", "BetterLeonardo"),
    ("blend", "AE layout"),
];

fn label(en: &str, keep_english: bool) -> String {
    if keep_english {
        en.to_owned()
    } else {
        text(en)
    }
}

fn short(en: &str, zh: &str) -> String {
    if i18n::lang() == i18n::Lang::Zh {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

pub fn show(ctx: &Context, cx: &mut PanelContext<'_>) {
    let screen = ctx.content_rect();
    let h = theme::top_bar_height();
    if h < 12.0 || screen.width() < 80.0 {
        return;
    }
    let bar = Rect::from_min_size(screen.min, vec2(screen.width(), h));
    egui::Area::new(Id::new("blend.top"))
        .order(egui::Order::Foreground)
        .fixed_pos(bar.min)
        .show(ctx, |ui| {
            let lights = 68.0;
            let p = ui.painter();
            p.rect_filled(
                Rect::from_min_size(
                    pos2(bar.left() + lights, bar.top()),
                    vec2((bar.width() - lights).max(0.0), h),
                ),
                0.0,
                theme::TOP,
            );
            if h > 24.0 {
                p.rect_filled(
                    Rect::from_min_size(pos2(bar.left(), bar.top() + 24.0), vec2(lights, h - 24.0)),
                    0.0,
                    theme::TOP,
                );
            }
            let row = Rect::from_min_size(
                pos2(bar.left() + lights + 4.0, bar.top()),
                vec2((bar.width() - lights - 8.0).max(0.0), h),
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            menus(&mut child, cx);
            // `child`'s rect grows to the right cluster, so remember the menus first.
            let menus_right = child.min_rect().right();
            let mut right = row.right();
            child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                face_menu(ui, cx);
                if widgets::bar_label(ui, &short("Save As", "另存"), false).clicked() {
                    cx.invoke(ids::SAVE_AS);
                }
                let scene_name = scene_name(cx);
                widgets::bar_label(ui, &text("View Layer"), false);
                widgets::bar_label(ui, &scene_name, false);
                right = ui.min_rect().left() - 8.0;
            });
            let tabs = Rect::from_min_max(
                pos2(menus_right + 8.0, row.top()),
                pos2(right, row.bottom()),
            );
            if tabs.width() > 40.0 {
                let mut tabs_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(tabs)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                workspaces(&mut tabs_ui, cx);
            }
        });
}

fn scene_name(cx: &PanelContext<'_>) -> String {
    let session = common::session(cx.resources);
    let comp = session.lock().active_comp.clone();
    comp.map(|c| query::display_name_of(cx.stage, &c))
        .unwrap_or_else(|| text("Scene"))
}

fn menus(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    if widgets::bar_label(ui, &short("Open", "打开"), false).clicked() {
        cx.invoke(ids::OPEN_PROJECT);
    }
    for title in ["File", "Edit", "Render", "Window", "Help"] {
        widgets::flat_menu(ui, &text(title), |ui| {
            if title == "File" {
                if ui.button(text("Open Project")).clicked() {
                    cx.invoke(ids::OPEN_PROJECT);
                    ui.close();
                }
                if ui.button(text("Save As")).clicked() {
                    cx.invoke(ids::SAVE_AS);
                    ui.close();
                }
            }
            if ui.button(text("Not implemented yet.")).clicked() {
                ui.close();
            }
        });
    }
}

fn workspaces(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for &(name, keep_english) in WORKSPACES {
        let on = name == "Layout";
        let text = label(name, keep_english);
        if widgets::bar_label(ui, &text, on).clicked() && !on {
            widgets::unfinished(cx);
        }
    }
}

fn face_menu(ui: &mut Ui, cx: &mut PanelContext<'_>) {
    widgets::flat_menu(ui, &short("Switch", "切换"), |ui| {
        for (id, title) in FACES {
            if ui.button(text(title)).clicked() {
                cx.invoke_with(ids::SWITCH_WORKSPACE, json!({"id": id}));
                ui.close();
            }
        }
    });
}
