from pathlib import Path
def edit(file,old,new):
 p=Path(file)
 t=p.read_text(encoding='utf-8')
 assert t.count(old)==1,(file,old,t.count(old))
 p.write_text(t.replace(old,new),encoding='utf-8')

# Keep the real BAE desktop, font sources, theme, update and dialog drawing code.
# Only select which existing window to show and which of the two offsets to use.
edit('crates/bae-ui/src/theme.rs','if font.name == BOLD_CJK {\n                // Small CJK',
'''if font.name == BOLD_CJK && std::env::var("BAE_TITLE_PHASE").as_deref() != Ok("before") {
                // Small CJK''')
edit('apps/bae/src/updates.rs','''        let status = self.updater.status();
        let tell = self.news.is_some() || self.to_tell(&status);
        self.open = tell && (self.open || calm);''','''        let status = Status::Ready(Version::parse("0.2.18").unwrap());
        self.news = None;
        self.open = true;''')
edit('apps/bae/src/updates.rs','''        let height = shown.response.rect.height();''','''        let point = std::path::PathBuf::from(std::env::var_os("BAE_TITLE_DIALOG").unwrap());
        let mark = point.with_file_name("update.txt");
        if !mark.exists() {
            let _ = std::fs::write(mark, format!("{} · {} · {:?}", self.words(&status, None).0, ctx.pixels_per_point(), shown.response.rect));
        }
        let height = shown.response.rect.height();''')
edit('apps/bae/src/ui/workspace.rs','''        let updates = self.updates.as_mut()?;''','''        let trigger = std::path::PathBuf::from(std::env::var_os("BAE_TITLE_DIALOG").unwrap());
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        if trigger.exists() {
            use super::clear_cache::{ClearCache, Purge};
            let _ = ClearCache::new(Purge::ThreeD, false).show(ctx, resources);
            let mark = trigger.with_file_name("dialog.txt");
            if !mark.exists() {
                let _ = std::fs::write(mark, format!("3D · {}", ctx.pixels_per_point()));
            }
            return None;
        }
        let updates = self.updates.as_mut()?;''')
