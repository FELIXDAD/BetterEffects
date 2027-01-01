//! Transfer indicators never set a project lock. Only a layer whose entire
//! payload is missing gets a placeholder instead of its editing controls.
use super::*;
use bae_ui::presence::{LayerTransfer, TransferBatch};

pub(super) const ROOM: f32 = 15.;

pub(super) fn missing<'a>(
    batch: Option<&'a TransferBatch>,
    layers: &TimelineLayers,
) -> Vec<&'a LayerTransfer> {
    let Some(batch) = batch else {
        return Vec::new();
    };
    let folder = query::layers_folder(&layers.comp);
    batch
        .layers
        .values()
        .filter(|t| {
            t.whole_layer
                && t.layer.parent().as_ref() == Some(&folder)
                && !layers.paths.contains(&t.layer)
        })
        .collect()
}

pub(super) fn placeholder(
    ui: &Ui,
    cx: &mut PanelContext<'_>,
    cols: &Cols,
    rect: Rect,
    left: f32,
    item: &LayerTransfer,
    name: &str,
) {
    let p = ui.painter();
    p.rect_filled(rect.shrink2(vec2(0., 0.5)), 0., color::ROW);
    if cols.on_screen(Column::Name) {
        let cell = cols
            .cell(Column::Name, rect)
            .intersect(rect.with_max_x(left));
        widgets::clipped_text(
            &p.with_clip_rect(cell),
            cell.left_center() + vec2(6., 0.),
            name,
            theme::body(),
            color::TEXT,
            (cell.width() - ROOM - 8.).max(0.),
        );
    }
    let bar = rect.with_min_x(left + 2.).shrink2(vec2(0., 2.));
    p.rect_filled(bar, 1., color::FIELD_BORDER);
    let response = ui
        .interact(
            rect,
            ui.id().with(("awaiting", &item.layer)),
            Sense::click_and_drag(),
        )
        .labeled(
            egui::WidgetType::Button,
            &format!("{} {}", name, item.message(false)),
        );
    if response.clicked() || response.secondary_clicked() {
        cx.notice(item.message(true));
    }
    marks(ui, cols, rect, left, item, Some(bar));
}

pub(super) fn marks(
    ui: &Ui,
    cols: &Cols,
    rect: Rect,
    left: f32,
    item: &LayerTransfer,
    bar: Option<Rect>,
) {
    let p = ui.painter();
    let fraction = item.fraction();
    let ink = color::ACCENT;
    if cols.on_screen(Column::Name) {
        let cell = cols.cell(Column::Name, rect);
        let c = cell.right_center() - vec2(9., 0.);
        let p = p.with_clip_rect(cell.intersect(rect.with_max_x(left)));
        p.circle_stroke(c, 4.5, Stroke::new(1.3, ink.gamma_multiply(0.4)));
        if let Some(value) = fraction {
            let angle = value.max(0.04) * std::f32::consts::TAU;
            let points = (0..=16)
                .map(|i| {
                    let a = angle * i as f32 / 16.;
                    c + vec2(a.sin(), -a.cos()) * 4.5
                })
                .collect();
            p.add(Shape::line(points, Stroke::new(1.6, ink)));
        }
    }
    if let Some(bar) = bar.filter(|r| r.is_positive()) {
        let p = p.with_clip_rect(bar);
        let y = bar.bottom() - 1.5;
        let x = bar.left() + bar.width() * fraction.unwrap_or(0.);
        p.hline(
            bar.x_range(),
            y,
            Stroke::new(2., Color32::from_black_alpha(95)),
        );
        if fraction.is_some() {
            p.hline(bar.left()..=x, y, Stroke::new(2., ink));
            // A short, brighter leading edge moves only when bytes arrive.
            p.hline(
                (x - 8.).max(bar.left())..=x,
                y,
                Stroke::new(2., Color32::WHITE),
            );
            p.vline(
                x,
                bar.y_range(),
                Stroke::new(1., Color32::from_white_alpha(160)),
            );
        }
    }
    if ui.rect_contains_pointer(rect) {
        ui.interact(
            rect,
            ui.id().with(("sync-status", &item.layer)),
            Sense::hover(),
        )
        .on_hover_text(item.message(false));
    }
}

/// A selection made before reconnecting can still include a missing layer.
pub(super) fn drag_layers(cx: &PanelContext<'_>, session: &SharedSession) -> Vec<PrimPath> {
    let mut selected = session.lock().selected_layers.clone();
    if let Some(batch) = cx
        .resources
        .get::<bae_ui::presence::LayerTransfers>()
        .and_then(bae_ui::presence::LayerTransfers::get)
    {
        selected.retain(|p| !batch.layers.get(p).is_some_and(|t| t.whole_layer));
    }
    selected
}
