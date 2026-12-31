from pathlib import Path
def append(file, text):
    with open("crates/"+file+".rs","a") as out:out.write("\n"+text)
p=Path("crates/bae-ui/src/dialog.rs")
p.write_text(p.read_text().replace('    ctx.data_mut(|d| d.insert_temp(center_id, center));','''    if let Some(window) = &shown {
        ctx.data_mut(|d|d.insert_temp(Id::new("probe-area"),window.response.rect));
    }
    ctx.data_mut(|d| d.insert_temp(center_id, center));'''))
append('bae-ui-motion/src/dialogs/render_output',"""
#[cfg(test)]
impl OutputModule {
    pub(crate) fn probe_page(&mut self, case: &str) {
        self.tab = usize::from(case=="color");
        if case=="gif" { self.o.set_format(ExportFormat::Gif); }
    }
    pub(crate) fn probe_format(&mut self, ctx:&egui::Context, case:&str){
        let mut sub=match case {
            "wav"=>SubDialog::Wav, "h264"=>SubDialog::H264{tab:0}, "mov"=>SubDialog::QuickTime{tab:0},
            "exr"=>SubDialog::Exr, "jpeg"=>SubDialog::Jpeg, "png"=>SubDialog::Png,
            "targa"=>SubDialog::Targa{alpha:false}, "tiff"=>SubDialog::Tiff,_=>SubDialog::Gif
        };
        let _ = sub_dialog(ctx,&mut sub,&mut self.o,Some([640,360]),Some(30.));
    }
}
""")
append("bae-ui-motion/src/unprecompose", """
#[cfg(test)]
pub(crate) fn probe() -> Confirmation {
    Confirmation{layers:vec![],message:"Large layer outside composition\\n".repeat(90),revision:0}
}
""")
append("bae-ui-motion/src/tests", r"""
#[test]
fn seal_dialog_matrix() {
    use crate::dialogs::{self, Dialog};
    use bae_ui::DialogHost as _;
    let mut bad = vec![];
    for (width, height, scale) in [(1700.,1100.,1.),(1024.,670.,1.),(1366.,670.,1.),(1280.,620.,1.5)] {
        for case in ["render","output","color","gif","wav","h264","mov","exr","jpeg","png","targa","tiff","dither","comp","project","footage","fonts","expand","solid","camera","light","placeholder","precompose","stretch","time","templates","outputs"] {
            let mut h = Harness::new();
            let temp = tempfile::tempdir().unwrap();
            let q=crate::render_queue::SharedRenderQueue::default();
            let store=std::sync::Arc::new(crate::render_queue::Store::new(Some(temp.path().join("templates.json"))));
            q.use_templates(&store);
            h.resources.insert(store);
            h.resources.insert(q.clone());
            let (comp, solid, _)=h.comp_with_layers();
            let info=query::comp_info(&h.stage,&comp).unwrap();
            let item=q.lock().add(&info, temp.path());
            let file=temp.path().join("clip.png");
            std::fs::write(&file,b"mock").unwrap();
            let import=h.run("item.import",json!({"files":[{"path":file}]}));
            h.session().lock().selected_items=vec![PrimPath::new(import["items"][0].as_str().unwrap()).unwrap()];
            let panel=PanelId::new("dialog");
            let mut req=PanelRequests::default();
            let mut cx=PanelContext::new(&panel,"",&h.stage,&h.author,&h.resources,&mut req);
            let session=h.session();
            let mut options = false;
            match case {
                "render"=>dialogs::render_settings(&cx,item),
                "comp"=>dialogs::comp_settings(&cx,&comp),
                "project"=>dialogs::project_settings(&cx),
                "footage"=>dialogs::interpret_footage(&cx,&session,false),
                "solid"=>dialogs::new_solid(&cx,&session),
                "camera"=>dialogs::new_camera(&cx,&session),
                "light"=>dialogs::new_light(&cx,&session),
                "placeholder"=>dialogs::import_placeholder(&cx),
                "precompose"=>dialogs::precompose(&cx,vec![solid]),
                "stretch"=>dialogs::time_stretch(&cx,&session,&[solid]),
                "time"=>dialogs::go_to_time(&cx,&session),
                "templates"|"outputs"=>dialogs::render_templates(&cx,case=="outputs"),
                "fonts"=>dialogs::open(&h.resources,Dialog::MissingFonts("Font family missing\n".repeat(80))),
                "expand"=>dialogs::open(&h.resources,Dialog::Unprecompose(crate::unprecompose::probe())),
                _=>{
                    dialogs::output_module(&cx,item,0);
                    if let Some(Dialog::OutputModule(d))=&mut h.dialogs().lock().open {d.probe_page(case);}
                    options=!matches!(case,"output"|"color"|"gif");
                }
            }
            h.ctx.enable_accesskit();
            for pass in 0..7 {
                let mut raw=RawInput {screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(width,height))),..Default::default()};
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(scale);
                let out=h.ctx.run_ui(raw,|ui|{
                    if options {
                        if let Some(Dialog::OutputModule(d))=&mut h.dialogs().lock().open { d.probe_format(ui.ctx(),case); }
                    } else {crate::MotionDialogs.ui(ui.ctx(),&mut cx);}
                });
                if pass!=6 {continue;}
                let nodes=out.platform_output.accesskit_update.unwrap().nodes;
                let buttons:Vec<_>=nodes.iter().filter_map(|(_,n)|{
                    let text=n.label().or(n.value())?;
                    if !matches!(text,"OK"|"Cancel"|"Un-precompose Anyway") {return None;}
                    let b=n.bounds()?;
                    Some((text,Rect::from_min_max(pos2(b.x0 as f32,b.y0 as f32),pos2(b.x1 as f32,b.y1 as f32))))
                }).collect();
                let area=h.ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("probe-area"))).unwrap_or(Rect::NOTHING);
                let work=h.ctx.content_rect();
                let good=work.expand(0.5).contains_rect(area) && !buttons.is_empty() && buttons.iter().all(|(_,r)|work.contains_rect(*r));
                println!("LAYOUT {width} {height} {scale} {case} {area:?} {buttons:?} {good}");
                if !good {bad.push((case,width));}
            }
        }
    }
    println!("MATRIX PROBLEMS {bad:?}");assert!(bad.is_empty(),"{bad:?}");
}
""")
append("bae-ui/src/settings/tests", """
#[test]
fn seal_dialog_matrix_preferences() {
    let mut h=harness("startup_repair",&Preferences::default());
    for (w,ht,s) in [(1700.,1100.,1.),(1024.,670.,1.),(1366.,670.,1.),(1280.,620.,1.5)] {
        h.set_pixels_per_point(s);
        h.set_size(vec2(w,ht));
        h.run_steps(7);
        for b in ["OK","Cancel"]{
            let r=h.get_by_label(b).rect();
            println!("LAYOUT {w} {ht} {s} preferences {b} {r:?}");
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(w,ht)).contains_rect(r));
        }
    }
}
""")
append("bae-ui-market/src/tests", """
#[test]
fn seal_dialog_matrix_market() {
    let root=tempfile::tempdir().unwrap();
    let mut h=open(root.path());
    until(&mut h,"catalog", |h|h.query_by_label("Install Stagger Layers").is_some());
    click(&mut h,"Install Stagger Layers");
    until(&mut h,"asking", |h|h.query_by_label("Allow and Install").is_some());
    for (w,ht,s) in [(1700.,1100.,1.),(1024.,670.,1.),(1366.,670.,1.),(1280.,620.,1.5)] {
        h.set_pixels_per_point(s);
        h.set_size(egui::vec2(w,ht));
        h.run_steps(7);
        for b in ["Allow and Install","Cancel"]{
            let r=h.get_by_label(b).rect();
            println!("LAYOUT {w} {ht} {s} market {b} {r:?}");
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(w,ht)).contains_rect(r));
        }
    }
}
""")
