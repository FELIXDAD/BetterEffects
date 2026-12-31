
#[test]
fn marker_head_caption_and_tail_follow_the_drag_before_release() {
    let mut wrong = vec![];
    for mode in ["head", "tail", "move", "slip", "in", "out"] {
        let mut h = H::new();
        let comp = h.comp.clone();
        let inner = path(&h.run("comp.create", json!({"width":64,"height":64,"fps":30}))["path"]);
        h.session().lock().open_comp(&comp);
        h.layer = path(&h.run("layer.create", json!({"comp":comp,"kind":"pre_comp","source":inner}))["path"]);
        h.run("layer.trim", json!({"layers":[h.layer],"in_point":2*SEC,"out_point":7*SEC}));
        let marker = path(&h.run("marker.add", json!({
            "owner":h.layer,"time":3*SEC,"duration":2*SEC,"comment":"Cue"
        }))["path"]);
        h.painted_text = Some(Vec::new());
        let mut tl = h.bars();
        let tail = |tl: &TimelinePanel| tl.last_marker_tails.iter().find(|r| r.0 == marker).unwrap().1;
        let caption = |h:&H| h.painted_text.as_ref().unwrap().iter().find(|r| r.0 == "Cue").unwrap().1.left();
        let positions = |h:&H, tl:&TimelinePanel| [marker_pos(tl,&marker).x,caption(h),tail(tl).x];
        let initial = positions(&h,&tl);
        let b = bar_rect(&tl,&h.layer);
        let from = match mode {
            "head" => marker_pos(&tl,&marker),
            "tail" => tail(&tl),
            "move" => b.center(),
            "slip" => pos2(x_of(&tl,8.),b.center().y),
            "in" => b.left_center()+vec2(1.,0.),
            _ => b.right_center()-vec2(1.,0.),
        };
        let dx = x_of(&tl,2.) - x_of(&tl,1.);
        let to = from + vec2(dx,0.);
        let m = Modifiers::NONE;
        h.frame(&mut tl, vec![Event::PointerMoved(from)], m);
        h.frame(&mut tl, vec![button(from,true,m)], m);
        for (i,p) in [from.lerp(to,0.5),to].into_iter().enumerate() {
            let r = h.frame(&mut tl,vec![Event::PointerMoved(p)],m);
            assert!(r.invocations.is_empty());
            let actual = positions(&h,&tl);
            let d = p.x-from.x;
            let expected = match mode {
                "in"|"out" => [0.;3],
                "tail" => [0.,0.,d],
                _ => [d;3],
            };
            let delta: [f32;3] = std::array::from_fn(|j| actual[j] - initial[j]);
            println!("{mode} {i} delta={delta:?} expected={expected:?}");
            if (i==1 || mode=="head" || mode=="tail") && (0..3).any(|j| (delta[j]-expected[j]).abs()>1.) {
                wrong.push((mode,i));
            }
        }
        let preview = positions(&h,&tl);
        let r = h.frame(&mut tl,vec![button(to,false,m)],m);
        assert_eq!(r.invocations.len(),1,"{mode}");
        h.apply(&r);
        h.frame(&mut tl,vec![],m);
        let final_pos=positions(&h,&tl);
        println!("{mode} after release: {final_pos:?} vs preview {preview:?}");
        if (0..3).any(|j| (final_pos[j]-preview[j]).abs()>1.) {wrong.push((mode,2));}
        h.undo();
        h.frame(&mut tl,vec![],m);
        assert_eq!(positions(&h,&tl),initial);
    }
    assert!(wrong.is_empty(),"{wrong:?}");
}
