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
    before('let edited = aep::encode_edits(&prev.bytes, &prev.model, model, effects);', 'AE-update'),
    before('let whole = edited.map_err(|e| e.to_string()).and_then(|bytes| {', 'AE-check-update'),
    before('let bytes = aep::encode(model, effects)?;', 'AE-encode'),
    before('let whole = read.and_then(|back| match back.missing(model, false) {', 'AE-missing'),
    before('// What BAE wrote before 0.2 opens in AE once saved again.', 'AE-mend'),
    before('made.write_luts(path)?;', 'AE-LUTs'),
    before('let backup =\n        aep::save_aep(path, &made.bytes, expected)', 'AE-replace'),
    before('let mut notes = made.notes;', 'AE-saved'),
])
timer("apps/bae/src/document/saving.rs", [
    after('fn prepare_save(&mut self, target: &Path, kind: Kind) -> (Job, Begun) {', 'prepare'),
    before('let points = self.save_points();', 'points'),
    before('let job = Job {\n            contents: self.contents(),', 'contents'),
    before('let begun = Begun {\n            kind,\n            target: target.to_owned(),\n            in_place,', 'begun'),
    before('let result = self.finish_save(begun, result);', 'apply'),
    after('let result = self.finish_save(begun, result);', 'applied'),
])
timer("apps/bae/src/shell/mod.rs", [
    after('fn run_file_command(&mut self, inv: &Invocation) -> Option<files::FileOutcome> {', 'command'),
    before('if outcome == Some(files::FileOutcome::Saving) {', 'dispatch-return'),
    after('self.after_file_command(placed, before.as_deref());', 'after-file'),
    ('if matches!(event, WindowEvent::Focused(true)) {\n            pointer_size::read();',
     'if matches!(event, WindowEvent::CursorMoved { .. }) { ' + stamp("cursor") +
     ' }\nif matches!(event, WindowEvent::Focused(true)) {\n            pointer_size::read();'),
])
