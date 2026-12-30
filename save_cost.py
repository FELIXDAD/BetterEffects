"""Add timers only on the disposable CI runner."""
from pathlib import Path
import os


def timer(path, changes):
    p = Path(path)
    text = p.read_text(encoding="utf-8")
    for before, after in changes:
        assert text.count(before) == 1, (p, before, text.count(before))
        text = text.replace(before, after)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        p.write_text(text, encoding="utf-8")


clock = 'std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros()'


def stamp(name):
    return 'eprintln!("SAVE {} {:?} ' + name + '", ' + clock + ', std::thread::current().name());'


def before(line, label):
    return line, stamp(label) + "\n" + line


def after(line, label):
    return line, line + "\n" + stamp(label)



timer("crates/bae-host/src/aep.rs", [
    before('let mut model = aep::with_ids(\n        export::export', 'AE-export'),
    before('let name_fonts = |model: &mut Interchange| {', 'AE-fonts'),
    before('ask_plug_ins(stage, effects);', 'AE-query'),
    after('ask_plug_ins(stage, effects);', 'AE-queried'),
    before('let workers = names.len().min(AT_ONCE);', 'AE-requests'),
    before('let edited = aep::encode_edits(&prev.bytes, &prev.model, model, effects);', 'AE-update'),
    before('let whole = edited.map_err(|e| e.to_string()).and_then(|bytes| {', 'AE-check-update'),
    before('let bytes = aep::encode(model, effects)?;', 'AE-encode'),
    before('let whole = read.and_then(|back| match back.missing(model, false) {', 'AE-missing'),
    before('// What BAE wrote before 0.2 opens in AE once saved again.', 'AE-mend'),
    before('let backup =\n        aep::save_aep(path, bytes, expected)', 'AE-replace'),
    before('let notes = saved_notes(made.notes, made.anew, old);', 'AE-saved'),
])
timer("crates/bae-interop-ae/src/aep/update.rs", [
    before('let backup = back_up(&old)?;', 'AE-backup'),
    after('let backup = back_up(&old)?;', 'AE-backup-finished'),
    before('Ok(Some(backup.keep(path)))', 'AE-retention'),
])
timer("crates/bae-model/src/project/contents.rs", [
    before('let (bytes, version) = export(doc, theirs)?;\n                    put(&name, &bytes)?;', 'BAE-encode'),
    before('put(&name, &bytes)?;', 'BAE-encoded'),
    before('match container::put_in_place_while(&tmp, path, &still) {', 'BAE-rename'),
])
timer("crates/bae-model/src/project/container.rs", [
    ("impl Write for Out<'_> {", "static DISK_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);\nimpl Write for Out<'_> {"),
    ("match self {\n            Out::New(file) => file.write(buf),\n            Out::End(tail) => tail.write(buf),\n        }",
     """let start = std::time::Instant::now();
        let result=match self {
            Out::New(file) => file.write(buf),
            Out::End(tail) => tail.write(buf),
        };
        DISK_NS.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        result"""),
    before('write_data(&mut zip, tmp, data)?;', 'BAE-data'),
    before('let Out::New(file) = zip.finish()? else {', 'BAE-finish'),
    ("crate::durable::sync_file(&file).map_err(io_err(tmp))",
     stamp("BAE-sync")+'\neprintln!("SAVE BAE write {} ns",DISK_NS.swap(0,std::sync::atomic::Ordering::Relaxed));\ncrate::durable::sync_file(&file).map_err(io_err(tmp))'),
])
