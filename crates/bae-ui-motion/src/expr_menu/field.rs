//! Shared presentation of the Timeline and Graph Editor expression fields.
use bae_app::Resources;
use bae_ui::theme::color;
use egui::text::LayoutJob;
use egui::text_edit::TextEditOutput;
use egui::{Align2, Color32, FontId, Galley, Id, Rect, Stroke, TextBuffer, TextEdit, Ui, pos2};
use std::sync::Arc;

mod syntax;

fn display_preferences(resources: &Resources) -> Arc<bae_prefs::Preferences> {
    resources
        .get::<Arc<bae_prefs::PrefsStore>>()
        .map(|s| s.display())
        .unwrap_or_default()
}

fn gutter_width(ui: &Ui, source: &str, font: &FontId, width: f32, numbers: bool) -> f32 {
    if !numbers {
        return 0.0;
    }
    let count = source.bytes().filter(|b| *b == b'\n').count() + 1;
    let label = ui
        .painter()
        .layout_no_wrap(count.to_string(), font.clone(), Color32::WHITE);
    (label.size().x + 8.0).min(width * 0.25)
}

fn layout(
    ui: &Ui,
    source: &str,
    font: &FontId,
    editor_ink: Option<Color32>,
    prefs: &bae_prefs::Preferences,
    width: f32,
    caret: Option<usize>,
) -> Arc<Galley> {
    let wrap = prefs.str("scripting_expressions.expr_word_wrap");
    let mut job = LayoutJob::simple(
        source.to_owned(),
        font.clone(),
        editor_ink.unwrap_or(color::TEXT),
        if wrap == "none" {
            f32::INFINITY
        } else {
            width.max(1.0)
        },
    );
    if editor_ink.is_some() && prefs.bool("scripting_expressions.expr_syntax_highlighting") {
        syntax::colorize(ui, &mut job, prefs, caret);
    }
    job.wrap.break_anywhere = wrap == "character";
    job.tab_stop_spaces = std::num::NonZeroU8::new(
        prefs
            .int("scripting_expressions.expr_tab_width")
            .clamp(1, 16) as u8,
    );
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(crate) fn height(
    ui: &Ui,
    resources: &Resources,
    source: &str,
    width: f32,
    editing: bool,
) -> f32 {
    let prefs = display_preferences(resources);
    let (font, text, _) = crate::common::expression_style(resources);
    let gutter = gutter_width(
        ui,
        source,
        &font,
        width,
        editing && prefs.bool("scripting_expressions.expr_show_line_numbers"),
    );
    layout(
        ui,
        source,
        &font,
        editing.then_some(text),
        &prefs,
        width - gutter - 8.0,
        None,
    )
    .size()
    .y
}

// Leave the text and all character indices intact. Both cursor hit testing
// and painting use the placed rows, including wrapped continuations.
const NOTE: f32 = 17.0;
const RED: Color32 = Color32::from_rgb(245, 69, 69);

fn make_room(mut galley: Arc<Galley>, line: Option<u32>) -> Arc<Galley> {
    if let Some(line) = line {
        let g = Arc::make_mut(&mut galley);
        let mut number = 1;
        for row in &mut g.rows {
            if number > line {
                row.pos.y += NOTE;
            }
            if row.ends_with_newline {
                number += 1;
            }
        }
        g.rect.max.y += NOTE;
        g.mesh_bounds.max.y += NOTE;
    }
    galley
}

pub(super) fn show(
    ui: &mut Ui,
    resources: &Resources,
    rect: Rect,
    id: Id,
    buffer: &mut String,
    rows: Option<usize>,
    error: Option<&crate::viewer::errors::Diagnostic>,
) -> TextEditOutput {
    let line = error.and_then(|e| e.line);
    let prefs = display_preferences(resources);
    let color = |key| {
        let [r, g, b] = prefs.color(key);
        Color32::from_rgb(r, g, b)
    };
    let (font, text, bg) = crate::common::expression_style(resources);
    // The single-line Graph Editor keeps its own presentation. A timeline
    // expression stays a TextEdit, so a first click still places the caret.
    let focused = ui.memory(|m| m.has_focus(id));
    let editor_ink = (rows.is_none() || focused).then_some(text);
    let bg = if editor_ink.is_some() {
        bg
    } else {
        color::TIMELINE_BG
    };
    let numbers =
        rows.is_some() && focused && prefs.bool("scripting_expressions.expr_show_line_numbers");
    let guides =
        rows.is_some() && focused && prefs.bool("scripting_expressions.expr_show_indent_guides");
    let wrap = prefs.str("scripting_expressions.expr_word_wrap");
    let mut field = rect;
    if numbers || line.is_some() {
        field.min.x += gutter_width(ui, buffer, &font, rect.width(), numbers);
        if line.is_some() {
            field.min.x += 12.0;
        }
        ui.painter().rect_filled(
            Rect::from_min_max(rect.min, pos2(field.left(), rect.bottom())),
            0.0,
            bg,
        );
    }
    let shown = ui
        .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(field));
            let [r, g, b] = prefs.color("scripting_expressions.expr_color_selection");
            let alpha =
                (prefs.float("scripting_expressions.expr_selection_alpha") * 255.0).round() as u8;
            ui.visuals_mut().selection.bg_fill = Color32::from_rgba_unmultiplied(r, g, b, alpha);
            let vertical = rows.is_some()
                && layout(
                    ui,
                    buffer,
                    &font,
                    editor_ink,
                    &prefs,
                    field.width() - 8.0,
                    None,
                )
                .size()
                .y + if line.is_some() { NOTE } else { 0.0 }
                    > field.height() + 0.5;
            let mut edit = |ui: &mut Ui| {
                let mut input = super::typing::ExpressionBuffer::new(ui, buffer, &prefs);
                let edited =
                    rows.is_some() && (input.indent_selection(ui, id) || input.repeat_line(ui, id));
                let caret = if focused
                    && prefs.bool("scripting_expressions.expr_highlight_matching_braces")
                {
                    TextEdit::load_state(ui.ctx(), id)
                        .and_then(|s| s.cursor.char_range())
                        .filter(|r| r.is_empty())
                        .map(|r| usize::from(r.primary.index))
                } else {
                    None
                };
                let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| {
                    let width = if rows.is_some() { width } else { f32::INFINITY };
                    make_room(
                        layout(ui, buffer.as_str(), &font, editor_ink, &prefs, width, caret),
                        line,
                    )
                };
                let widget = match rows {
                    Some(_) => TextEdit::multiline(&mut input)
                        .lock_focus(true)
                        .margin(egui::Margin::symmetric(4, 0))
                        .desired_rows(1),
                    None => TextEdit::singleline(&mut input),
                };
                let mut shown = widget
                    .layouter(&mut layouter)
                    .id(id)
                    .font(font.clone())
                    .text_color(editor_ink.unwrap_or(color::TEXT))
                    .background_color(bg)
                    .min_size(field.size())
                    .desired_width(field.width())
                    .show(ui);
                if edited {
                    shown.response.response.mark_changed();
                }
                shown
            };
            if rows.is_some() && (wrap == "none" || vertical) {
                egui::ScrollArea::new([wrap == "none", vertical])
                    .id_salt(id.with("scroll"))
                    .auto_shrink([false, false])
                    .show(ui, edit)
                    .inner
            } else {
                edit(ui)
            }
        })
        .inner;

    if rows.is_some() && focused != shown.response.response.has_focus() && ui.input(|i| i.focused) {
        ui.ctx().request_repaint();
    }
    if numbers || guides || line.is_some() {
        let painter = ui.painter_at(rect);
        let line_color = color("scripting_expressions.expr_color_line_numbers");
        let guide = Stroke::new(1.0, color("scripting_expressions.expr_color_indent_guides"));
        let tab = prefs.int("scripting_expressions.expr_tab_width").max(1) as usize;
        let mut number = 1;
        let mut hard_start = true;
        for (index, row) in shown.galley.rows.iter().enumerate() {
            let origin = shown.galley_pos + row.pos.to_vec2();
            let bad = line == Some(number);
            if bad && let Some(error) = error {
                let x = field.left() - 6.0;
                let y = origin.y + row.size.y * 0.5;
                if hard_start {
                    painter.line_segment([pos2(x - 5., y), pos2(x, y)], Stroke::new(3., RED));
                    painter.add(egui::Shape::convex_polygon(
                        vec![pos2(x - 1., y - 5.), pos2(x + 4., y), pos2(x - 1., y + 5.)],
                        RED,
                        Stroke::NONE,
                    ));
                }
                let bottom = origin.y + row.size.y;
                let start = origin.x.max(field.left());
                let end = (origin.x + row.size.x.max(8.)).min(field.right());
                let wave = (0..=((end - start) / 2.) as usize)
                    .map(|i| {
                        pos2(
                            start + i as f32 * 2.,
                            bottom - if i % 2 == 0 { 1.0 } else { 3.0 },
                        )
                    })
                    .collect();
                painter.add(egui::Shape::line(wave, Stroke::new(1., RED)));
                if row.ends_with_newline || index + 1 == shown.galley.rows.len() {
                    let note = Rect::from_min_max(
                        pos2(field.left() + 4., bottom),
                        pos2(field.right(), bottom + NOTE),
                    );
                    super::error_line(ui, note.intersect(field), &error.label());
                }
            }
            if numbers && hard_start {
                painter.text(
                    pos2(
                        field.left() - if line.is_some() { 16.0 } else { 4.0 },
                        origin.y,
                    ),
                    Align2::RIGHT_TOP,
                    number.to_string(),
                    font.clone(),
                    if bad { RED } else { line_color },
                );
            }
            if guides && hard_start {
                let mut columns = 0;
                for glyph in &row.glyphs {
                    match glyph.chr {
                        ' ' => columns += 1,
                        '\t' => columns = (columns / tab + 1) * tab,
                        _ => break,
                    }
                    if columns % tab == 0 {
                        let x = origin.x + glyph.pos.x + glyph.advance_width;
                        if field.x_range().contains(x) {
                            painter.vline(x, origin.y..=origin.y + row.size.y, guide);
                        }
                    }
                }
            }
            hard_start = row.ends_with_newline;
            if hard_start {
                number += 1;
            }
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_expression_loses_and_regains_its_gutter_and_syntax_with_focus() {
        let ctx = bae_ui::testing::ctx_with_fonts();
        let id = Id::new("expression");
        let source = "// value\nx = time * 10;\n[x, 20]";
        let mut buffer = source.to_owned();
        let mut paint = |focus: bool, decorate: bool| {
            let mut resources = Resources::new();
            let mut prefs = bae_prefs::Preferences::default();
            prefs.set("scripting_expressions.expr_show_line_numbers", decorate);
            prefs.set("scripting_expressions.expr_syntax_highlighting", decorate);
            resources.insert(Arc::new(bae_prefs::PrefsStore::new(prefs)));
            let mut x = 0.;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.memory_mut(|m| {
                    if focus {
                        m.request_focus(id)
                    } else {
                        m.surrender_focus(id)
                    }
                });
                let rect = Rect::from_min_size(pos2(20., 20.), egui::vec2(350., 90.));
                let edit = show(ui, &resources, rect, id, &mut buffer, Some(3), None);
                let spans = &edit.galley.job.sections;
                assert_eq!(spans.len() > 1, focus && decorate);
                if !focus {
                    assert_eq!(spans[0].format.color, bae_ui::theme::color::TEXT);
                }
                x = edit.galley_pos.x;
            });
            out.textures_delta.clear();
            assert_eq!(buffer, source);
            x
        };
        let plain = paint(false, true);
        let editing = paint(true, true);
        assert!(editing > plain + 4.);
        assert_eq!(paint(false, true), plain);
        assert_eq!(paint(true, false), plain);
        assert_eq!(paint(true, true), editing);
    }

    #[test]
    fn tab_stops_align_with_spaces_at_the_configured_width() {
        let ctx = bae_ui::testing::ctx_with_fonts();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut prefs = bae_prefs::Preferences::default();
            for width in [2, 7] {
                prefs.set("scripting_expressions.expr_tab_width", width);
                let source = format!(" \tX\n{}X", " ".repeat(width as usize));
                let galley = layout(
                    ui,
                    &source,
                    &FontId::monospace(12.0),
                    Some(Color32::WHITE),
                    &prefs,
                    400.0,
                    None,
                );
                let x = |line: usize| galley.rows[line].glyphs.last().unwrap().pos.x;
                assert!(
                    (x(0) - x(1)).abs() <= 1.0,
                    "tab width {width}: {} vs {}",
                    x(0),
                    x(1)
                );
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn wrapping_changes_visual_rows_without_changing_the_source() {
        let src = "short words fit here then wrap here";
        for mode in ["none", "word", "character"] {
            let ctx = bae_ui::testing::ctx_with_fonts();
            let mut resources = Resources::new();
            let mut prefs = bae_prefs::Preferences::default();
            prefs.set("scripting_expressions.expr_word_wrap", mode);
            resources.insert(std::sync::Arc::new(bae_prefs::PrefsStore::new(prefs)));
            let mut source = src.to_owned();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let rect = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(112.0, 100.0));
                let output = show(
                    ui,
                    &resources,
                    rect,
                    Id::new("editor"),
                    &mut source,
                    Some(4),
                    None,
                );
                assert_eq!(output.galley.rows.len() > 1, mode != "none", "{mode}");
                assert_eq!(output.galley.job.wrap.break_anywhere, mode == "character");
                assert_eq!(output.galley.text(), src);
            });
            output.textures_delta.clear();
            assert_eq!(source, src);
        }
    }
}
