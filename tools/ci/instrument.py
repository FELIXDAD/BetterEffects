"""Temporary Actions build only. Measure after main-window presentation."""
from pathlib import Path
src=Path('crates/bae-ui-motion/src')
p=src/'gpu_preview.rs'
s=p.read_text()
a='    #[cfg(test)]\n    pub(crate) fn live_frames('
assert s.count(a)==1
p.write_text(s.replace(a,'    pub(crate) fn live_frames('))
p=src/'viewer/mod.rs'
s=p.read_text()
a='            g.live_edit = editing.then(|| !drawing_mask'
assert s.count(a)==1
p.write_text(s.replace(a,'''            crate::session::MASK_DRAG.store(
                if g.draft_mask.is_some() { g.live_frames()+1 } else { 0 },
                std::sync::atomic::Ordering::Relaxed,
            );
'''+a))
p=src/'session.rs'
s=p.read_text()
a='    pub fn frame_presented(&mut self, now: Instant) {'
assert s.count(a)==1
s=s.replace(a,a+'\n        measure_drag(now);')
p.write_text(s+'''
pub(crate) static MASK_DRAG: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn measure_drag(now: Instant) {
    #[derive(Default)]
    struct Drag {
        previous: Option<Instant>,
        picture: Option<Instant>,
        generation: u64,
        rows: Vec<(u128,u128)>,
    }
    thread_local!(static STATE: std::cell::RefCell<Drag> = Default::default());
    STATE.with_borrow_mut(|drag| {
        let generation = MASK_DRAG.load(std::sync::atomic::Ordering::Relaxed);
        if generation == 0 {
            if !drag.rows.is_empty() {
                let mut out = String::new();
                for (p,g) in &drag.rows {
                    out += &format!("{p} {g}\\n");
                }
                let folder = std::path::PathBuf::from(std::env::var_os("BAE_HOME").unwrap());
                std::fs::write(folder.join("drag-us.txt"), out).unwrap();
            }
            *drag = Drag::default();
            return;
        }
        let picture = if generation != drag.generation {
            drag.generation = generation;
            drag.picture.replace(now).map_or(0, |t| (now-t).as_micros())
        } else { 0 };
        if let Some(t) = drag.previous.replace(now) {
            drag.rows.push(((now-t).as_micros(), picture));
        }
    });
}
''')
