from pathlib import Path
import sys
def fixture(container,marker,name):
    f=Path(container)
    before=f.read_text()
    assert before.count(marker)==1
    f.write_text(before.replace(marker,marker+"\n"+Path(".github/"+name+".rs").read_text()+"\n"))
if sys.argv[1]=="sprites":
    fixture("crates/bae-aex-runner/src/host.rs","pub(crate) mod tests {","check-sprite-world")
    fixture("crates/bae-aex-runner/src/aegp/layers.rs","pub(super) mod tests {","check-sprite-source")
else:
    host=Path("crates/bae-aex-host/src/binary.rs")
    fixture(host,"pub(crate) mod tests {","check-names")
    if sys.argv[1]=="old":
        old=host.read_text()
        assert old.count('decode(code_page::ansi(), bytes)')==1
        host.write_text(old.replace('decode(code_page::ansi(), bytes)','decode(65001, bytes)'))
    else:
        platform=Path('crates/bae-platform/src/code_page.rs')
        src=platform.read_text()
        old="ansi(),\n        windows_sys::Win32::Globalization::LOCALE_SYSTEM_DEFAULT,"
        assert src.count(old)==1
        platform.write_text(src.replace(old,"65001, 0x0804,"))
