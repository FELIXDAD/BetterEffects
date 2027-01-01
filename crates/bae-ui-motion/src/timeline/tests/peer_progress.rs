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
