from pathlib import Path
import subprocess as sp
def dup(file,beg,end):
    p=Path(file)
    s=sp.check_output(['git','show','7623d141d53:'+file],text=True)
    s=s[s.index(beg):]
    s=s[:s.index(end)]
    for fn in ['write_blocks_of_snapshot','write_small_blocks','update_of_snapshot','snapshot_as_update','in_small_blocks']:
        s=s.replace(fn,'prev_'+fn)
    c=p.read_text()
    i=c.index(beg)
    p.write_text(c[:i]+s+c[i:])
def export(file,name):
    p=Path(file)
    p.write_text(p.read_text().replace(name+',','prev_'+name+', '+name+',',1))
v='vendor/loro-internal/src/'
dup(v+'oplog/change_store.rs','pub(crate) fn write_small_blocks','fn encode_blocks_in_store')
export(v+'oplog.rs','write_blocks_of_snapshot')
dup(v+'encoding.rs','pub fn update_of_snapshot','/// BAE patch: where the blocks')
dup('crates/bae-model/src/parts.rs','pub fn snapshot_as_update','/// An update of a document')
p=Path('crates/bae-model/src/lib.rs')
p.write_text(p.read_text().replace('small_blocks, snapshot_as_update','small_blocks, prev_snapshot_as_update, snapshot_as_update'))
dup('crates/bae-sync/src/protocol.rs','pub fn in_small_blocks','    /// Decode one message')
p=Path('crates/bae-model/src/parts.rs')
p.write_text(p.read_text().replace('    prev_update_of_snapshot(snapshot','    loro_internal::encoding::prev_update_of_snapshot(snapshot'))
