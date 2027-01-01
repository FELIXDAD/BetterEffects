from pathlib import Path
p=Path('apps/bae/src/shell/win_save.rs')
s=p.read_text()
a='self.folder.replace(subfolder(&dialog.cast()?)?);'
assert s.count(a)==1
s=s.replace(a,a+'\n            eprintln!("Output selection {:?}", self.folder.borrow());')
a='let _ = MoveWindow(edit, x, 0, r.right - x, r.bottom, true);'
assert s.count(a)==1
s=s.replace(a,'eprintln!("Indenting by {x} status {:?}", MoveWindow(edit, x, 0, r.right - x, r.bottom, true));')
p.write_text(s)
