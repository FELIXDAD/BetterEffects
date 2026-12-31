from pathlib import Path
w=Path('playback.rs')
s=w.read_text().replace('Ok(Some((slot, temporal))) => {','''Ok(Some((slot, temporal))) => {
    if same.is_none() {
        std::thread::sleep(Duration::from_millis(50).saturating_sub(started.elapsed()));
    }''')
s=s.replace('*write.cost.get().expect("waited for")','Duration::from_millis(50)').replace('write.slot.rect, write.cost, write.frame','write.slot.rect, Arc::new(std::sync::OnceLock::from(Duration::from_millis(50))), write.frame')
w.write_text(s)
d=Path('disk_frames.rs')
s=d.read_text()
new='fn finish_save(' in s
s=s.replace('    let (cfg, limit) = {','    std::thread::sleep(Duration::from_millis(100));\n    let (cfg, limit) = {')
d.write_text(s)
f=Path('tests/playback_worker.rs')
f.write_text(f.read_text()+Path('../../../probe.rs').read_text().replace('NEW_VERSION',str(new).lower()))
