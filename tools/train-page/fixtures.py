"""Add two probes to a disposable CI checkout after checking the PR unchanged."""
from pathlib import Path
import os

assert os.environ["GITHUB_ACTIONS"]=="true"
source=Path(__file__).parent
update=Path("crates/bae-update/tests/updating.rs")
code=update.read_text()
old='''        run(
            "/usr/bin/codesign",
            &["--force", "--sign", "-", at.to_str().unwrap()],
        );'''
new='''        let page=if version=="0.2.6" {"4096"} else {"16384"};
        run("/usr/bin/codesign", &["--force","--sign","-","--pagesize",page,at.to_str().unwrap()]);
        check_pages(at,page);'''
anchor='    fn image(computer: &Computer, version: &str, behave: &str) -> PathBuf {'
assert code.count(old)==code.count(anchor)==1
update.write_text(code.replace(old,new).replace(anchor,(source/"update.rs").read_text()+"\n"+anchor))
with Path("xtask/src/delta.rs").open("a") as out:
    out.write("\n"+(source/"delta.rs").read_text())
