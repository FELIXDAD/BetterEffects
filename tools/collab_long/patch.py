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

file=sync / 'connection.rs'
s=file.read_text()
needle='fn lost(&mut self, e: SyncError, now: Instant) {'
assert needle in s
file.write_text(s.replace(needle,needle+'\n        eprintln!("LOST {:?} {:?}",self.config.client, e);'))
