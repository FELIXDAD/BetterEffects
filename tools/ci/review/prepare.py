"""Supply local demonstration data to the existing windows on a disposable test checkout."""
from pathlib import Path
src=Path("apps/bae/src")
ui=Path("crates/bae-ui/src")
market=Path("crates/bae-ui-market/src")
motion=Path("crates/bae-ui-motion/src")
collab=Path("crates/bae-ui-collab/src")
extra=Path(__file__).parent
files={}
def read(path):
    return files.setdefault(path,path.read_text(encoding="utf-8"))
def append(path,part):
    files[path]=read(path)+"\n"+(extra/part).read_text(encoding="utf-8")
def put(path,old,new):
    s=read(path)
    assert s.count(old)==1,(path,old)
    files[path]=s.replace(old,new)
for f in ["invite.rs","teams.rs","members.rs","setup.rs"]:
    append(collab/f,f)
append(collab/"lib.rs","collab.rs")
entry="    fn start(&mut self, ctx: &Context, cx: &PanelContext<'_>, work: Work) {"
put(collab/"invite.rs",entry,entry+"""
        assert!(!matches!(&work, Work::Redeem(..)), "Key press attempted a connection");""")
append(ui/"settings/skins.rs","skins.rs")
append(src/"ui/workspace.rs","workspace.rs")
append(market/"scanned.rs","scanned.rs")
append(market/"panel.rs","market.rs")
append(src/"shell/mod.rs","window.rs")
shell=src/"shell/mod.rs"
put(shell,"        self.show_storage_notice();",'''        self.show_storage_notice();
        use std::sync::atomic::{AtomicUsize,Ordering as ReviewOrder};
        static LAST_REVIEW:AtomicUsize=AtomicUsize::new(usize::MAX);
        static REVIEW_SET:std::sync::OnceLock<Vec<String>>=std::sync::OnceLock::new();
        let review_set=REVIEW_SET.get_or_init(||std::env::var("REVIEW_SET").unwrap().split_whitespace().map(str::to_owned).collect());
        let index=REVIEW_FRAME.load(ReviewOrder::Relaxed);
        let scene=review_set[index/SAMPLE_FRAMES].as_str();
        let last=index%SAMPLE_FRAMES==SAMPLE_FRAMES-1;
        let scale=std::env::var("REVIEW_SCALE").unwrap().parse::<f32>().unwrap();
        let review_pixels=REVIEW_SIZE.map(|n| n*(scale as u32));
        if index%SAMPLE_FRAMES==0 && LAST_REVIEW.swap(index, ReviewOrder::Relaxed)!=index {
            self.review_prepare(scene, index==0);
        }''')
point='        let native_floating = view.native;'
put(shell,point,'''        if index==0 {
            view.window.set_maximized(false);
            let _=view.window.request_inner_size(winit::dpi::PhysicalSize::new(review_pixels[0],review_pixels[1]));
            bae_ui::dialog::set_work_area(&view.egui_ctx, ||None);
        }
        view.status.notice.clear();
        view.window.request_redraw();
        review_input(&view.egui_ctx,&mut input,scene,index,scale);
'''+point)
put(shell,'        let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());','''        let screenshot_shapes = (last || !screenshots.is_empty()).then(|| output.shapes.clone());''')
put(shell,'''            if let Some(image) = screenshot(view, shapes, [width, height], ppp, background) {
                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);
            }
        }
        for (id, shapes, ppp, asked) in float_screenshots {''','''            if last {
                assert!((ppp-scale).abs()<0.01,"Unexpected scale {ppp} vs {scale}");
                review_geometry(scene,ppp,&shapes,&view.egui_ctx);
            }
            if let Some(image) = screenshot(view, shapes, review_pixels, ppp, background) {
                if last {
                    review_save(scene,&image);
                    eprintln!("RESULT {scene} at {ppp}x: {}x{}; surface {width}x{height}",image.size[0],image.size[1]);
                }
                if !screenshots.is_empty(){answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);}
            }else{panic!("No pixels for {scene}");}
        }
        if presented && !hidden && !device_lost {
            if index+1>=review_set.len()*SAMPLE_FRAMES {std::process::exit(0);}
            REVIEW_FRAME.fetch_add(1,ReviewOrder::Relaxed);
        }
        for (id, shapes, ppp, asked) in float_screenshots {''')
p=ui/"dialog.rs"
point='    ctx.data_mut(|d| d.insert_temp(center_id, center));'
put(p,point,point+'''
    if let Some(shown) = &shown {
        ctx.data_mut(|d|d.insert_temp(egui::Id::new("review-window"),(title.to_owned(),shown.response.rect)));
    }''')
p=motion/"tools/toolbar.rs"
point='        let flyout_id = Id::new(("ae_tool_flyout", group as u8));'
put(p,point,point+'''
        if group==Group::Pen {
            ui.ctx().data_mut(|d|d.insert_temp(Id::new(("review-target","pen")),resp.rect.center()));
        }''')
p=motion/"viewer/guides.rs"
point='    if alt {\n        if resp.clicked() {'
put(p,point,'''    if comp.is_some(){
        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("review-target","guides")),resp.rect.center()));
    }
'''+point)
p=market/"panel.rs"
put(p,'''        let Some(service) = cx.resources.get::<Arc<Service>>().cloned() else {
            return;
        };''','''        let service=review_service().clone();
        let scene=ui.ctx().data(|d|d.get_temp::<&'static str>(egui::Id::new("review-scene"))).unwrap();
        self.page=Page::Installed(if scene=="updates" {Mine::Updates}else{Mine::AfterEffects(0)});
        self.ae.open=true;''')
put(p,'        service.shown(!std::mem::replace(&mut self.opened, true));','        self.ae.review(scene);')
p=market/"ask.rs"
s=read(p)
a=s.index('    let (name, id, version, grants, whose, draws, native, ae_plugin) = {')
b=s.index('    let window =',a)
files[p]=s[:a]+'''    if !ctx.data(|d|d.get_temp::<&'static str>(egui::Id::new("review-scene"))==Some("permission")) {return;}
    let name="Frame Tools".to_owned();
    let version="1.4.0".to_owned();
    let id="studio.review.frame-tools".to_owned();
    let grants=bae_market::Grant::of_keys(&["project:write".into(),"clipboard:read".into(),"network:https://studio.test".into(),"storage".into()]);
    let whose=None::<String>;
    let (draws,native,ae_plugin)=(false,false,false);
'''+s[b:]
for path,s in files.items():
    path.write_text(s,encoding="utf-8")
