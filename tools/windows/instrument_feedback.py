from pathlib import Path
src=Path("crates/bae-ui-motion/src")
interop=Path("crates/bae-interop-ae/src")
def edit(path,source,new):
    s=path.read_text()
    assert s.count(source)==1,(path,source,s.count(source))
    path.write_text(s.replace(source,new))
def time(path,source,label):
    edit(path,source,source+"""
        struct Watch(std::time::Instant);
        impl Drop for Watch {
            fn drop(&mut self) {
                tracing::info!("PROBE """+label+""" {:.4} {}",self.0.elapsed().as_secs_f64()*1000.0, std::thread::current().name().unwrap_or("-"));
            }
        }
        let _watch=Watch(std::time::Instant::now());""")
for path in ["project.rs","timeline/mod.rs","viewer/mod.rs"]:
    time(src/path,"fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {",path.split(".")[0].split("/")[0])
time(src/"footage_status.rs","fn check(\n    inputs: &Inputs,\n    library: Option<&bae_media::MediaLibrary>,\n    look: &mut FolderLook,\n) -> Snapshot {","footage")
time(src/"timeline/waveform.rs","fn check_file(path: &Path, previous: Option<u64>, cache: Option<&ConformedAudio>) -> PeakUpdate {","peaks")
time(src/"timeline/waveform.rs","        // AE 26.2.1: nothing is drawn of a layer whose sound is off.","waveform")
time(src/"fonts_used.rs","pub fn missing_fonts(stage: &Stage, comp: &PrimPath) -> Vec<FontUse> {","font-lookup")
time(src/"project.rs","fn comps_missing_fonts(stage: &Stage) -> HashSet<PrimPath> {","font-search")
time(src/"thumbnails/items.rs","    ) -> Option<(Option<&Shown>, &Facts)> {","thumbnail")
time(Path("crates/bae-media/src/source.rs"),"        open: impl FnOnce(&dyn MediaFormat) -> Result<Box<dyn MediaSource>, MediaError>,\n    ) -> Result<OpenedSource, MediaError> {","media")
time(Path("crates/bae-aex-host/src/ipc.rs"),"fn started(program: &Path, plugin: Option<&Path>, unseen: bool) -> Result<Runner, RunnerError> {","plugin-start")
time(Path("crates/bae-aex/src/lib.rs"),"pub fn search(&self) -> catalog::Changes {","plugin-scan")
edit(src/"project.rs","        if let Some(c) = open_comp {","""        if let Some(c) = open_comp {
            if c.name()=="BenchTarget" {tracing::info!("PROBE double");}""")
edit(src/"project.rs","                    // Interaction.","""                    if matches!(row.kind, ItemKind::Comp) && row.path.name()=="BenchTarget" {
                        tracing::info!("PROBE row {} {}",visible.center().x,visible.center().y);
                    }
                    // Interaction.""")
edit(src/"project.rs","        let reveal = session.lock().reveal_in_project.take();","""        let reveal = session.lock().reveal_in_project.take();
        static SHOWN:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
        let reveal=reveal.or_else(||{
            if SHOWN.load(std::sync::atomic::Ordering::Relaxed) { return None; }
            let target=query::comps(stage).into_iter().find(|c|c.name()=="BenchTarget")?;
            SHOWN.store(true,std::sync::atomic::Ordering::Relaxed);
            for folder in target.ancestors() {
                Arc::make_mut(&mut self.collapsed).remove(&folder);
            }
            self.scroll_to=Some(target);
            None
        });""")
edit(Path("apps/bae/src/shell/mod.rs"),'tracing::debug!(target: "bae_frame", ms, waited, ui, draw, age, events);',
     'tracing::info!("PROBE frame {ms:.4} {waited:.4} {ui:.4} {draw:.4} {age:.4}");')

def watch(path,source,label):
    edit(path,source,'''let observe=std::time::Instant::now();
        '''+source+'''
        tracing::info!("PROBE '''+label+''' {:.4} {}",observe.elapsed().as_secs_f64()*1000.0,std::thread::current().name().unwrap_or("-"));''')
view=src/"viewer/mod.rs"
s=view.read_text()
watch(view,s[s.index("let mut comp = match eval.evaluate_comp_shared"):s.index("        // (Where expressions follow the drag")].rstrip(),"evaluation")
watch(view,"(self.outlines).paint(&painter, cx.stage, &comp, &view, frame, &prefs);","outlines")
edit(src/"ae_panels/character.rs","""let mut fonts = free_fonts(std::time::Duration::from_millis(20))?;
    let layout = bae_text::layout_text(&mut fonts, doc);""","""let font_start=std::time::Instant::now();
    let font_guard=free_fonts(std::time::Duration::from_millis(20));
    tracing::info!("PROBE fonts-wait {:.4} {}",font_start.elapsed().as_secs_f64()*1000.0,std::thread::current().name().unwrap_or("-"));
    let mut fonts = font_guard?;
    let font_start=std::time::Instant::now();
    let layout = bae_text::layout_text(&mut fonts, doc);
    tracing::info!("PROBE fonts-layout {:.4} {}",font_start.elapsed().as_secs_f64()*1000.0,std::thread::current().name().unwrap_or("-"));""")

edit(Path("apps/bae/src/shell/mod.rs"), """        if presented {
            if self.last_present.is_none()""", """        tracing::info!("PROBE total {:.4} main presented={}",frame_start.elapsed().as_secs_f64()*1000.0,presented);
        if presented {
            if self.last_present.is_none()""")
