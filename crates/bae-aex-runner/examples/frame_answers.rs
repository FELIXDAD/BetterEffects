//! Read-only general plug-in. Run the menu command once on a 12 by 9 line chart.
//! No idle hook, project edits, screen reads or calls during discovery.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

use after_effects_sys as ae;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, Ordering};

type E = ae::A_Err;
type Render = ae::AEGP_RenderSuite5;
static BASIC: AtomicPtr<ae::SPBasicSuite> = AtomicPtr::new(null_mut());
static OWNER: AtomicI32 = AtomicI32::new(0);
static MENU: AtomicI32 = AtomicI32::new(0);
static SEQUENCE: AtomicU32 = AtomicU32::new(1);

fn record(step: &str, err: E, what: &str) {
    let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let at = std::thread::current().id();
    log::note("frame", step, "command", err, &format!("{n} {at:?} {what}"));
}

struct Table<T> {
    name: &'static [u8],
    version: i32,
    table: *const T,
}

impl<T> std::ops::Deref for Table<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: acquired with the matching table type, released on drop.
        unsafe { &*self.table }
    }
}

impl<T> Drop for Table<T> {
    fn drop(&mut self) {
        // SAFETY: this is the pair used for the successful acquisition.
        unsafe {
            let b = &*BASIC.load(Ordering::Acquire);
            if let Some(release) = b.ReleaseSuite {
                release(self.name.as_ptr().cast(), self.version);
            }
        }
    }
}

/// # Safety
/// The name and version identify the table T. The host still owns its basic suite.
unsafe fn get<T>(name: &'static [u8], version: i32) -> Option<Table<T>> {
    let mut at = null();
    // SAFETY: as above. Write the address into a local.
    unsafe {
        let b = BASIC.load(Ordering::Acquire).as_ref()?;
        let e = b.AcquireSuite?(name.as_ptr().cast(), version, &mut at);
        if e != 0 || at.is_null() {
            record("acquire", e, &String::from_utf8_lossy(name));
            return None;
        }
    }
    Some(Table {
        name,
        version,
        table: at.cast(),
    })
}

fn rows(bytes: &[u8], stride: usize, count: usize) -> String {
    if stride < 4 || !(1..=9).contains(&count) {
        return String::new();
    }
    let mut out = String::new();
    for row in bytes.chunks(stride).take(count) {
        if let Some(pixel) = row.get(..4) {
            out.push_str(&format!(" {pixel:02x?}"));
        }
    }
    out
}

unsafe extern "C" fn cancel_now(context: *mut std::ffi::c_void, flag: *mut ae::A_Boolean) -> E {
    // SAFETY: the count lives on our stack for the whole synchronous request.
    // The host gives the callback a writable flag for each poll.
    unsafe {
        if let Some(count) = context.cast::<AtomicU32>().as_ref() {
            count.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(flag) = flag.as_mut() {
            *flag = 1;
        }
    }
    0
}

/// # Safety
/// A successful 8-bit checkout of the test composition.
unsafe fn describe(
    r: &Render,
    w: &ae::AEGP_WorldSuite3,
    receipt: ae::AEGP_FrameReceiptH,
) -> String {
    let mut world = null_mut();
    let mut text = String::new();
    // SAFETY: the suite, output records and receipt are live throughout this function.
    unsafe {
        let mut region: ae::A_LRect = std::mem::zeroed();
        let mut pf: ae::PF_EffectWorld = std::mem::zeroed();
        if r.AEGP_GetReceiptWorld.unwrap()(receipt, &mut world) != 0 || world.is_null() {
            return "no world".into();
        }
        let e = r.AEGP_GetRenderedRegion.unwrap()(receipt, &mut region);
        text.push_str(&format!(
            "region={e} {},{},{},{}",
            region.left, region.top, region.right, region.bottom
        ));
        if w.AEGP_FillOutPFEffectWorld.unwrap()(world, &mut pf) == 0
            && (1..=12).contains(&pf.width)
            && (1..=9).contains(&pf.height)
            && !pf.data.is_null()
            && (pf.width * 4..=65536).contains(&pf.rowbytes)
        {
            let stride = pf.rowbytes as usize;
            let height = pf.height as usize;
            let len = (height - 1) * stride + 4;
            let bytes = std::slice::from_raw_parts(pf.data.cast::<u8>(), len);
            text.push_str(&format!(
                " {}x{} ARGB{}",
                pf.width,
                height,
                rows(bytes, stride, height)
            ));
        }
    }
    text
}

unsafe fn fields(item: ae::AEGP_ItemH, r: &Render) -> Option<()> {
    // SAFETY: acquired the documented render and world suites. The host owns the active item.
    unsafe {
        let o = get::<ae::AEGP_RenderOptionsSuite4>(
            ae::kAEGPRenderOptionsSuite,
            ae::kAEGPRenderOptionsSuiteVersion4 as _,
        )?;
        let w = get::<ae::AEGP_WorldSuite3>(ae::kAEGPWorldSuite, ae::kAEGPWorldSuiteVersion3 as _)?;
        let mut h = null_mut();
        let e = o.AEGP_NewFromItem?(OWNER.load(Ordering::Acquire) as _, item, &mut h);
        if e != 0 || h.is_null() {
            record("options", e, "none");
            return None;
        }
        let roi = ae::A_LRect {
            left: 0,
            top: 3,
            right: 12,
            bottom: 9,
        };
        for down in [1, 2] {
            for field in [ae::PF_Field_FRAME, ae::PF_Field_UPPER, ae::PF_Field_LOWER] {
                let mut receipt = null_mut();
                let mut e = o.AEGP_SetWorldType.unwrap()(h, ae::AEGP_WorldType_8 as _);
                e |= o.AEGP_SetTime.unwrap()(h, ae::A_Time { value: 0, scale: 1 });
                e |= o.AEGP_SetDownsampleFactor.unwrap()(h, down, down);
                e |= o.AEGP_SetFieldRender.unwrap()(h, field as _);
                if down == 2 {
                    e |= o.AEGP_SetRegionOfInterest.unwrap()(h, &roi);
                }
                if e == 0 {
                    e = r.AEGP_RenderAndCheckoutFrame.unwrap()(h, None, null_mut(), &mut receipt);
                }
                let what = if e == 0 && !receipt.is_null() {
                    describe(r, &w, receipt)
                } else {
                    "no frame".into()
                };
                record(&format!("field={field} down={down}"), e, &what);
                if !receipt.is_null() {
                    r.AEGP_CheckinFrame.unwrap()(receipt);
                }
            }
        }
        o.AEGP_Dispose.unwrap()(h);
    }
    Some(())
}

unsafe extern "C" fn ready(
    id: ae::AEGP_AsyncRequestId,
    cancelled: ae::A_Boolean,
    e: E,
    receipt: ae::AEGP_FrameReceiptH,
    _: ae::AEGP_AsyncFrameRequestRefcon,
) -> E {
    record(
        "ready",
        e,
        &format!("id={id} cancelled={cancelled} frame={}", !receipt.is_null()),
    );
    if !receipt.is_null() {
        // SAFETY: the host delivered this receipt to our callback exactly once.
        unsafe {
            if let Some(r) = get::<Render>(ae::kAEGPRenderSuite, ae::kAEGPRenderSuiteVersion5 as _)
            {
                let e = r.AEGP_CheckinFrame.unwrap()(receipt);
                record("checkin", e, &id.to_string());
            }
        }
    }
    0
}

unsafe fn observe() -> Option<()> {
    // SAFETY: only use handles supplied for this command. No project edits.
    unsafe {
        let items =
            get::<ae::AEGP_ItemSuite9>(ae::kAEGPItemSuite, ae::kAEGPItemSuiteVersion9 as _)?;
        let comps =
            get::<ae::AEGP_CompSuite12>(ae::kAEGPCompSuite, ae::kAEGPCompSuiteVersion12 as _)?;
        let mut item = null_mut();
        let mut comp = null_mut();
        let (mut width, mut height) = (0, 0);
        if items.AEGP_GetActiveItem?(&mut item) != 0
            || item.is_null()
            || items.AEGP_GetItemDimensions?(item, &mut width, &mut height) != 0
            || (width, height) != (12, 9)
            || comps.AEGP_GetCompFromItem?(item, &mut comp) != 0
            || comp.is_null()
        {
            record("skip", 0, "expected a 12 by 9 composition");
            return None;
        }
        if !log::first("line chart") {
            return None;
        }
        let r = get::<Render>(ae::kAEGPRenderSuite, ae::kAEGPRenderSuiteVersion5 as _)?;
        fields(item, &r)?;
        let layers =
            get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
        let o = get::<ae::AEGP_LayerRenderOptionsSuite2>(
            ae::kAEGPLayerRenderOptionsSuite,
            ae::kAEGPLayerRenderOptionsSuiteVersion2 as _,
        )?;
        let mut layer = null_mut();
        if layers.AEGP_GetCompLayerByIndex?(comp, 0, &mut layer) != 0 || layer.is_null() {
            return None;
        }
        let mut h = null_mut();
        if o.AEGP_NewFromLayer?(OWNER.load(Ordering::Acquire) as _, layer, &mut h) != 0
            || h.is_null()
        {
            return None;
        }
        let mut polls = AtomicU32::new(0);
        let mut picture = null_mut();
        let err = r.AEGP_RenderAndCheckoutLayerFrame.unwrap()(
            h,
            Some(cancel_now),
            (&raw mut polls).cast(),
            &mut picture,
        );
        record(
            "synchronous cancel",
            err,
            &format!(
                "polls={} frame={}",
                polls.load(Ordering::Relaxed),
                !picture.is_null()
            ),
        );
        if !picture.is_null() {
            r.AEGP_CheckinFrame.unwrap()(picture);
        }
        for cancel in [false, true] {
            let mut id = 0;
            let err = r.AEGP_RenderAndCheckoutLayerFrame_Async.unwrap()(
                h,
                Some(ready),
                null_mut(),
                &mut id,
            );
            record("submitted", err, &format!("id={id} cancel={cancel}"));
            if err == 0 && cancel {
                record(
                    "cancel",
                    r.AEGP_CancelAsyncRequest.unwrap()(id),
                    &id.to_string(),
                );
            }
        }
        o.AEGP_Dispose.unwrap()(h);
        record("returned", 0, "options disposed");
    }
    Some(())
}

unsafe extern "C" fn menus(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_UpdateMenuRefcon,
    _: ae::AEGP_WindowType,
) -> E {
    // SAFETY: this command was registered by our entry point.
    unsafe {
        if let Some(c) =
            get::<ae::AEGP_CommandSuite1>(ae::kAEGPCommandSuite, ae::kAEGPCommandSuiteVersion1 as _)
        {
            c.AEGP_EnableCommand.unwrap()(MENU.load(Ordering::Acquire) as _);
        }
    }
    0
}

unsafe extern "C" fn command(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_CommandRefcon,
    command: ae::AEGP_Command,
    _: ae::AEGP_HookPriority,
    _: ae::A_Boolean,
    handled: *mut ae::A_Boolean,
) -> E {
    if command as i32 == MENU.load(Ordering::Acquire) {
        // SAFETY: a live command callback, and its optional result.
        unsafe {
            if let Some(handled) = handled.as_mut() {
                *handled = 1;
            }
            let _ = observe();
        }
    }
    0
}

/// # Safety
/// A host invokes this with its live suite broker and the assigned plug-in ID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    id: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> E {
    BASIC.store(basic, Ordering::Release);
    OWNER.store(id as i32, Ordering::Release);
    // SAFETY: all suite types match the requested versions. Hooks live for the plug-in lifetime.
    unsafe {
        let Some(c) = get::<ae::AEGP_CommandSuite1>(
            ae::kAEGPCommandSuite,
            ae::kAEGPCommandSuiteVersion1 as _,
        ) else {
            return 1;
        };
        let Some(h) = get::<ae::AEGP_RegisterSuite5>(
            ae::kAEGPRegisterSuite,
            ae::kAEGPRegisterSuiteVersion5 as _,
        ) else {
            return 1;
        };
        let mut key = 0;
        let err = c.AEGP_GetUniqueCommand.unwrap()(&mut key);
        if err != 0 {
            return err;
        }
        MENU.store(key as i32, Ordering::Release);
        let err = c.AEGP_InsertMenuCommand.unwrap()(
            key,
            c"BAE 12x9 Frames".as_ptr(),
            ae::AEGP_Menu_WINDOW as _,
            ae::AEGP_MENU_INSERT_SORTED as _,
        );
        if err != 0 {
            return err;
        }
        let err = h.AEGP_RegisterCommandHook.unwrap()(
            id,
            ae::AEGP_HP_BeforeAE as _,
            key,
            Some(command),
            null_mut(),
        );
        if err != 0 {
            return err;
        }
        h.AEGP_RegisterUpdateMenuHook.unwrap()(id, Some(menus), null_mut())
    }
}

#[test]
fn the_line_chart_reads_argb_once_per_row_and_skips_padding() {
    let bytes = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
    assert_eq!(rows(&bytes, 8, 2), " [01, 02, 03, 04] [05, 06, 07, 08]");
    assert!(rows(&bytes, 8, 10).is_empty());
}
