
#[test]
fn seal_keyboard_and_custom_buttons() {
    use egui_kittest::kittest::Queryable as _;
    for (w, ht, s) in [(1024.,670.,1.),(1366.,670.,1.),(1280.,620.,1.5)] {
        let work = Rect::from_min_size(egui::Pos2::ZERO,vec2(w,ht));
        let mut wb=workbench();
        wb.open_shortcut_editor();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(w,ht+64.)).with_pixels_per_point(s)
            .build_ui_state(move |ui,wb:&mut Workbench|{
                if crate::testing::first_pass_installs_fonts(ui.ctx()) {return;}
                crate::dialog::set_work_area(ui.ctx(),move||Some(work));
                wb.shortcut_window(ui.ctx());
            }, wb);
        h.run_steps(7);
        for b in ["OK","Cancel"]{
            let r=h.get_by_label(b).rect();
            println!("LAYOUT {w} {ht} {s} keyboard {b} {r:?}");
            assert!(work.contains_rect(r),"{b} {r:?} outside {work:?}");
        }
    }
}
#[test]
fn seal_custom_buttons() {
    use egui_kittest::kittest::Queryable as _;
    for (w, ht, s) in [(1024.,670.,1.),(1366.,670.,1.),(1280.,620.,1.5)] {
        let work = Rect::from_min_size(egui::Pos2::ZERO,vec2(w,ht));
        let mut custom=egui_kittest::Harness::builder().with_size(vec2(w,ht)).with_pixels_per_point(s)
            .build_ui_state(|ui,accepted:&mut bool| {
                if crate::testing::first_pass_installs_fonts(ui.ctx()) {return;}
                crate::dialog::window(ui.ctx(),egui::Id::new("other footer"),"Test",|ui|{
                    ui.set_width(420.);
                    ui.allocate_space(vec2(300.,830.));
                    *accepted |= ui.button("Custom").clicked();
                });
            },false);
        custom.run_steps(7);
        custom.hover_at(work.center());
        custom.event(egui::Event::MouseWheel { unit:egui::MouseWheelUnit::Point, delta:vec2(0.,-910.),modifiers:egui::Modifiers::NONE,phase:egui::TouchPhase::Move});
        custom.run_steps(30);
        let b=custom.get_by_label("Custom");
        println!("LAYOUT {w} {ht} {s} custom {:?}",b.rect());
        assert!(work.contains_rect(b.rect()));
        b.click();
        custom.run_steps(4);
        assert!(*custom.state());
    }
}
