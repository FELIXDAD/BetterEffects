from pathlib import Path
import sys
fixture=Path(".github/control.rs").read_text(encoding="utf-8")
if sys.argv[1]=="base":
    fixture=fixture.replace("Box::new(|_, _, _|","Box::new(|_, _|")
path=Path("crates/bae-aex-runner/src/host/events.rs")
s=path.read_text(encoding="utf-8")
i=s.index("\n",s.index("pub(super) mod tests {"))+1
path.write_text(s[:i]+fixture+s[i:],encoding="utf-8")
