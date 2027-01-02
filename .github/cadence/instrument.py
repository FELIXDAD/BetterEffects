"""Instrument only the temporary, detached CI source. No app fork or release binaries."""
from pathlib import Path
import sys, subprocess
dir=Path(__file__).resolve().parent
def read(name): return (dir/name).read_text(encoding="utf-8").rstrip()
rev=sys.argv[1] if len(sys.argv)>1 else None
def edit(path,*pairs):
    p=Path(path)
    text=subprocess.check_output(['git','show',rev+':'+path]).decode() if rev else p.read_text(encoding="utf-8")
    for a,b in pairs:
        assert text.count(a)==1,(path,a[:42],text.count(a))
        text=text.replace(a,b)
    if not rev: p.write_bytes(text.encode())
root='vendor/wgpu-hal/src/'
if not rev: Path(root+'cadence.rs').write_bytes((dir/'cadence.rs').read_bytes())
edit(root+'lib.rs',('extern crate std;', 'extern crate std;\n#[cfg(any(metal,dx12))]\npub mod cadence;'))
metal="""            let marker = crate::cadence::take();
            if marker != 0 {
                let callback = block2::RcBlock::new(move |presented: core::ptr::NonNull<ProtocolObject<dyn MTLDrawable>>| {
                    let t: f64 = unsafe { objc2::msg_send![presented.as_ref(), presentedTime] };
                    crate::cadence::record(2, marker, (t * 1.0e9) as u64,0,0,0);
                });
                unsafe { texture.drawable.addPresentedHandler(block2::RcBlock::as_ptr(&callback)) };
            }"""
anchor='            if !texture.present_with_transaction {'
edit(root+'metal/mod.rs',(anchor,metal+'\n'+anchor))
anchor='            .into_device_result("Present")?;'
edit(root+'dx12/mod.rs',(anchor,anchor+"""
        let marker = crate::cadence::take();
        if marker != 0 {
            crate::cadence::dxgi(&sc.raw,marker);
        }"""))
a='        let mut input = view.egui_state.take_egui_input(&view.window);'
b="""                frame.present();
                drew = before.elapsed();
                if let Some(session) = session {
                    session.lock().frame_presented(Instant::now());
                }"""
edit("apps/bae/src/shell/mod.rs",(a,a+'\n'+read('input.rs')),(b,read("present.rs")))
