from pathlib import Path
import subprocess as sp
for path,test,at in [
    ('crates/bae-aex-runner/src/host.rs','red-collect.rs','pub(crate) mod tests {\n    use super::*;\n'),
    ('crates/bae-aex/src/effect/moments.rs','red-moments.rs','mod tests {\n    use super::*;\n'),
]:
    f=Path(path)
    base=f.read_text()
    assert base.count(at)==1
    f.write_text(base.replace(at,at+'\n'+(Path('.github')/test).read_text()))
    sp.run(['rustfmt','--edition','2024','--config','skip_children=true',str(f)],check=True)
