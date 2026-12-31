#[test]
fn split_delete_immediately_and_in_succession() {
    let mut failures = 0;
    for consecutive in [false, true] {
        let mut h = H::new();
        let mut tl = TimelinePanel::default();
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        let session = h.session();
        let mut missed = [0; 5];
        let mut wrong = 0;
        for i in 0..50 {
            let at = info.frame_rate.frame_to_time(200 - i);
            {
                let mut s = session.lock();
                s.deselect_all();
                s.selected_layers.push(h.layer.clone());
                s.set_time(&info, at);
                match i % 5 {
                    1 => s.selected_props.push((h.layer.clone(), POS.into())),
                    2 => s.selected_groups.push(format!("{}#transform", h.layer)),
                    3 => s.selected_groups.push(format!("{}#effects", h.layer)),
                    4 => s.selected_props.push((h.layer.clone(), ROT.into())),
                    _ => {}
                }
            }
            let split = h.action(&mut tl, Invocation::new(ids::SPLIT));
            h.apply(&split);
            if !consecutive {
                session.lock().sync(&h.stage);
            }
            let delete = h.action(&mut tl, Invocation::new(ids::DELETE));
            let original = &h.layer;
            if delete.invocations.is_empty() {
                missed[i as usize % 5] += 1;
            } else {
                h.apply(&delete);
                if !h.stage.has_prim(original) {
                    wrong += 1;
                    h.undo();
                }
            }
            session.lock().sync(&h.stage);
            if query::comp_layers(&h.stage, &h.comp).len() != 1 {
                h.undo();
            } else if !consecutive {
                h.undo();
                assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 2);
                h.undo();
            }
            assert!(h.stage.has_prim(&h.layer));
        }
        println!(
            "split_delete consecutive={consecutive} attempts=50 missed={missed:?} wrong={wrong}"
        );
        failures += missed.iter().sum::<i32>() + wrong;
    }
    assert_eq!(failures, 0);
}
