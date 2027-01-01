
static PENDING_ROW_AT: std::sync::Mutex<Option<egui::Pos2>> = std::sync::Mutex::new(None);
static PRESENT_NO:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);

impl Shell {
    fn record_fixture(&mut self,n:usize) {
        use bae_ui::presence::{Collaborators,Collaborator,LayerTransfer,LayerTransfers};
        use bae_model::{PrimPath,Time};
        use serde_json::json;
        let sec=Time::FLICKS_PER_SECOND;
        let path=|name:&str|PrimPath::new(&format!("/comps/Main/layers/{name}")).unwrap();
        self.workspace.dismiss_home();
        if n==0 {
            eprintln!("Window motion preference reduced={} level={:?}",bae_platform::system::reduced_motion(),bae_gpu::level::level());
            for inv in bae_ui_motion::demo::steps(){
                if let crate::document::Outcome::Failed(e)=self.document.run(&inv){panic!("{e}");}
            }
            let trim=bae_ui::Invocation::with_params("layer.trim",json!({"layers":[path("Star")],"in_point":0,"out_point":4*sec}));
            let _=self.document.run(&trim);
            bae_ui_motion::demo::open(self.app.resources(),self.document.stage());
        }
        let comp=PrimPath::new("/comps/Main").unwrap();
        self.app.resource::<Collaborators>().unwrap().set(vec![Collaborator{
            id:"lin".into(), name:"小林".into(),author:Some(bae_model::AuthorId::new("user:lin").unwrap()),
            color:bae_ui::theme::color::ACCENT,open:vec![comp.clone()],selection:vec![],
            playhead:Some((comp.clone(),Time(3*sec))), ..Default::default()
        }]);
        if let Some(sync)=self.app.resource::<crate::collab::SharedSync>() {
            let state=bae_sync::ConnectionState::Online{since:std::time::Instant::now()};
            sync.set(Some(crate::collab::SyncView {
                place:crate::document::SharedPlace::Folder("Motion.bae".into()),read_only:false,
                status:Some(bae_sync::ConnectionStatus{state,access:bae_sync::Access::Write,unsynced:false,
                    branches_withheld:false,peers:1,generation:0}),
                last_error:None,not_written:0,folder_write_failed:false,pending_download:false,
                too_large:false,oversized_edit:None,upgrade_history:None,history_too_large:false,presence_too_large:false
            }));
        }
        let mut pending=Vec::new();
        if n>=24 {
            for (name,size,until) in [("Star",240_000u64,48usize),("Title",1_700_000,86),("Roto",13_400_000,127)] {
                if n<until {
                    pending.push(LayerTransfer{
                        layer:path(name),total_bytes:Some(size),
                        received_bytes:size*(n-24) as u64/(until-24) as u64,
                        eta_seconds:Some(((until-n) as u64).div_ceil(30)),whole_layer:name=="Roto",
                    });
                }
            }
        }
        self.app.resource::<LayerTransfers>().unwrap().set(pending);
        match n {
            48=>self.document.import_fixture("layer.shift_time",json!({"layers":[path("Star")],"delta":sec*3/4})),
            86=>self.document.import_fixture("layer.trim",json!({"layers":[path("Title")],"in_point":sec*2,"out_point":4*sec})),
            127=>self.document.import_fixture("layer.create",json!({"comp":comp,"name":"Roto","kind":"null"})),
            155=>self.document.import_fixture("layer.delete",json!({"layers":[path("Roto")]})),
            _=>{}
        }
    }
}

fn save_presented(n:usize,image:&egui::ColorImage) {
    let dir=std::path::PathBuf::from(std::env::var_os("CAPTURE_DIR").unwrap());
    let filename=dir.join(format!("frame-{n:03}.png"));
    let file=std::io::BufWriter::new(std::fs::File::create(filename).unwrap());
    let mut enc=png::Encoder::new(file,image.size[0] as u32,image.size[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut out=enc.write_header().unwrap();
    let mut rgb=Vec::with_capacity(image.pixels.len()*3);
    for c in &image.pixels{rgb.extend([c.r(),c.g(),c.b()]);}
    out.write_image_data(&rgb).unwrap();
    out.finish().unwrap();
}
