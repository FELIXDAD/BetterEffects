use super::*;
use bae_ui::presence::{Collaborator, Collaborators};

fn shared() -> (H, TimelinePanel) {
    let mut h = H::new();
    h.run(
        "layer.trim",
        json!({"layers":[h.layer],"in_point":SEC,"out_point":5*SEC}),
    );
    let peers = Collaborators::default();
    peers.set(vec![Collaborator {
        id: "peer".into(),
        name: "Chris".into(),
        color: egui::Color32::LIGHT_RED,
        editing: vec![(h.layer.clone(), "transform:position".into())],
        ..Default::default()
    }]);
    h.resources.insert(peers);
    h.painted_text = Some(Vec::new());
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    (h, tl)
}

fn remote(h: &mut H, cmd: &str, params: Json) {
    let mut peer = h.stage.snapshot_reader()().unwrap();
    let author = AuthorId::new("user:peer").unwrap();
    let id = h.stage.layer_stack()[0].clone();
    let since = h.stage.sublayer(&id).unwrap().version();
    h.reg.execute(&mut peer, &author, cmd, params).unwrap();
    let bytes = peer.sublayer(&id).unwrap().export_updates(&since).unwrap();
    h.stage.import_updates(&id, &bytes).unwrap();
}

#[test]
fn remote_bar_slides_but_the_stage_and_hits_are_final() {
    let (mut h, mut tl) = shared();
    let old = tl.last_bars[0].1;
    let layer = h.layer.clone();
    remote(
        &mut h,
        "layer.shift_time",
        json!({"layers":[layer],"delta":SEC}),
    );
    let revision = h.stage.revision();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let goal = tl.last_bars[0].1;
    assert!(goal.left() > old.left() + 10.);
    let painted = |h: &H| {
        h.painted_fills
            .iter()
            .find(|(r, _)| (r.width() - old.width()).abs() < 1. && (r.top() - old.top()).abs() < 1.)
            .unwrap()
            .0
            .left()
    };
    assert!(
        (painted(&h) - old.left()).abs() < 1.,
        "remote edit snapped to its end"
    );
    h.time += 0.07;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(painted(&h) > old.left() && painted(&h) < goal.left());
    h.time += 0.23;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!((painted(&h) - goal.left()).abs() < 1.);
    assert_eq!(h.stage.revision(), revision);
}

