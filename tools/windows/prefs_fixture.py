"""Fixture for the native BAE window on a disposable Actions desktop only."""
from pathlib import Path
import re
def put(name,old,new):
    p=Path(name)
    s=p.read_text(encoding="utf-8")
    assert s.count(old)==1,old
    p.write_text(s.replace(old,new),encoding="utf-8")
cfg="crates/bae-ui/src/settings.rs"
src="apps/bae/src/ui/workspace.rs"
place="        // Preferences ▸ Previews ▸ Built-in Replacements."
put(src,place,'''        if let Ok(path) = std::env::var("PREF_PROBE") {
            let ctx=ui.ctx();
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            static SHOWN:std::sync::Mutex<String>=std::sync::Mutex::new(String::new());
            let mut shown=SHOWN.lock().unwrap();
            let next=std::fs::read_to_string(path).unwrap_or_default();
            if !next.is_empty() && *shown!=next {
                let scale:f32=std::env::var("PREF_SCALE").unwrap().parse().unwrap();
                ctx.set_zoom_factor(scale / ctx.native_pixels_per_point().unwrap_or(1.0));
                self.show_settings(next.split('-').next());
                *shown=next;
                ctx.request_repaint();
            }
        }
'''+place)
put(cfg,"        self.draft = current.clone();",'''        self.draft = current.clone();
        let card = "NVIDIA GeForce RTX 4060 Laptop GPU";
        self.set_graphics_cards(vec![card.to_owned()], card);
        self.installed_ram = Some(32 << 30);
        self.set_levels(Levels { automatic: "high", details: |_| Vec::new() });
        self.draft.set(bae_prefs::keys::PERFORMANCE_LEVEL, "high");
        self.open_folds.clear();
        if std::env::var("PREF_PROBE").ok().and_then(|path|std::fs::read_to_string(path).ok()).is_some_and(|s|s.contains("-fold")) {
            self.open_folds.push("Details");
        }''')
put(cfg, "        self.memory_bar = bar;",'''        let _ = bar;
        let gb = 1u64 << 30;
        self.memory_bar = MemoryBar {
            total: 8 * gb,
            parts: vec![("BAE".to_owned(), 3*gb, String::new()),
                (tr("Plug-ins").to_owned(), 2*gb, String::new()),
                (tr("Other programs").to_owned(), gb, String::new())],
            free: Some((tr("Free").to_owned(), 2*gb)),
        };''')
put(cfg, "                    if width > ui.available_width() * 0.5 {",'''                    let mut threshold = 0.5;
                    if let Ok(path) = std::env::var("PREF_PROBE") {
                        if width > ui.available_width()*0.4 && width<=ui.available_width()*0.5 {
                            let _=std::fs::write(format!("{path}.wide"), format!("{label} {width} / {}",ui.available_width()));
                        }
                        if std::fs::read_to_string(&path).unwrap_or_default().ends_with("-40") {threshold=0.4;}
                    }
                    if width > ui.available_width() * threshold {''')
put(cfg,"        if let Some(name) = &mut self.save_theme_name {",'''        if let Ok(path)=std::env::var("PREF_PROBE") &&
            let Some(rect)=ctx.memory(|m|m.area_rect(id)) {
            let r=rect*ctx.pixels_per_point();
            let _=std::fs::write(format!("{path}.rect"), format!("{} {} {} {} {} {}",self.page(),ctx.pixels_per_point(),r.left(),r.top(),r.right(),r.bottom()));
        }
        if let Some(name) = &mut self.save_theme_name {''')
