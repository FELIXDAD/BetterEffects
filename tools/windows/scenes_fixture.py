from pathlib import Path
src=Path("apps/bae/src/headless.rs")
s=src.read_text(encoding="utf-8")
def patch(old, new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new,1)
a="    bae_ui::theme::apply(&egui_ctx);"
patch(a,a+"""
    let bench = std::env::var_os("INK_BENCH").is_some();
    let mut costs = Vec::new();
    if std::env::var("INK_MODE").as_deref()==Ok("current") {
        let mut defs=bae_ui::theme::ui_font_definitions();
        for data in defs.font_data.values_mut() {
            if data.snap_small_glyphs { Arc::make_mut(data).snap_small_glyphs=false; }
        }
        egui_ctx.set_fonts(defs);
    }
    let mut bar = bae_ui::menu_bar::MenuBar::default();
    let show_menu=std::env::var_os("INK_MENU").is_some();
    let zh=std::env::var("BAE_LANG").map(|s|s.starts_with("zh")).unwrap_or(false);
    struct SampleMenu(bool);
    impl bae_ui::menu_bar::Menus for SampleMenu {
        fn titles(&self)->Vec<bae_ui::menu_bar::Title>{
            let titles=if self.0 {["合成", "图层", "效果", "动画", "视图", "窗口"]} else {["Composition", "Layer", "Effect", "Animation", "View", "Window"]};
            titles.map(|text|bae_ui::menu_bar::Title{text:text.into(),enabled:true}).into()
        }
        fn lines(&self,_:usize)->Vec<bae_ui::menu_bar::Line>{
            let entries=if self.0 {["新建合成…","合成设置…","将合成修剪至工作区","添加到渲染队列"]} else {["New Composition…","Composition Settings…","Trim Comp to Work Area","Add to Render Queue"]};
            entries.into_iter().zip(["Ctrl+N","Ctrl+K","Ctrl+Shift+X","Ctrl+M"]).map(|(text,shortcut)|bae_ui::menu_bar::Line::Item{id:text.into(),text:text.into(),enabled:true,checked:None,keys:Some(shortcut.into())}).collect()
        }
    }

""")
patch("            events: smoke_pointer(&pointer, frame),","""            focused:true,
            events: if bench && frame>=5 {
                let step=if (frame / 18) % 2 == 0 {-30.0} else {30.0};
                vec![egui::Event::PointerMoved(egui::pos2(194.,225.)),
                    egui::Event::MouseWheel { unit:egui::MouseWheelUnit::Point, delta:egui::vec2(0.,step), phase:egui::TouchPhase::Move, modifiers:egui::Modifiers::NONE }]
            } else {smoke_pointer(&pointer, frame)},""")
a="        let output = egui_ctx.run_ui(input, |ui| {"
patch(a,"        let measure=Instant::now();\n"+a+"""
            if show_menu {
                let r=egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(points[0],26.0));
                ui.painter().rect_filled(ui.max_rect(),0.0,egui::Color32::from_gray(29));
                let _ = bar.show(ui,r,&SampleMenu(zh));
                return;
            }
""")
a="        // `BAE_SMOKE_INVOKE=<action>"
patch(a,"""        let micros=measure.elapsed().as_secs_f64()*1e6;
        if bench {
            costs.push(micros);
            if [0,5,14,20,34].contains(&frame) {
                let rows: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.pos.y>90. && t.pos.y<300. && t.pos.x<285. => Some(t.galley.text()),
                    _=>None,
                }).collect();
                eprintln!("PANEL {frame} {} {:?}",egui_ctx.fonts(|f| f.num_galleys_in_cache()),rows);
            }
        }
        if frame + 1 == frames && !bench {
            for item in &output.shapes {
                if let egui::Shape::Text(t)=&item.shape {
                    eprintln!("LABEL {} {} {:?}",t.galley.elided, t.galley.rows.len(),t.galley.text());
                }
            }
        }
"""+a)
a="        if let Some(registry) = registry.as_deref() {"
patch(a,"""        if bench {
            output.drop_without_applying_deltas();
            if frame+1==frames {
                let mut scroll=costs[6..].to_vec();
                scroll.sort_by(f64::total_cmp);
                return Ok(format!("PERF open-us {:.2} scroll-us {:.2} galleys {}",costs[0],scroll[scroll.len()/2],egui_ctx.fonts(|f| f.num_galleys_in_cache())));
            }
            continue;
        }
"""+a)
src.write_text(s,encoding="utf-8")
q=Path('crates/bae-ui-motion/src/render_queue.rs')
s=q.read_text(encoding="utf-8")
a="        let mut open = None;\n        let mut q = queue.lock();"
patch(a,a+"""
        if let Some(item) = q.items.first() && std::env::var_os("INK_OUTPUT").is_some() {
            open = Some((item.id,QueueLink::Output(0)));
        }
""")
q.write_text(s,encoding="utf-8")
