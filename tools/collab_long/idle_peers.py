"""Only the second writer uses a different mount of the shared directory."""
from pathlib import Path
p=Path('crates/bae-sync/src/dir.rs')
s=p.read_text()
a=s.index('    fn slow_writer(')
b=s.index('    fn a_lost_compaction_request_is_asked_again_once',a)
fragment=s[a:b]
needle='let mut peer = transport(tmp.path(), "b", quick());'
assert fragment.count(needle)==2
fragment=fragment.replace(needle,'''let alternate = PathBuf::from(std::env::var_os("SMB_MOUNTS").unwrap()).join("1").join(tmp.path().file_name().unwrap());
        let mut peer = transport(&alternate, "b", quick());''')
p.write_text(s[:a]+fragment+s[b:])
