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
