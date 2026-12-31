//! The letter that chooses a line of an open menu: the underlined one of the menus on Windows.
//!
//! The system's menus read it from their texts ([`menu_text`]) and take the key themselves. A
//! menu BAE draws says in every frame which letters it has and is told which were pressed
//! ([`pressed`]). As long as it does, those keys are no shortcuts, as nothing behind a system
//! menu hears of a key.

use egui::text::LayoutJob;
use egui::{Color32, Context, Event, Id, Key, Modifiers, TextStyle, Ui, WidgetText};

/// A title as the native menu shows it, with AE's mnemonic on Windows
/// (`文件(&F)`, `&File`); macOS menus have none.
pub fn menu_text(text: &str, mnemonic: Option<char>) -> String {
    let zh = crate::i18n::lang() == crate::i18n::Lang::Zh;
    mnemonic_text(text, on_this_system(mnemonic), zh)
}

/// `mnemonic` where menus have such letters: on Windows.
pub fn on_this_system(mnemonic: Option<char>) -> Option<char> {
    mnemonic.filter(|_| cfg!(windows))
}

/// `text` (escaped for the native menu) with `mnemonic`: AE's Chinese menus
/// put `(&X)` after the title, before a trailing `...` or `…`; English ones mark the
/// letter in the word (`Effec&t`), else add ` (&X)`.
pub fn mnemonic_text(text: &str, mnemonic: Option<char>, zh: bool) -> String {
    let escaped = native_text(text);
    let Some(c) = mnemonic else {
        return escaped;
    };
    if zh {
        let base = escaped.trim_end_matches(['.', '…']);
        let tail = &escaped[base.len()..];
        return format!("{base}(&{c}){tail}");
    }
    match escaped
        .char_indices()
        .find(|(_, ch)| ch.eq_ignore_ascii_case(&c))
    {
        Some((i, _)) => format!("{}&{}", &escaped[..i], &escaped[i..]),
        None => format!("{escaped} (&{c})"),
    }
}

/// A title as the native menu needs it: muda reads a single `&` as a mnemonic
/// marker and drops it (Windows and macOS), so "Effects & Presets" showed as
/// "Effects  Presets" (#226); `&&` shows one `&`.
pub fn native_text(text: &str) -> String {
    text.replace('&', "&&")
}

/// `title` for a line of a drawn menu, its letter underlined.
pub fn line(ui: &Ui, title: &str, mnemonic: Option<char>) -> WidgetText {
    if on_this_system(mnemonic).is_none() {
        return title.into();
    }
    let font = TextStyle::Button.resolve(ui.style());
    // (The line's own color, which depends on the pointer.)
    let label = crate::menu_bar::Label::new(&menu_text(title, mnemonic));
    let mut job: LayoutJob = label.job(font, Color32::PLACEHOLDER, true);
    // A line thinner than a pixel is drawn in a paler color, and this one is not known yet.
    let pixel = 1.0 / ui.ctx().pixels_per_point();
    for section in &mut job.sections {
        let underline = &mut section.format.underline;
        if underline.width > 0.0 {
            underline.width = underline.width.max(pixel);
        }
    }
    job.into()
}

/// The letters of an open menu, and the frame in which it said so last.
#[derive(Clone, Default)]
struct Open {
    frame: u64,
    letters: Vec<char>,
}

fn state_id(ctx: &Context) -> Id {
    Id::new("bae-menu-letters").with(ctx.viewport_id())
}

/// An open menu has lines with these `letters`; the ones pressed since the last frame.
pub fn pressed(ui: &Ui, letters: &[char]) -> Vec<char> {
    if letters.is_empty() {
        return Vec::new();
    }
    let open = Open {
        frame: ui.ctx().cumulative_frame_nr(),
        letters: letters.to_vec(),
    };
    // (Asked for before the data is locked: it locks the context itself.)
    let id = state_id(ui.ctx());
    ui.data_mut(|d| d.insert_temp(id, open));
    let mut pressed = Vec::new();
    ui.input_mut(|i| {
        i.events.retain(|event| {
            let Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let Some(letter) = among(letters, *key, *modifiers) else {
                return true;
            };
            if !repeat {
                pressed.push(letter);
            }
            false
        });
    });
    pressed
}

/// The letters of the menu that is open in this window.
pub(crate) fn of_open_menu(ctx: &Context) -> Vec<char> {
    let now = ctx.cumulative_frame_nr();
    let id = state_id(ctx);
    let open = ctx.data(|d| d.get_temp::<Open>(id));
    let open = open.filter(|open| open.frame + 1 >= now);
    open.map_or_else(Vec::new, |open| open.letters)
}

/// The one of `letters` that `key` types.
pub(crate) fn among(letters: &[char], key: Key, modifiers: Modifiers) -> Option<char> {
    if modifiers.any() && !modifiers.shift_only() {
        return None;
    }
    let mut name = key.name().chars();
    let (Some(typed), None) = (name.next(), name.next()) else {
        return None;
    };
    letters
        .iter()
        .copied()
        .find(|c| c.eq_ignore_ascii_case(&typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_a_letter_alone_or_with_shift() {
        let letters = ['T', 'S'];
        assert_eq!(among(&letters, Key::S, Modifiers::NONE), Some('S'));
        assert_eq!(among(&letters, Key::S, Modifiers::SHIFT), Some('S'));
        for with in [Modifiers::CTRL, Modifiers::ALT, Modifiers::COMMAND] {
            assert_eq!(among(&letters, Key::S, with), None, "{with:?}");
        }
        assert_eq!(among(&letters, Key::A, Modifiers::NONE), None);
        assert_eq!(among(&letters, Key::Space, Modifiers::NONE), None);
    }

    #[test]
    fn the_letter_goes_before_the_dots() {
        let zh = |text| mnemonic_text(text, Some('L'), true);
        assert_eq!(zh("灯光"), "灯光(&L)");
        assert_eq!(zh("灯光..."), "灯光(&L)...");
        assert_eq!(zh("灯光…"), "灯光(&L)…");
    }

    /// The underline has the color of its line at every scale of the interface.
    #[cfg(windows)]
    #[test]
    fn the_underline_has_the_color_of_the_line() {
        for scale in [0.6, 0.8, 1.0, 1.25, 2.0] {
            let ctx = crate::testing::ctx_with_fonts();
            ctx.set_pixels_per_point(scale);
            let mut lines = 0;
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    assert_eq!(ui.ctx().pixels_per_point(), scale);
                    let WidgetText::LayoutJob(job) = line(ui, "Solid...", Some('S')) else {
                        panic!("no underline");
                    };
                    let galley = ui.painter().layout_job((*job).clone());
                    let visuals = &galley.rows[0].row.visuals;
                    let glyphs = visuals.glyph_vertex_range.clone();
                    lines = 0;
                    for (i, vertex) in visuals.mesh.vertices.iter().enumerate() {
                        lines += usize::from(!glyphs.contains(&i));
                        let color = vertex.color;
                        let own = [Color32::PLACEHOLDER, Color32::TRANSPARENT].contains(&color);
                        assert!(own, "{color:?} at {scale}");
                    }
                });
                out.textures_delta.clear();
            }
            assert!(lines > 0, "underlined at {scale}");
        }
    }
}
