//! The deck still renders and handles the source context menu. Only the controls differ.
use super::{Deck, EditSession, MonitorPanel};
use bae_ui::{PanelContext, suite::leonardo as skin, tr};
use egui::{Align2, Color32 as C, Rect, Sense, Stroke, Ui, pos2, vec2};
impl MonitorPanel {
    pub(super) fn page(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, s: &mut EditSession) {
        let id = egui::Id::new(("viewer.zoom", s.deck == Deck::Source));
        if let Some(to) = ui.ctx().data_mut(|d| d.remove_temp::<u32>(id)) {
            self.below.set("monitor.zoom", to);
        }
        let r = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(r, 0., skin::PANEL);
        let shown = s.timeline().cloned();
        let (header, below) = r.split_top_bottom_at_y(r.top() + 24.);
        let (area, controls) = below.split_top_bottom_at_y((r.bottom() - 60.).max(below.top()));
        let name = shown
            .as_ref()
            .map(|t| crate::name_of(cx.stage, &t.sequence.path))
            .unwrap_or_else(|| tr("Source").into());
        let tc = shown
            .as_ref()
            .map(|t| crate::timecode::timecode(t.sequence.frame_rate, s.playhead()))
            .unwrap_or_default();
        p.rect_filled(header, 0., skin::TOOL);
        let scale = self.below.zoom();
        let label = if scale == 0 {
            tr("Fit").to_owned()
        } else {
            format!("{scale}%")
        };
        skin::label(
            ui,
            header.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            &label,
            11.,
            skin::TEXT,
        );
        skin::label(
            ui,
            header.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            tc,
            12.,
            skin::TEXT,
        );
        skin::center(ui, header, &name, 12., skin::TEXT);
        if header.width() > 325. {
            for (i, (key, title)) in [
                ("split", "Split screen"),
                ("tiles", "Compare frames"),
                ("window", "Viewer guides"),
            ]
            .into_iter()
            .enumerate()
            {
                if skin::button(
                    ui,
                    Rect::from_center_size(
                        header.left_center() + vec2(76. + i as f32 * 32., 0.),
                        vec2(27., 22.),
                    ),
                    key,
                    title,
                    false,
                )
                .clicked()
                {
                    cx.notice(tr("Not implemented yet."));
                }
            }
        }
        p.rect_filled(area, 0., C::from_gray(26));
        let back = ui.interact(area, ui.id().with("monitor.context"), Sense::click());
        self.menu(cx, s, &back);
        if let Some(t) = shown.as_ref() {
            if s.deck == Deck::Program && s.trims.is_some() && s.points.is_some() {
                if let Some(action) = self.beside.ui(ui, cx, &self.kit, s, (t, area)) {
                    cx.invoke_with(&action.id, action.params);
                }
            } else {
                self.picture(ui, cx, s, t, area);
            }
        } else {
            self.screen = None;
        }
        let rail = Rect::from_min_size(
            controls.min + vec2(14., 9.),
            vec2((r.width() - 28.).max(1.), 16.),
        );
        let y = rail.center().y;
        p.hline(rail.x_range(), y, Stroke::new(1.5, C::from_gray(98)));
        if let Some(t) = shown {
            let dur = t.duration().0.max(1);
            let x = rail.left() + rail.width() * (s.playhead().0 as f32 / dur as f32).clamp(0., 1.);
            p.vline(x, rail.y_range(), Stroke::new(2., skin::RED));
            p.circle_filled(pos2(x, rail.top() + 2.), 2.5, skin::RED);
            let hit = ui.interact(rail, ui.id().with("scrub"), Sense::click_and_drag());
            if (hit.dragged() || hit.clicked())
                && let Some(pt) = hit.interact_pointer_pos()
            {
                s.go_to(bae_model::Time(
                    (((pt.x - rail.left()) / rail.width()).clamp(0., 1.) as f64 * dur as f64)
                        .round() as i64,
                ));
            }
        }
        let step = ((r.width() - 12.) / 7.).min(33.);
        for (i, (key, title)) in [
            ("prev", "Previous clip"),
            ("reverse", "Play reverse"),
            ("stop", "Stop"),
            ("play", "Play"),
            ("next", "Next clip"),
            ("loop", "Loop playback"),
        ]
        .into_iter()
        .enumerate()
        {
            let button = Rect::from_center_size(
                controls.center() + vec2((i as f32 - 2.5) * step, 12.),
                vec2(step - 1., 25.),
            );
            let on = (key == "play" && s.plays().is_some_and(|x| x > 0.))
                || (key == "reverse" && s.plays().is_some_and(|x| x < 0.));
            if skin::button(ui, button, key, title, on).clicked() {
                match key {
                    "play" if !on => s.play(1.),
                    "reverse" if !on => s.play(-1.),
                    "prev" | "next" => {
                        if let Some(t) = s.next_edit(key == "prev", true) {
                            s.go_to(t)
                        }
                    }
                    "loop" => cx.notice(tr("Not implemented yet.")),
                    _ => s.stop(),
                }
            }
        }
        if r.width() > 340. {
            skin::label(
                ui,
                controls.left_bottom() + vec2(14., -17.),
                Align2::LEFT_CENTER,
                if s.deck == Deck::Source {
                    tr("Source")
                } else {
                    tr("Edit timeline")
                },
                11.,
                skin::MUTED,
            );
            if skin::button(
                ui,
                Rect::from_center_size(controls.right_bottom() - vec2(24., 18.), vec2(26., 23.)),
                "dots",
                "More",
                false,
            )
            .clicked()
            {
                cx.notice(tr("Not implemented yet."));
            }
        }
    }
}
