"""Instrument only the temporary runner checkout. Fail if the sync loop changes."""
from pathlib import Path
import shutil
root = Path(__file__).parent
sync = Path("crates/bae-sync/src")
shell = Path("apps/bae/src")
for mod, parent in [("endurance", shell / "document"), ("endurance_net", sync)]:
    shutil.copyfile(root / (mod + ".rs"), parent / (mod + ".rs"))
with (sync / "lib.rs").open("a") as out:
    out.write("\npub mod endurance_net;\n")
with (shell / "document.rs").open("a") as out:
    out.write("\n#[cfg(test)] mod endurance;\n")
file = sync / "threaded.rs"
text = file.read_text()
for old, new in [
    ("let mut notes = NotesCopier { seen: 0 };", "let mut route = crate::endurance_net::Link::new::<T>();\n    let mut notes = NotesCopier { seen: 0 };"),
    ("Out::Msg(m, _) => inner.send(m),", "Out::Msg(m, _) => route.send(&mut inner,m),"),
    ("=> inner.send(Message::Snapshot { doc, version, data }),", "=> route.send(&mut inner,Message::Snapshot { doc, version, data }),"),
    ("let r = inner.recv();", "let r = route.recv(&mut inner);"),
    ("let live = dir.start_live(wake.clone())?;", "let live = if crate::endurance_net::shaped() {None} else {Some(dir.start_live(wake.clone())?)};"),
    ("transport.live = Some(live);", "transport.live = live;"),
]:
    assert text.count(old) == 1, old
    text = text.replace(old, new)
file.write_text(text)

# Expose the real decoded per-client receipt, not a local dirty flag.
def insert_once(path, old, new):
    s = path.read_text()
    assert s.count(old) == 1, (path, old)
    path.write_text(s.replace(old, new))
insert_once(sync / "history/retention.rs", "pub(super) fn readers(", "pub fn readers(")
# Only record success after the compacted root has replaced the sender's log.
file = sync / "dir.rs"
insert_once(file, "if replaced {\n            self.stats.compactions += 1;", """if replaced {
            self.stats.compactions += 1;
            crate::endurance_net::root_outcome(self.client.as_str(), doc, "replaced", record.len());""")
insert_once(file, "if self.unsplittable.insert(doc.clone()) {", """crate::endurance_net::root_outcome(self.client.as_str(), doc, "oversize", 0);
                if self.unsplittable.insert(doc.clone()) {""")
insert_once(file, "self.awaited.remove(doc);\n            return true;\n        }\n        // A repair replaces", """self.awaited.remove(doc);
            crate::endurance_net::root_outcome(self.client.as_str(), doc, "capped", 0);
            return true;
        }
        // A repair replaces""")
insert_once(sync / "threaded.rs", '    if let Message::Snapshot { doc, version, data } = &msg {', '''    if std::env::var_os("PREVIOUS").is_some() {return (msg.in_small_blocks(|doc| held.get(doc).cloned()),None);}
    if let Message::Snapshot { doc, version, data } = &msg {''')
