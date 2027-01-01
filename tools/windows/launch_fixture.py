"""Only applied to the timing executable. All size measurements use a clean checkout."""
from pathlib import Path
def patch(path, before, after):
    path = Path(path)
    text = path.read_text(encoding="utf-8")
    assert text.count(before)==1, before
    path.write_text(text.replace(before, after), encoding="utf-8")

patch("apps/bae/src/main.rs","pub fn main() -> ExitCode {",'''static BOOT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
pub fn main() -> ExitCode {
    let _ = BOOT.set(std::time::Instant::now());''')
patch("apps/bae/src/shell/mod.rs",'''                frame.present();
                drew = before.elapsed();''','''                frame.present();
                static SEEN: std::sync::Once = std::sync::Once::new();
                SEEN.call_once(|| {
                    let elapsed=crate::BOOT.get().unwrap().elapsed().as_secs_f64()*1000.0;
                    eprintln!("FIRST_PRESENT {:.4} FACES {} INK_US {:.2} CACHE_US {:.2}", elapsed,
                        bae_ui::theme::PROBE_COUNT.load(std::sync::atomic::Ordering::Relaxed),
                        bae_ui::theme::PROBE_NS.load(std::sync::atomic::Ordering::Relaxed) as f64/1e3,
                        bae_ui::theme::LOAD_NS.load(std::sync::atomic::Ordering::Relaxed) as f64/1e3);
                });
                drew = before.elapsed();''')
patch("apps/bae/src/shell/mod.rs",'''    bae_ui::theme::prefetch_cached_system_ui_fonts(
        dirs.as_ref().map(|d| d.cache.as_path()),
        bae_platform::settings::write_atomic,
    );''','''    if std::env::var_os("INK_CACHE_ON").is_some() {
        bae_ui::theme::prefetch_cached_system_ui_fonts(
            dirs.as_ref().map(|d| d.cache.as_path()),
            bae_platform::settings::write_atomic,
        );
    } else {
        bae_ui::theme::prefetch_system_ui_fonts();
    }''')
f="crates/bae-ui/src/theme.rs"
patch(f,"mod ink_cache;",'''mod ink_cache;
pub static PROBE_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static PROBE_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static LOAD_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);''')
patch(f,'''                ink = InkCache::load(cache.as_ref().map(|(p, _)| p.as_path()));''','''                let start=std::time::Instant::now();
                ink = InkCache::load(cache.as_ref().map(|(p, _)| p.as_path()));
                LOAD_NS.store(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);''')
patch(f,'''        face.y_offset_factor = ink.offset(&face, source, || {
            ink_offset(&face, face.data).unwrap_or_default()
        });''','''        let start=std::time::Instant::now();
        face.y_offset_factor = ink.offset(&face, source, || {
            if face.name!="ui-symbols" { PROBE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
            ink_offset(&face, face.data).unwrap_or_default()
        });
        PROBE_NS.fetch_add(start.elapsed().as_nanos() as u64,std::sync::atomic::Ordering::Relaxed);''')
