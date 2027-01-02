//! Drive the same hidden text field and command path as the Composition viewer.
use super::*;
use bae_model::{TextDocument, Time};
use egui::text::{CCursor, CCursorRange};

fn begin(h: &mut H, layer: &PrimPath) {
    h.tools().lock().edit_text_request = Some(layer.clone());
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.type_tool.edited_layer(), Some(layer));
}

fn select(h: &mut H, a: usize, b: usize) {
    let id = h.ctx.memory(|m| m.focused()).expect("type tool focus");
    let mut state = egui::TextEdit::load_state(&h.ctx, id).unwrap();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
    state.store(&h.ctx, id);
    h.type_text(Vec::new());
}

fn press(h: &mut H, key: Key, modifiers: Modifiers) {
    let event = |pressed| Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed,
        repeat: false,
    };
    h.frame(vec![event(true), event(false)], modifiers);
}

fn live(h: &H, layer: &PrimPath) -> TextDocument {
    h.session()
        .lock()
        .live_overrides(&h.stage)
        .into_iter()
        .find(|o| &o.prim == layer && o.attr == "text:source")
        .and_then(|o| match o.spec.value {
            Some(Value::TextDocument(d)) => Some(*d),
            _ => None,
        })
        .unwrap_or_else(|| h.doc(layer))
}

fn create(h: &mut H, text: &str, paragraph: bool) -> PrimPath {
    let mut args = json!({"comp":h.comp, "text":text, "position":[80.,160.], "font_size":24.});
    if paragraph {
        args["box_size"] = json!([420., 240.]);
    }
    path(&h.run("text.create", args)["path"])
}

#[test]
fn committing_a_deletion_preserves_the_final_return() {
    let mut h = H::new();
    let layer = create(&mut h, "甲\n乙", true);
    begin(&mut h, &layer);
    select(&mut h, 3, 3);
    h.key(Key::Backspace);
    assert_eq!(live(&h, &layer).text, "甲\n");
    let r = h.commit_text();
    h.apply(&r);
    assert_eq!(h.doc(&layer).text, "甲\n");
    h.stage.undo(&h.author).unwrap();
    assert_eq!(h.doc(&layer).text, "甲\n乙");
}

#[test]
fn a_new_edit_cannot_undo_into_another_layer() {
    let mut h = H::new();
    let first = create(&mut h, "old", false);
    let next = create(&mut h, "new", false);
    begin(&mut h, &first);
    select(&mut h, 3, 3);
    h.key(Key::Backspace);
    let r = h.commit_text();
    h.apply(&r);
    begin(&mut h, &next);
    select(&mut h, 3, 3);
    h.key(Key::Backspace);
    press(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(live(&h, &next).text, "new");
}

fn styled(h: &mut H, text: &str, paragraph: bool) -> PrimPath {
    let layer = create(h, text, paragraph);
    let mut doc = h.doc(&layer);
    for i in 0..text.chars().count() {
        doc.edit_styles(i..i + 1, |s| {
            s.tracking = i as f64 * 8.;
            s.kerning = i as f64 * 2.;
        });
    }
    h.run(
        "attr.set",
        json!({"path":layer,"attr":"text:source","value": Value::TextDocument(Box::new(doc))}),
    );
    layer
}

#[test]
fn local_undo_redo_restores_deleted_runs_even_between_identical_letters() {
    let mut h = H::new();
    let layer = styled(&mut h, "AAA", false);
    let original = h.doc(&layer);
    begin(&mut h, &layer);
    select(&mut h, 1, 2);
    h.key(Key::Delete);
    let deleted = live(&h, &layer);
    assert_eq!(deleted.text, "AA");
    assert_eq!(deleted.style_at(1), original.style_at(2));
    press(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(live(&h, &layer), original);
    press(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(live(&h, &layer), deleted);
    press(&mut h, Key::Z, Modifiers::COMMAND);
    let r = h.commit_text();
    h.apply(&r);
    assert_eq!(h.doc(&layer), original);
}

#[test]
fn cut_after_deleting_copies_the_visible_style() {
    let mut h = H::new();
    let layer = styled(&mut h, "AB", false);
    let original = h.doc(&layer);
    begin(&mut h, &layer);
    select(&mut h, 0, 1);
    h.key(Key::Delete);
    select(&mut h, 0, 1);
    h.type_text(vec![Event::Cut]);
    assert!(live(&h, &layer).text.is_empty());
    let copied = h.session().lock().text_format_clipboard.clone().unwrap();
    assert_eq!(&copied.0, original.style_at(1));
}

#[test]
fn ime_backspace_and_word_deletion_leave_the_neighbours_alone() {
    let mut h = H::new();
    let layer = create(&mut h, "甲 foo乙", false);
    begin(&mut h, &layer);
    select(&mut h, 5, 5);
    press(&mut h, Key::Backspace, Modifiers::CTRL | Modifiers::COMMAND);
    assert_eq!(live(&h, &layer).text, "甲 乙");
    // The IME sends shorter preedit strings as the user presses Backspace.
    for pinyin in ["ni", "n", ""] {
        h.type_text(vec![preedit(pinyin)]);
        assert_eq!(live(&h, &layer).text, format!("甲 {pinyin}乙"));
    }
    h.type_text(vec![preedit("ni")]);
    h.type_text(vec![
        preedit(""),
        Event::Ime(egui::ImeEvent::Commit("你".into())),
    ]);
    h.key(Key::Backspace);
    assert_eq!(live(&h, &layer).text, "甲 乙");
    assert_eq!(h.session().lock().text_caret.as_ref().unwrap().2, 2);
}

#[test]
fn deleting_the_last_ink_retires_the_previous_texture() {
    use crate::render::text_preview::Preview;
    let h = H::new();
    h.fonts();
    let painter = h.ctx.debug_painter();
    let id = egui::Id::new("deleting the last ink");
    let doc = |text| TextDocument::new(text, bae_motion::text::DEFAULT_FONT, 24.);
    let visible = |p: &Preview| {
        !matches!(
            p.shape(|[x, y]| pos2(x as f32, y as f32), 1.),
            egui::Shape::Noop
        )
    };
    let get = |id, text| shared_fonts(|| Preview::get(&painter, id, &doc(text), 1., true, None));
    let first = get(id, "A");
    shared_fonts(|| visible(&first).then_some(()));
    let blank = get(id, "");
    // A separate queued glyph fences the raster worker without a fixed sleep.
    let fence = get(id.with("fence"), "B");
    shared_fonts(|| visible(&fence).then_some(()));
    assert!(!visible(&blank));
    let spaces = get(id, " \t\n");
    let fence = get(id.with("fence"), "C");
    shared_fonts(|| visible(&fence).then_some(()));
    assert!(!visible(&spaces));
}

#[test]
fn seeded_mixed_text_deletions_match_fresh_layout_and_history() {
    // Character indices, never byte offsets. Keep the seed reproducible on all hosts.
    let mut seed = 0x7ae2_39b5_u32;
    let mut draw = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % bound
    };
    let mut fonts = bae_text::FontSystem::new();
    let start = std::time::Instant::now();
    let stress = std::env::var_os("BAE_TEXT_DELETE_STRESS").is_some();
    let mut count = 0;
    'cases: for kind in ["point", "box", "path"].into_iter().cycle() {
        if !stress && count >= 108 {
            break;
        }
        let mut h = H::new();
        h.fonts();
        let sample = "A中中🙂e\u{301}\tمرحبا\n乙👩‍💻\nאבג Z";
        let layer = styled(&mut h, sample, kind == "box");
        let animator = h.run(
            "text.animate",
            json!({"layers":[layer], "property":"fill_rgb"}),
        )["animators"][0]
            .clone();
        h.run("text.add_selector", json!({"animator":animator}));
        if kind == "path" {
            let mask = h.run(
                "mask.create",
                json!({"layer":layer, "kind":"ellipse", "position":[0.,0.], "size":[420.,200.]}),
            )["mask"]
                .clone();
            h.run("text.set_path", json!({"layer":layer, "mask":mask}));
        }

        for step in 0..36 {
            if stress && start.elapsed().as_secs() >= 60 {
                break 'cases;
            }
            count += 1;
            begin(&mut h, &layer);
            let before = h.doc(&layer);
            let mut chars: Vec<_> = before
                .text
                .chars()
                .enumerate()
                .map(|(i, c)| (c, before.style_at(i).clone()))
                .collect();
            let n = chars.len();
            let a = draw(n.max(1));
            let b = a + 1 + draw((n - a).max(1));
            let mut insert = "";
            let (lo, hi) = if n == 0 {
                insert = sample;
                select(&mut h, 0, 0);
                h.type_text(vec![Event::Text(insert.into())]);
                (0, 0)
            } else if step == 0 {
                // Remove the entire second paragraph, including its line break.
                let starts = before.paragraph_starts();
                select(&mut h, starts[1], starts[2]);
                h.key(Key::Delete);
                (starts[1], starts[2])
            } else {
                match draw(6) {
                    0 => {
                        select(&mut h, b, b);
                        h.key(Key::Backspace);
                        (b - 1, b)
                    }
                    1 => {
                        select(&mut h, a, a);
                        h.key(Key::Delete);
                        (a, a + 1)
                    }
                    op => {
                        select(&mut h, b, a);
                        match op {
                            2 => {
                                h.type_text(vec![Event::Cut]);
                            }
                            3 => h.key(Key::Backspace),
                            4 => h.key(Key::Delete),
                            _ => {
                                insert = if chars[a].0 == '文' {
                                    "🙂\tZ"
                                } else {
                                    "文e\u{301}"
                                };
                                h.type_text(vec![Event::Text(insert.into())]);
                            }
                        }
                        (a, b)
                    }
                }
            };
            let style = before.style_at(lo);
            chars.splice(lo..hi, insert.chars().map(|c| (c, style.clone())));
            let typed = live(&h, &layer);
            let expected: String = chars.iter().map(|(c, _)| *c).collect();
            assert_eq!(typed.text, expected, "{kind} step {step}");
            for (i, (_, style)) in chars.iter().enumerate() {
                assert_eq!(typed.style_at(i), style, "{kind} step {step} char {i}");
            }
            assert_eq!(
                h.session().lock().text_caret.as_ref().unwrap().2,
                lo + insert.chars().count(),
                "{kind} step {step}"
            );
            let preview = h
                .viewer
                .type_tool
                .editing
                .as_ref()
                .unwrap()
                .preview_layout()
                .unwrap();
            // Bypass the viewer's layout cache, using its same font collection
            // so that fallback faces (including their metrics) are identical.
            let fresh =
                bae_text::layout_text(&mut crate::ae_panels::character::hold_fonts(), &typed);
            assert_eq!(preview, &fresh, "{kind} step {step}, edit {count}");

            let mut evaluator = bae_anim::Evaluator::new();
            evaluator.set_overrides(h.session().lock().live_overrides(&h.stage));
            let comp = evaluator
                .evaluate_comp(&h.stage, &h.comp, Time::ZERO)
                .unwrap();
            let shown = bae_text::layout_layer(&mut fonts, comp.layer(&layer).unwrap());
            let r = h.commit_text();
            h.apply(&r);
            assert_eq!(h.doc(&layer), typed);
            let comp = bae_anim::evaluate_comp(&h.stage, &h.comp, Time::ZERO).unwrap();
            let stored = comp.layer(&layer).unwrap();
            assert_eq!(stored.text_path.is_some(), kind == "path");
            assert!(!stored.text_animators.is_empty());
            assert_eq!(shown, bae_text::layout_layer(&mut fonts, stored));
            if draw(3) != 0 {
                h.stage.undo(&h.author).unwrap();
                assert_eq!(h.doc(&layer), before);
                if draw(2) == 0 {
                    h.stage.redo(&h.author).unwrap();
                    assert_eq!(h.doc(&layer), typed);
                }
            }
        }
    }
    eprintln!(
        "{count} mixed text edits with fresh layout: {:?}",
        start.elapsed()
    );
}

#[test]
fn deletion_retries_the_layout_after_the_font_lock_is_released() {
    let mut h = H::new();
    h.fonts();
    h.tools().lock().set(Tool::TypeHorizontal);
    h.click(100., 160., Modifiers::NONE);
    h.type_text(vec![Event::Text("Font-lock retry 3297中".into())]);
    let len = |h: &H| {
        h.viewer
            .type_tool
            .editing
            .as_ref()
            .unwrap()
            .preview_layout()
            .unwrap()
            .chars
            .len()
    };
    let before = len(&h);
    {
        // Miss the layout cache while the font index owns the actual mutex.
        let _fonts = crate::ae_panels::character::hold_fonts();
        press(&mut h, Key::Backspace, Modifiers::NONE);
        assert_eq!(
            h.viewer.type_tool.editing.as_ref().unwrap().buffer,
            "Font-lock retry 3297"
        );
        assert_eq!(len(&h), before);
    }
    h.time += 0.030;
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(len(&h), before - 1);
}

#[test]
fn commit_chords_are_consumed_once_on_desktop_with_or_without_preedit() {
    use egui::os::OperatingSystem::{Mac, Nix, Windows};
    for os in [Mac, Windows, Nix] {
        let mut h = H::new();
        h.ctx.set_os(os);
        let command = Modifiers::COMMAND
            | if os == Mac {
                Modifiers::MAC_CMD
            } else {
                Modifiers::CTRL
            };
        for pad in [false, true] {
            for composing in [false, true] {
                h.tools().lock().set(Tool::TypeHorizontal);
                h.click(140., 180., Modifiers::NONE);
                h.type_text(vec![Event::Text("文\n字".into())]);
                h.key(Key::Backspace);
                if composing {
                    h.type_text(vec![preedit("ni")]);
                }
                let modifiers = if pad { Modifiers::NONE } else { command };
                let enter = |pressed| Event::Key {
                    key: Key::Enter,
                    physical_key: pad.then_some(bae_ui::keymap::PAD_ENTER),
                    pressed,
                    repeat: false,
                    modifiers,
                };
                let r = h.frame(vec![enter(true), enter(false)], modifiers);
                let text = if composing { "文\nni" } else { "文\n" };
                assert_eq!(
                    one(&r, "text.create")["text"],
                    text,
                    "{os:?} pad={pad} composing={composing}"
                );
                h.frame(Vec::new(), Modifiers::NONE);
            }
        }
    }
}

#[test]
fn format_between_deletions_starts_undo_from_the_formatted_document() {
    let mut h = H::new();
    let layer = styled(&mut h, "ABC", false);
    begin(&mut h, &layer);
    select(&mut h, 0, 1);
    h.key(Key::Delete);
    select(&mut h, 0, 1);
    let mut requests = PanelRequests::default();
    let pid = PanelId::new("composition");
    let mut cx = PanelContext::new(
        &pid,
        "Composition",
        &h.stage,
        &h.author,
        &h.resources,
        &mut requests,
    );
    cx.focused = true;
    assert!(
        h.viewer
            .on_action(&Invocation::new("motion.tool.text_all_caps"), &mut cx)
    );
    // Formatting first commits what was typed, then makes its own undo step.
    for inv in requests.invocations {
        h.run(&inv.id, inv.params);
    }
    h.frame(Vec::new(), Modifiers::NONE);
    let formatted = h.doc(&layer);
    assert_eq!(formatted.text, "BC");
    assert!(formatted.style_at(0).all_caps);
    assert!(!formatted.style_at(1).all_caps);
    select(&mut h, 0, 1);
    h.key(Key::Delete);
    let deleted = live(&h, &layer);
    assert_eq!(deleted.text, "C");
    for _ in 0..3 {
        press(&mut h, Key::Z, Modifiers::COMMAND);
        assert_eq!(live(&h, &layer), formatted);
        press(&mut h, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(live(&h, &layer), deleted);
    }
    let r = h.commit_text();
    h.apply(&r);
    h.stage.undo(&h.author).unwrap();
    assert_eq!(h.doc(&layer), formatted);
    h.stage.redo(&h.author).unwrap();
    assert_eq!(h.doc(&layer), deleted);
}
