from pathlib import Path
src=Path('apps/bae/src/document.rs')
with src.open('a') as f:f.write('\n#[cfg(test)] mod endurance;\n')
here=Path(__file__).parent
code=(here/'endurance.rs').read_text()
if 'SEED' in __import__('os').environ:
    code=code.replace('Project::new().save_as(&file).unwrap();', 'assert!(file.is_file());') + (here/'large.rs').read_text()
    relay=here/'relay.py'
    s=relay.read_text().replace("target = int", "offline = False\ntarget = int").replace("    number = next(count)", "    if offline:\n        writer.transport.abort()\n        return\n    number = next(count)")
    s=s.replace("global cuts, closed, impaired","global cuts, closed, impaired, offline")
    s=s.replace("if cmd.strip() == 'cut':", """if cmd.strip() == 'restore':
                offline = False
            if cmd.strip() == 'offline':
                offline = True""")
    s=s.replace("                for i in (0, 1):", "                for i in ():")
    relay.write_text(s)
src.with_suffix('').joinpath('endurance.rs').write_text(code)
