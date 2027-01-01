from pathlib import Path
src=Path('apps/bae/src/document.rs')
with src.open('a') as f:f.write('\n#[cfg(test)] mod endurance;\n')
src.with_suffix('').joinpath('endurance.rs').write_text(Path(__file__).with_name('endurance.rs').read_text())
