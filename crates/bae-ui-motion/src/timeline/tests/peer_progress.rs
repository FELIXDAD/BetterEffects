use super::*;
use bae_ui::presence::{LayerTransfer, LayerTransfers};
#[test]
fn missing_payload_intercepts_only_its_row() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    let transfers = LayerTransfers::default();
    h.resources.insert(transfers.clone());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let at = tl.last_bars[0].1.center();
    let load = |whole_layer| {
        vec![LayerTransfer {
            layer: h.layer.clone(),
            total_bytes: Some(100),
            received_bytes: 26,
            eta_seconds: Some(4),
            whole_layer,
        }]
    };
    transfers.set(load(true));
    let partial = load(false);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(
        h.drag(&mut tl, at, at + vec2(40., 0.), Modifiers::NONE)
            .invocations
            .is_empty(),
        "drag edited missing contents"
    );
    transfers.set(partial);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(
        !h.drag(&mut tl, at, at + vec2(40., 0.), Modifiers::NONE)
            .invocations
            .is_empty()
    );
}

#[test]
fn manifest_before_data_shows_a_placeholder_and_one_notice() {
    let mut h = H::new();
    h.painted_text = Some(Vec::new());
    let mut tl = TimelinePanel::default();
    let transfers = LayerTransfers::default();
    h.resources.insert(transfers.clone());
    let layer = h.comp.child("layers").unwrap().child("Roto").unwrap();
    let item = LayerTransfer {
        layer: layer.clone(),
        total_bytes: Some(1000),
        received_bytes: 250,
        eta_seconds: Some(12),
        whole_layer: true,
    };
    let expected = item.message(true);
    transfers.set(vec![item]);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let at = h
        .painted_text
        .as_ref()
        .unwrap()
        .iter()
        .find(|(s, _)| s == "Roto")
        .unwrap()
        .1
        .center();
    let result = h.click(&mut tl, at, Modifiers::NONE);
    assert_eq!(result.invocations.len(), 1);
    assert_eq!(result.invocations[0].id, bae_ui::action::ids::NOTICE);
    assert_eq!(result.invocations[0].params["text"], expected);
    assert!(h.stage.prim(&layer).is_none());
    transfers.set(vec![]);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .all(|(s, _)| s != "Roto")
    );
}

#[test]
fn placeholder_shares_name_and_ring_columns_without_a_second_playhead() {
    let mut h = H::new();
    h.painted_text = Some(Vec::new());
    let mut tl = TimelinePanel::default();
    let transfers = LayerTransfers::default();
    let mut item = LayerTransfer {
        layer: h.layer.clone(),
        total_bytes: Some(100),
        received_bytes: 25,
        eta_seconds: Some(3),
        whole_layer: false,
    };
    let current = item.clone();
    item.layer = h.comp.child("layers").unwrap().child("Roto").unwrap();
    item.whole_layer = true;
    transfers.set(vec![current, item]);
    h.resources.insert(transfers);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let text = h.painted_text.as_ref().unwrap();
    let label = |name: &str| text.iter().find(|(s, _)| s == name).unwrap().1;
    let solid = label(&query::display_name_of(&h.stage, &h.layer));
    let roto = label("Roto");
    let ring = |label: Rect| {
        h.painted_shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Circle(c)
                    if c.radius == 4.5 && (c.center.y - label.center().y).abs() < 1. =>
                {
                    Some(c.center.x)
                }
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(ring(roto), ring(solid));
    assert_eq!(roto.left(), solid.left(), "placeholder name drifted");
    assert!(
        !h.painted_lines.iter().any(|(r, ink)| {
            *ink == egui::Color32::from_white_alpha(160)
                && r.height() > 3.
                && r.y_range().contains(roto.center().y)
        }),
        "progress painted a second playhead"
    );
    assert!(h.painted_shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::LineSegment { points: [a,b], stroke }
        if a.y == b.y && stroke.color == egui::Color32::WHITE && stroke.width == 2.
            && b.x > a.x && b.x - a.x <= 8.1 && (a.y - roto.center().y).abs() < 10.
    )));
}
