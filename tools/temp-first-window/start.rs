// Linux fallback when the native menu backend is unavailable.
use std::sync::Arc;
use std::path::Path;
fn main(){
    let dirs=bae_platform::AppDirs::under_root(std::env::var_os("BAE_HOME").unwrap());
    let prefs=Arc::new(bae_host::prefs::open(&dirs));
    bae_host::prefs::apply(&prefs);
    let p=prefs.current();
    eprintln!("PHASE prefs {:?}",p.to_json());
    if let Some(path)=template_path(&p) {
        eprintln!("PHASE template");
        let _=bae_host::files::load(path);
    }
    eprintln!("PHASE cache");
    let _audio=bae_media::conform::ConformedAudio::new(media_folders(&p,&dirs.cache));
    let _frames=bae_ui_motion::disk_frames::DiskFrames::new(dirs.cache.clone(),&prefs);
    bae_ui::settings::apply(&p);
    bae_model::Project::default().stage.set_undo_limit(p.levels_of_undo());
    eprintln!("PHASE ready");
}
