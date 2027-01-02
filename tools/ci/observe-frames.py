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
# Toggle only in this throw-away checkout. Same GPU, same golden images and order.
edit('lib.rs','  pub static SHARED:', '''  pub static PREVIOUS:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
  pub fn previous()->bool { PREVIOUS.load(std::sync::atomic::Ordering::Relaxed) }
  pub static SHARED:''')
edit('library.rs', '    if faults.count() != 0 {\n        tracing::warn!("discarding incomplete footage after a GPU error");', '''    let bad = if crate::check_counts::previous() { faults.any() } else { faults.count()!=0 };
    if bad {
        eprintln!("GPU reported a failed media transfer");
        tracing::warn!("discarding incomplete footage after a GPU error");''')
edit('library.rs', '    whole(|| source.decode_gpu(&FrameRequest { index, ..*request }, gpu))', '''    if crate::check_counts::previous() { return source.decode_gpu(&FrameRequest{index,..*request},gpu); }
    whole(|| source.decode_gpu(&FrameRequest { index, ..*request }, gpu))''')
edit('../../bae-render/src/footage.rs','if reading.is_some() || super::PLAYBACK.with_borrow(Option::is_some) =>','if !bae_media::check_counts::previous() && (reading.is_some() || super::PLAYBACK.with_borrow(Option::is_some)) =>')
if sys.platform=='win32':
 edit('media_foundation/mod.rs','fn corrupt(sample: &IMFSample) -> bool {','''fn corrupt(sample: &IMFSample) -> bool {
    if crate::check_counts::previous() {return false;}''')
 edit('media_foundation/mod.rs','        self.retry_earlier = true;', '''        eprintln!("MF corrupt sample at {pts}");
        self.retry_earlier = true;''')
 edit('media_foundation/mod.rs','''        || desc.MipLevels != 1
        || index >= desc.ArraySize
        || desc.SampleDesc.Count != 1''', '''        || (!crate::check_counts::previous() && (desc.MipLevels != 1
        || index >= desc.ArraySize
        || desc.SampleDesc.Count != 1))''')
