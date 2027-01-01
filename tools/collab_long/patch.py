from pathlib import Path
src = Path('apps/bae/src/document.rs')
with src.open('a') as f:
    f.write('\n#[cfg(test)] mod endurance;\n')
here = Path(__file__).parent
src.with_suffix('').joinpath('endurance.rs').write_text((here/'endurance.rs').read_text() + '\n' + (here/'ordinary.rs').read_text())
session = Path('crates/bae-sync/src/session.rs')
s = session.read_text()
needle = 'pub redundant: u64,'
line = 'a.data = UpdateParts::new(Vec::new());\n                    self.stats.redundant += 1;'
assert s.count(needle) == s.count(line) == 1
s = s.replace(needle, needle+'\n    pub redundant_bytes: u64,')
s = s.replace(line, 'if !retired { self.stats.redundant_bytes += a.data.left() as u64; }\n                    '+line)
session.write_text(s)
