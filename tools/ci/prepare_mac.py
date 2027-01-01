"""Only applied to the temporary check branch on an isolated Actions Mac."""
from pathlib import Path
src=Path('tools/windows/seal_mac.swift')
p=src.read_text()
a="default: exit(2)"
assert p.count(a)==1
src.write_text(p.replace(a,Path('tools/ci/cases.swift').read_text()+a))
src=Path('crates/bae-ui-motion/src')
for file,stmt,name in [
 ('viewer/mod.rs','let steps = scroll.notches(*unit, amount, *phase, i.time);','viewer'),
 ('timeline/wheel.rs','let steps = target.scroll.notches(*unit, delta.y, *phase, now);','time')]:
    p=src/file
    s=p.read_text()
    assert s.count(stmt)==1
    trace='eprintln!("EVENT '+name+' {unit:?} {phase:?} dy={} steps={steps} cmd={} alt={}", delta.y, modifiers.command, modifiers.alt);'
    p.write_text(s.replace(stmt,stmt+'\n'+trace))
p=Path('apps/bae/src/shell/mac_panels.m')
s=p.read_text()
anchor='    return toggle.state == NSControlStateValueOn ?'
assert s.count(anchor)==1
s=s.replace(anchor,'    fprintf(stderr, "SAVED name=%s file=%s\\n", name.stringValue.UTF8String, panel.URL.lastPathComponent.UTF8String);\n'+anchor)
anchor='    if (result != NSModalResponseOK || !panel.URL.path) return nil;\n    fprintf(stderr, "SAVED'
assert s.count(anchor)==1
s=s.replace(anchor,'    fprintf(stderr, "LOCATION %s checked=%d enabled=%d name=%s\\n", panel.directoryURL.lastPathComponent.UTF8String, (int)toggle.state, (int)name.enabled, name.stringValue.UTF8String);\n'+anchor)
p.write_text(s)
