use objc2::{AllocAnyThread, rc::autoreleasepool};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

pub(super) fn icon(ext: &str, side: usize) -> Option<Vec<u8>> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let pixels = |ext: &str| {
            // This API takes a filename extension, including on systems predating UTType.
            #[allow(deprecated)]
            let image = workspace.iconForFileType(&NSString::from_str(ext));
            let mut r = NSRect::new(NSPoint::new(0., 0.), NSSize::new(side as f64, side as f64));
            // SAFETY: the proposal is a live local and AppKit gets no context or hints.
            let cg = unsafe { image.CGImageForProposedRect_context_hints(&mut r, None, None) }?;
            let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
            // SAFETY: no encoder-specific properties are set.
            let data = unsafe {
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }?;
            super::png(&data.to_vec(), side)
        };
        let found = pixels(ext)?;
        (pixels("baeunassigned").as_ref() != Some(&found)).then_some(found)
    })
}
