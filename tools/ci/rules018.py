"""Run both frozen decision tests against the isolated production functions."""
from pathlib import Path
import os, subprocess as sp, sys, shutil
kit = Path(__file__).resolve().parent
destination = kit.parent / 'sizes' / 'permissions'
destination.mkdir(parents=True, exist_ok=True)
baseline, alternative = sys.argv[1:]
def section(commit, path, start, end):
    text = sp.check_output(['git', 'show', commit + ':' + path], text=True,encoding='utf-8')
    return text[text.index(start):text.index(end,text.index(start)) if end else len(text)]
panel = 'crates/bae-script/src/panel.rs'
storage = 'apps/bae/src/shell/cep_views/web/storage.rs'
original = section(baseline, panel, 'pub fn classify(', '// Nested structs')
original += section(baseline, storage, 'fn safe_name(', 'pub(super) fn save')
original = original.replace('fn safe_name(', 'pub fn safe_name(')
candidate = section(alternative, panel, 'macro_rules! panel_commands', '// Nested structs')
candidate += section(alternative, storage, 'static BLOCKED_SUFFIXES:', 'pub(super) fn save')
candidate += '#[test]\n' + section(alternative, 'crates/bae-script/src/panel/tests.rs',
                                      'fn panel_command_decisions_and_messages_match_the_snapshot', None)
candidate += '#[test]\n' + section(alternative, storage, 'fn panel_suffix_lookup_matches_the_original_blocklist',
                                      '    #[test]\n    fn panel_save_refuses_executables')
shutil.copyfile('crates/bae-script/src/panel/permissions.tsv',kit/'permissions.tsv')
check = r'''
#[test]
fn old_new_and_fixture_agree() {
    let (mut allow, mut deny) = (0, 0);
    for line in include_str!("permissions.tsv").lines() {
        let (id, value) = line.split_once('\t').unwrap();
        let wanted = match value {
            "Ok" => { allow += 1; Ok(()) }
            reason => { deny += 1; Err(reason) }
        };
        assert_eq!(old::classify(id), Some(wanted), "{id}");
        assert_eq!(classify(id), Some(wanted), "{id}");
        for variation in [id.to_ascii_uppercase(), format!("{id} "), format!("{id}.unknown"), format!("{id}\0")] {
            assert_eq!(old::classify(&variation), None);
            assert_eq!(classify(&variation), None);
        }
    }
    assert_eq!((allow, deny), (113, 87));
    for id in ["", "script", "layer.unknown", "user.command"] {
        assert_eq!(old::classify(id), None);
        assert_eq!(classify(id), None);
    }
    assert_eq!(BLOCKED_SUFFIXES.len(), 45);
    for ext in BLOCKED_SUFFIXES {
        for name in [format!("a.{ext}"), format!("b.{}. ", ext.to_ascii_uppercase()),
                     format!("a.{ext}.png"), format!("a.{ext}x"), format!("a:{ext}")] {
            let path = Path::new(&name);
            assert_eq!(old::safe_name(path), safe_name(path), "{name}");
        }
    }
}
'''
source = 'use std::path::Path;\nmod old {\nuse super::*;\n'+original+'\n}\n'+candidate+check
(kit/'decisions.rs').write_text(source, encoding='utf-8')
if os.name == 'nt':
    exe = kit/'compare.exe'
    sp.run(['rustc','--edition=2024','--test',kit/'decisions.rs','-o',exe],check=True)
    tested = sp.check_output([exe],text=True)
    assert '3 passed; 0 failed' in tested
    (destination/'decisions.log').write_text(tested)
    print(tested)
