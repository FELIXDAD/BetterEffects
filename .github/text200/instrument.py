from pathlib import Path
import sys,shutil
root=Path('crates/bae-text')
src=root/'src'
def replace(f, before, after):
    t=f.read_text()
    assert t.count(before)==1,(f,before)
    f.write_text(t.replace(before,after))
replace(Path('crates/bae-render/src/anim.rs'), '\nfn drawn(l: &EvaluatedLayer)', '\npub fn drawn(l: &EvaluatedLayer)')
replace(src/'render.rs', '    fn text_source(&self, content:', '    pub fn text_source(&self, content:')
with (src/'lib.rs').open('a') as f:
    f.write('''
std::thread_local! { static OPS: std::cell::Cell<[usize;4]> = const {std::cell::Cell::new([0;4])}; }
fn mark(index:usize) {let mut data=OPS.get(); data[index]+=1; OPS.set(data);}
pub fn counts()->[usize;4] {OPS.replace([0;4])}
''')
for name,line,index in [('render','if let Some(hit) = self.cache.lock().get(content.hash) {',0),('fonts','if let Some(shaped) = self.shaped.get_mut(&key) {',1),('fonts','let layout = crate::layout::shape_text(self, doc, individual_chars);',2),('layout','let mut builder = lcx.ranged_builder(fcx, &display.text, 1.0, false);',3)]:
    replace(src/(name+'.rs'), line, line+'\n crate::mark('+str(index)+');')
(root/'examples').mkdir(exist_ok=True)
shutil.copyfile(Path(__file__).with_name('text200.rs'),root/'examples'/'text200.rs')
