    #[test]
    fn lower_edge_scrollbar_receives_a_click_over_the_grip() {
        struct Scrolling { offset: f32, hit: Pos2 }
        impl PanelHost for Scrolling {
            fn tab(&mut self, p:&PanelId)->TabInfo {TabInfo::new(p.as_str())}
            fn ui(&mut self,ui:&mut Ui,_:&PanelId) {
                let style=egui::style::ScrollStyle::solid();
                ui.spacing_mut().scroll=style;
                let output=egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .auto_shrink([false,false])
                    .show(ui,|ui| ui.allocate_space(vec2(70.,720.)));
                self.offset=output.state.offset.y;
                self.hit=pos2(output.inner_rect.right()+style.bar_inner_margin+style.bar_width/2., output.inner_rect.bottom()-4.);
            }
        }
        let ctx=crate::testing::ctx_with_fonts();
        let mut dock=Dock::new(Node::frame(Frame::new(&["scroll"]).stacked(Some(160.))));
        let mut panel=Scrolling{offset:0.,hit:Pos2::ZERO};
        let mut pass=|events| {
            let input=RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(640.,480.))),events,..Default::default()};
            let mut out=ctx.run_ui(input,|ui|dock.show(ui,&mut panel));
            out.textures_delta.clear();
            (panel.hit,panel.offset)
        };
        pass(vec![]);
        let (hit,start)=pass(vec![]);
        let area=panel_areas(&ctx)[0].rect;
        assert!(hit.y>=area.bottom()-6.);
        pass(vec![Event::PointerMoved(hit)]);
        pass(vec![press(hit,true)]);
        pass(vec![press(hit,false)]);
        let (_,end)=pass(vec![]);
        assert!(end>start,"{hit:?}, {start}->{end}");
        assert_eq!(area,panel_areas(&ctx)[0].rect);
    }
