#[test]
fn timeline_018_cost() {
    use bae_ui::presence::{Collaborator, Collaborators};
    use std::time::Instant;
    let mut h = H::new();
    h.width = 1600.;
    let items = (0..599)
        .map(|i| json!({"comp":h.comp,"kind":"solid","name":format!("Shot_{i}")}))
        .collect::<Vec<_>>();
    h.run("layer.create_many", json!({"layers":items}));
    let all = query::comp_layers(&h.stage, &h.comp);
    assert_eq!(all.len(), 600);
    let paths = &all[0..30];
    h.run(
        "layer.trim",
        json!({"layers":paths,"in_point":SEC,"out_point":6*SEC}),
    );
    h.layer = paths[0].clone();
    h.keys(ROT, &[(2., float(2.)), (3., float(25.)), (4., float(88.))]);
    let mut tl = h.bars();
    h.tessellate = true;
    let others = Collaborators::default();
    h.resources.insert(others.clone());
    let id = h.stage.layer_stack()[0].clone();
    let mut writers = Vec::new();
    for count in [0, 30] {
        if count > 0 {
            let mut list = Vec::new();
            for (i, p) in paths.iter().enumerate() {
                let name = format!("peer{i}");
                let author = AuthorId::new(&format!("user:{name}")).unwrap();
                let stage = h.stage.snapshot_reader()().unwrap();
                list.push(Collaborator {
                    id: name.clone(),
                    name,
                    author: Some(author.clone()),
                    color: egui::Color32::LIGHT_RED,
                    selection: vec![p.clone()],
                    editing: vec![(p.clone(), ROT.into())],
                    ..Default::default()
                });
                writers.push((stage, author, p.clone()));
            }
            others.set(list);
        }
        let mut sync = |h: &mut H, round: usize| {
            let mut updates = Vec::new();
            for (peer, author, p) in &mut writers {
                let since = peer.sublayer(&id).unwrap().version();
                let delta = if round.is_multiple_of(2) {
                    SEC / 2
                } else {
                    -SEC / 2
                };
                h.reg
                    .execute(
                        peer,
                        author,
                        "layer.shift_time",
                        json!({"layers":[p],"delta":delta}),
                    )
                    .unwrap();
                updates.push(peer.sublayer(&id).unwrap().export_updates(&since).unwrap());
            }
            let event = h.stage.import_updates_batch(&id, &updates).unwrap();
            assert!(event.changes.len() >= 30);
        };
        for _ in 0..15 {
            h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        }
        assert!(tl.last_bars.len() >= 30);
        for trial in 1..=3 {
            let mut times = Vec::new();
            for frame in 0..120 {
                if count > 0 && frame % 12 == 0 {
                    sync(&mut h, frame / 12);
                }
                let start = Instant::now();
                h.frame(&mut tl, Vec::new(), Modifiers::NONE);
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            times.sort_by(f64::total_cmp);
            let mean = times.iter().sum::<f64>() / 120.;
            eprintln!(
                "PEER_TIMING {} peers={count} layers=600 trial={trial} frames=120 mean_ms={mean:.5} p50_ms={:.5} p95_ms={:.5}",
                std::env::var("CASE").unwrap(),
                times[59],
                times[113]
            );
        }
    }
}
