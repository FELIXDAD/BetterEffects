//! Minimal host for the examiner. Route through the registered function
//! pointers so a missing callback is visible even if a helper exists.
use super::*;
use std::ffi::c_char;
use std::sync::{LazyLock, Mutex};

type Block = [u8; LENGTH];
type Handle = ae::AEIO_Handle;

static CALLS: Mutex<Option<ae::AEIO_FunctionBlock4>> = Mutex::new(None);

unsafe extern "C" fn register(
    _: i32,
    _: ae::AEGP_IORefcon,
    _: *const ae::AEIO_ModuleInfo,
    calls: *const ae::AEIO_FunctionBlock4,
) -> i32 {
    // SAFETY: copy the stack table before GeneralMain returns.
    *CALLS.lock().unwrap() = Some(unsafe { *calls });
    0
}

unsafe extern "C" fn allocate(
    _: i32,
    _: *const c_char,
    n: ae::AEGP_MemSize,
    _: ae::AEGP_MemFlag,
    out: *mut Handle,
) -> i32 {
    if n as usize != LENGTH {
        return BAD;
    }
    // SAFETY: the caller provided an empty handle slot.
    unsafe { *out = Box::into_raw(Box::new([0u8; LENGTH])).cast() };
    0
}

unsafe extern "C" fn free(h: Handle) -> i32 {
    // SAFETY: this test host only owns blocks created above.
    unsafe { drop(Box::from_raw(h.cast::<Block>())) };
    0
}

unsafe extern "C" fn size(_: Handle, out: *mut ae::AEGP_MemSize) -> i32 {
    // SAFETY: caller provides a writable size.
    unsafe { *out = LENGTH as _ };
    0
}

unsafe extern "C" fn lock(h: Handle, out: *mut *mut c_void) -> i32 {
    // SAFETY: the box stays at the same address until free.
    unsafe { *out = h.cast() };
    0
}

unsafe extern "C" fn unlock(_: Handle) -> i32 {
    0
}

unsafe extern "C" fn get(spec: Spec, out: *mut *mut c_void) -> i32 {
    // SAFETY: this host's spec is a single handle slot.
    unsafe { *out = *spec.cast::<*mut c_void>() };
    0
}

unsafe extern "C" fn set(spec: Spec, h: *mut c_void, old: *mut *mut c_void) -> i32 {
    // SAFETY: spec is a single handle, old receives the displaced value.
    unsafe { *old = spec.cast::<*mut c_void>().replace(h) };
    0
}

unsafe extern "C" fn acquire_suite(
    name: *const c_char,
    version: i32,
    out: *mut *const c_void,
) -> ae::SPErr {
    static REG: LazyLock<ae::AEGP_RegisterSuite5> = LazyLock::new(|| {
        // SAFETY: suite fields are optional callbacks.
        let mut table: ae::AEGP_RegisterSuite5 = unsafe { std::mem::zeroed() };
        table.AEGP_RegisterIO = Some(register);
        table
    });
    static IO: LazyLock<Input> = LazyLock::new(|| {
        // SAFETY: suite fields are optional callbacks.
        let mut table: Input = unsafe { std::mem::zeroed() };
        table.AEGP_GetInSpecOptionsHandle = Some(get);
        table.AEGP_SetInSpecOptionsHandle = Some(set);
        table
    });
    static MEMORY: LazyLock<Memory> = LazyLock::new(|| {
        // SAFETY: suite fields are optional callbacks.
        let mut table: Memory = unsafe { std::mem::zeroed() };
        table.AEGP_NewMemHandle = Some(allocate);
        table.AEGP_FreeMemHandle = Some(free);
        table.AEGP_GetMemHandleSize = Some(size);
        table.AEGP_LockMemHandle = Some(lock);
        table.AEGP_UnlockMemHandle = Some(unlock);
        table
    });
    // SAFETY: the examiner provides a C name and a writable suite slot.
    unsafe {
        *out = match (CStr::from_ptr(name).to_bytes(), version) {
            (b"AEGP Register Suite", 6) => (&raw const *REG).cast(),
            (b"AEGP IO In Suite", 8) => (&raw const *IO).cast(),
            (b"AEGP Memory Suite", 1) => (&raw const *MEMORY).cast(),
            _ => return BAD as _,
        };
    }
    0
}

unsafe extern "C" fn release_suite(_: *const c_char, _: i32) -> ae::SPErr {
    0
}

#[test]
fn the_registered_reader_can_save_and_restore_its_input() {
    // SAFETY: only initialized callbacks are invoked, and each handle belongs
    // to the host above. The live, flat and restored blocks must be distinct.
    unsafe {
        let mut suite: ae::SPBasicSuite = std::mem::zeroed();
        suite.AcquireSuite = Some(acquire_suite);
        suite.ReleaseSuite = Some(release_suite);
        assert_eq!(GeneralMain(&mut suite, 126, 2, 1, null_mut()), 0);
        let calls = CALLS.lock().unwrap().take().unwrap();
        let save = calls
            .AEIO_FlattenOptions
            .expect("missing input save callback");
        let load = calls
            .AEIO_InflateOptions
            .expect("missing input restore callback");
        let mut data = ae::AEIO_BasicData {
            msg_func: None,
            pica_basicP: &mut suite,
            aegp_plug_id: 1,
            aegp_refconPV: null_mut(),
        };
        let original = *b"BAE3red\0grn!blu!";
        let mut live: Handle = Box::into_raw(Box::new(original)).cast();
        let mut flat = null_mut();
        let spec = (&raw mut live).cast();
        assert_eq!(save(&mut data, spec, &mut flat), 0);
        assert!(!flat.is_null() && flat != live);
        assert_eq!(*flat.cast::<Block>(), original);
        *live.cast::<Block>() = [0; LENGTH];
        assert_eq!(load(&mut data, spec, flat), 0);
        assert!(!live.is_null() && live != flat);
        free(flat);
        assert_eq!(*live.cast::<Block>(), original);
        assert_eq!(calls.AEIO_DisposeInSpec.unwrap()(&mut data, spec), 0);
    }
}
