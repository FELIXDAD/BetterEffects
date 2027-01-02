"""Diagnostic-only build. Record delivery paths without starting GUI or scanning extensions."""
from pathlib import Path
import sys
media=Path("crates/bae-media/src")
def edit(f,old,new):
 p=media/f
 s=p.read_text()
 assert s.count(old)==1,(f,old,s.count(old))
 p.write_text(s.replace(old,new))
if sys.platform=="darwin":
 edit('apple/direct.rs','        Ok(DirectDecoder {','''        // Observe the actual VT session, not the capabilities of the adapter.
        {
            use std::ffi::c_void;
            type Obj = *const c_void;
            unsafe extern "C" {
                static kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder: Obj;
                fn VTSessionCopyProperty(session: Obj, key: Obj, allocator: Obj, result: *mut Obj) -> i32;
                fn CFBooleanGetValue(value: Obj) -> u8;
                fn CFRelease(value: Obj);
            }
            let mut answer: Obj=std::ptr::null();
            // SAFETY: the decoder is live, the property has CFBooleanRef type,
            // and the retained result belongs to this caller.
            let used = unsafe {
                let rc=VTSessionCopyProperty(std::ptr::from_ref(&*session).cast(),kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder,std::ptr::null(),&mut answer);
                if rc==0 && !answer.is_null(){
                    let actual=CFBooleanGetValue(answer)!=0;
                    CFRelease(answer);
                    Some(actual)
                } else {None}
            };
            crate::timing::note_decoder(format!("VideoToolbox hardware={used:?}"));
        }
        Ok(DirectDecoder {''')
 edit('apple/direct.rs','    // SAFETY: `frame` is a `Fed` or a `Playback`, both starting with the tag.', '''    if status != 0 { eprintln!("VT status={status}"); }
    // SAFETY: `frame` is a `Fed` or a `Playback`, both starting with the tag.''')
elif sys.platform=='win32':
 edit('media_foundation/mod.rs','        frame.converted(gpu, index);','''        frame.converted(gpu, index);
        crate::check_counts::SHARED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);''')
 edit('media_foundation/mod.rs','        let (texture, slice) = self.preroll.as_mut()?.get(request.index, self.layout)?;', '''        let (texture, slice) = self.preroll.as_mut()?.get(request.index, self.layout)?;
        crate::check_counts::REUSED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);''')
 edit('media_foundation/mod.rs','                self.reader\n                    .SetCurrentPosition', '''                crate::check_counts::SEEKS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                self.reader
                    .SetCurrentPosition''')
with (media/"lib.rs").open("a") as out:
 out.write("""
#[doc(hidden)]
pub mod check_counts {
  use std::sync::atomic::AtomicUsize;
  pub static SHARED:AtomicUsize=AtomicUsize::new(0);
  pub static REUSED:AtomicUsize=AtomicUsize::new(0);
  pub static SEEKS:AtomicUsize=AtomicUsize::new(0);
}
""")
