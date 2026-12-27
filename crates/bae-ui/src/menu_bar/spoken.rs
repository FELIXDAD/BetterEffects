//! The menu bar for screen readers: a menu bar with its menus, their items,
//! check marks, shortcuts and what is greyed or open, as the system's own menus
//! say it.
//!
//! The lit line is read out as the keys go on: it is what screen readers are
//! told has the focus, while a text field in the window keeps egui's.

use egui::accesskit::{HasPopup, Node, Role, Toggled};
use egui::{Context, FullOutput, Id, Response, Ui, ViewportId, WidgetInfo, WidgetType};

use super::{Line, Title, keyboard};

/// What an open menu says in place of the rest of its window.
#[derive(Default)]
struct Reader {
    /// The window whose menus are open.
    window: Option<ViewportId>,
    /// The title or line that has the keyboard.
    focus: Option<Id>,
}

impl egui::Plugin for Reader {
    fn debug_name(&self) -> &'static str {
        "bae-menu-bar"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if self.window != Some(ctx.viewport_id()) {
            return;
        }
        self.window = None;
        let output = &mut output.platform_output;
        // The text field below keeps the focus, but an input method (Pinyin)
        // would take the letters that are for the menus.
        output.ime = None;
        if let (Some(id), Some(update)) = (self.focus.take(), &mut output.accesskit_update) {
            update.focus = id.accesskit_id();
        }
    }
}

/// A menu is open in this pass, or a title has the keyboard.
pub(super) fn open(ctx: &Context) {
    let reader = ctx.plugin_or_default::<Reader>();
    let mut reader = reader.lock();
    reader.window = Some(ctx.viewport_id());
    reader.focus = None;
}

/// `ui` holds the titles, `count` of them.
pub(super) fn bar(ui: &Ui, count: usize) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(Role::MenuBar);
        node.set_size_of_set(count);
    });
}

/// `ui` holds the open menu of the title or the submenu's line that says `text`.
pub(super) fn menu(ui: &Ui, text: &str, lines: &[Line]) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(Role::Menu);
        node.set_label(name(text));
        node.set_size_of_set(count(lines));
    });
}

/// The `nth` title in the bar, drawn as `response`. `open`: its menu is.
/// `focus`: it has the keyboard.
pub(super) fn title(response: &Response, title: &Title, nth: usize, open: bool, focus: bool) {
    say(response, &title.text, title.enabled, focus, |node| {
        node.set_role(Role::MenuItem);
        node.set_has_popup(HasPopup::Menu);
        node.set_expanded(open);
        node.set_position_in_set(nth);
    });
}

/// Line `at` of `lines`, drawn as `response`. `open`: its submenu is.
/// `focus`: the keys are at it.
pub(super) fn line(response: &Response, lines: &[Line], at: usize, open: bool, focus: bool) {
    match &lines[at] {
        Line::Separator => {}
        Line::Item {
            text,
            enabled,
            checked,
            keys,
            ..
        } => say(response, text, *enabled, focus, |node| {
            node.set_role(match checked {
                Some(_) => Role::MenuItemCheckBox,
                None => Role::MenuItem,
            });
            if let Some(on) = checked {
                node.set_toggled(Toggled::from(*on));
            }
            if let Some(keys) = keys {
                node.set_keyboard_shortcut(keys.as_str());
            }
            node.set_position_in_set(count(&lines[..at]));
        }),
        Line::Submenu { text, enabled, .. } => say(response, text, *enabled, focus, |node| {
            node.set_role(Role::MenuItem);
            node.set_has_popup(HasPopup::Menu);
            node.set_expanded(open);
            node.set_position_in_set(count(&lines[..at]));
        }),
    }
}

/// How many of `lines` are no separators.
fn count(lines: &[Line]) -> usize {
    lines.iter().filter(|l| l.text().is_some()).count()
}

fn say(response: &Response, text: &str, enabled: bool, focus: bool, more: impl FnOnce(&mut Node)) {
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name(text)));
    response.ctx.accesskit_node_builder(response.id, |node| {
        more(node);
        if let Some(c) = keyboard::underlined(text) {
            node.set_access_key(c.to_ascii_uppercase().to_string());
        }
    });
    if focus {
        let reader = response.ctx.plugin_or_default::<Reader>();
        reader.lock().focus = Some(response.id);
    }
}

/// `text` as it is read out: no `&`, nor the letter in brackets that Chinese
/// menus have after the name ("文件(&F)", "打开(&O)...").
fn name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        let (before, mark) = rest.split_at(at);
        let mut after = mark[1..].chars();
        match after.next() {
            Some('&') => {
                out.push_str(before);
                out.push('&');
                rest = &mark[2..];
            }
            // "(&F)"
            Some(_) if before.ends_with('(') && after.next() == Some(')') => {
                out.push_str(before[..before.len() - 1].trim_end());
                rest = after.as_str();
            }
            _ => {
                out.push_str(before);
                rest = &mark[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn names_are_read_without_their_letters() {
        for (text, read) in [
            ("文件(&F)", "文件"),
            ("打开项目(&O)...", "打开项目..."),
            ("Effec&t", "Effect"),
            ("&File", "File"),
            ("Render Queue (&Q)", "Render Queue"),
            ("Effects && &Presets", "Effects & Presets"),
            ("(A && B)", "(A & B)"),
            ("f(&x", "f(x"),
            ("窗口", "窗口"),
            ("", ""),
        ] {
            assert_eq!(name(text), read, "{text}");
        }
    }
}
