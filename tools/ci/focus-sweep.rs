
#[test]
fn sweep_replacement_fields() {
    fn check(h:&Ui, id:egui::Id, len:usize) -> bool {
        if h.ctx.memory(|m|m.focused())!=Some(id){return false}
        let sel=egui::TextEdit::load_state(&h.ctx,id).and_then(|s|s.cursor.char_range());
        let Some(range) = sel else {return len==0};
        let [a,b]=range.sorted_cursors();
        usize::from(a.index)==0 && usize::from(b.index)==len
    }
    let mut total=0;
    let mut clicked=0;
    let mut tabbed=0;
    let mut seen=0;
    let mut exercise=|h:&mut Ui, title:&str| {
        settle(h);
        let rows=bae_ui::dialog::probe_rows(&h.ctx);
        eprintln!("FORM {title} {} visible values",rows.len());
        seen+=1;
        if rows.is_empty(){return}
        for &(id,rect,n) in &rows {
            h.ctx.memory_mut(|m|m.stop_text_input());
            settle(h);
            click_at(h,rect.center());
            total+=1;
            let good=check(h,id,n);
            if good {clicked+=1} else {eprintln!("MISSED click {title} {id:?} {rect:?} {n} {:?}",h.ctx.memory(|m|m.focused()))}
        }
        let mut left=rows.clone();
        h.ctx.memory_mut(|m|m.stop_text_input());
        settle(h);
        for direction in [Modifiers::NONE, Modifiers::SHIFT] {
            let mut visits=std::collections::HashSet::new();
            for iteration in 0..(3*rows.len()+85) {
                if left.is_empty(){break}
                key(h,direction,Key::Tab);
                let focused=h.ctx.memory(|m|m.focused());
                if iteration<10 || title=="new"{eprintln!("VISIT {title} {iteration} {focused:?}")}
                if !visits.insert(focused){break}
                if let Some(id) = focused {
                    if let Some((_,_,n)) = rows.iter().find(|r|r.0==id) {
                        if !check(h,id,*n){eprintln!("BAD SELECTION {title} {id:?} {n} {:?}",egui::TextEdit::load_state(&h.ctx,id).and_then(|s|s.cursor.char_range()));}
                    }
                }
                if let Some(i)=left.iter().position(|&(id,_,n)|check(h,id,n)){
                    left.remove(i);tabbed+=1;
                }
            }
        }
        eprintln!("RESULT {title} {} remaining tabs",left.len());
        for (id,rect,n) in left {eprintln!("MISSED Tab cycle {title} {id:?} {rect:?} {n}")}
    };
    for title in [
        "new","motion.comp.composition_settings","motion.layer.new.solid","motion.layer.layer_settings",
        "motion.layer.new.camera","motion.layer.new.light","motion.layer.pre_compose",
        "motion.layer.time_stretch","motion.view.go_to_time","motion.file.import_solid",
        "motion.file.import_placeholder","motion.file.project_settings","motion.edit.templates_render_settings",
        "motion.edit.templates_output_module","Render Settings","Output Module",
        "anchor_point","position","scale","rotation","opacity"
    ] {
        let mut h=gui();
        comp_with(&mut h,&["motion.layer.new.solid"]);
        let selected=h.state().layers();
        h.state().session().lock().selected_layers=selected;
        settle(&mut h);
        match title {
            "new"=>key(&mut h,Modifiers::COMMAND,Key::N),
            "Render Settings"|"Output Module"=>{
                key(&mut h,Modifiers::COMMAND|Modifiers::CTRL,Key::M);
                let target=queue_control(&h,1,title).map(|w|w.rect());
                if let Some(rect)=target {click_at(&mut h,rect.center())} else {eprintln!("UNAVAILABLE {title}");continue}
            }
            t if t.starts_with("motion.")=>{
                let item=h.state().menu_items().into_iter().find(|i|i.id==t || i.invocation.id==t);
                if let Some(item)=item.filter(|i|i.enabled) {
                    assert!(h.state_mut().menu(&item.id));
                }else{h.state_mut().dispatch(Invocation::new(t));}
            }
            attr=>{h.state_mut().dispatch(Invocation::with_params("motion.layer.transform_dialog",serde_json::json!({"attr":attr})));}
        }
        exercise(&mut h,title);
    }
    for page in ["startup_repair","project","composition","previews","appearance","grids_guides","labels","type","import","export","audio","disk","memory_cpu","video","3d","scripting_expressions"] {
        let mut h=gui();
        h.state_mut().dispatch(Invocation::with_params(bae_ui::settings::ACTION,serde_json::json!({"page":page})));
        exercise(&mut h,page);
    }
    eprintln!("SUMMARY {seen} windows, {total} fields, {clicked} clicks, {tabbed} tab");
    assert!(total>=78);
    assert_eq!(seen,37);
    assert_eq!(clicked,total);
    assert_eq!(tabbed,total);
}
