from pathlib import Path
import sys
if sys.argv[1]=='both':
    f=Path('crates/bae-render/src/export.rs')
    s=f.read_text()
    i=s.index('renderer.set_continuous(true);',s.index('pub fn export_frames('))
    f.write_text(s[:i]+'let _export = crate::effect::enter_export();\n    '+s[i:])
p=Path('crates/bae-aex/src/effect.rs')
s=p.read_text()
i=s.rindex('timing!(',0,s.index('"{}: frame at {} s rendered ahead:'))
p.write_text(s[:i]+'eprintln!("AHEAD {} {}",params.effect.path.as_str(),params.comp_time.as_seconds());\n            '+s[i:])
