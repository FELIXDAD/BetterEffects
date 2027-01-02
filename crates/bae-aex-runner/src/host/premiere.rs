//! Memory Manager v4, available to effects in AE 26.2.1 even outside Premiere.
//! Slot order and types follow the public premiere-sys 0.4.0 ABI. The cache
//! calls AE declines must not claim ownership of a plug-in's memory.

use super::{ae, c_void, host_dispose_handle};
use std::collections::BTreeMap;
use std::sync::Mutex;

pub(crate) const NAME: &[u8] = b"Premiere Memory Manager Suite\0";
type Ptr = *mut c_void;
type Handle = ae::PF_Handle;
type Purge = Option<unsafe extern "C" fn(Ptr, u32)>;

// Keep the interface inventory in the same order as the table the effect sees.
macro_rules! table {
    ($($slot:ident: $signature:ty = $callback:ident),+ $(,)?) => {
        #[repr(C)]
        #[allow(non_snake_case)]
        #[derive(Clone, Copy)]
        pub(super) struct Memory { $($slot: $signature),+ }
        pub(super) static SUITE: Memory = Memory { $($slot: $callback),+ };
        #[cfg(test)]
        pub(crate) const NAMES: &[&str] = &[$(stringify!($slot)),+];
    };
}

table! {
    ReserveMemory: extern "C" fn(u32, u32) -> i32 = reserve,
    GetMemoryManagerSize: extern "C" fn(*mut u64) -> i32 = budget,
    AddBlock: extern "C" fn(u64, Purge, Ptr, *mut u32) -> i32 = add,
    TouchBlock: extern "C" fn(u32) -> i32 = unavailable,
    RemoveBlock: extern "C" fn(u32) -> i32 = unavailable,
    NewPtrClear: extern "C" fn(u32) -> Ptr = allocate,
    NewPtr: extern "C" fn(u32) -> Ptr = allocate,
    GetPtrSize: extern "C" fn(Ptr) -> u32 = size,
    SetPtrSize: unsafe extern "C" fn(*mut Ptr, u32) = resize,
    NewHandle: extern "C" fn(u32) -> Handle = handle,
    NewHandleClear: extern "C" fn(u32) -> Handle = handle,
    PrDisposePtr: unsafe extern "C" fn(Ptr) = dispose,
    DisposeHandle: unsafe extern "C" fn(Handle) = host_dispose_handle,
    SetHandleSize: unsafe extern "C" fn(Handle, u32) -> i16 = change,
    GetHandleSize: unsafe extern "C" fn(Handle) -> u32 = count,
    AdjustReservedMemorySize: extern "C" fn(u32, i64) -> i32 = adjust,
}

// AE's ReserveMemory, GetMemoryManagerSize and AddBlock returned
// suiteError_NotImplemented, leaving both output slots untouched.
const UNSUPPORTED: i32 = i32::MIN + 4;
extern "C" fn reserve(_: u32, _: u32) -> i32 {
    UNSUPPORTED
}
extern "C" fn budget(_: *mut u64) -> i32 {
    UNSUPPORTED
}
extern "C" fn add(_: u64, _: Purge, _: Ptr, _: *mut u32) -> i32 {
    UNSUPPORTED
}
extern "C" fn unavailable(_: u32) -> i32 {
    UNSUPPORTED
}
extern "C" fn adjust(_: u32, _: i64) -> i32 {
    UNSUPPORTED
}

// Unlike a handle, a pointer carries no size. Only resize or free memory
// allocated here. A foreign address must never reach the allocator.
static SIZES: Mutex<BTreeMap<usize, u32>> = Mutex::new(BTreeMap::new());

extern "C" fn allocate(bytes: u32) -> Ptr {
    let Some(block) = super::zeroed(bytes as usize) else {
        return std::ptr::null_mut();
    };
    let p = super::into_data(block);
    if !p.is_null() {
        SIZES.lock().unwrap().insert(p as usize, bytes);
    }
    p
}

extern "C" fn size(p: Ptr) -> u32 {
    SIZES
        .lock()
        .unwrap()
        .get(&(p as usize))
        .copied()
        .unwrap_or(0)
}

unsafe extern "C" fn dispose(p: Ptr) {
    if let Some(size) = SIZES.lock().unwrap().remove(&(p as usize)) {
        // SAFETY: this live allocation came from into_data with this length.
        unsafe { super::free_data(p, size as usize) };
    }
}

unsafe extern "C" fn resize(slot: *mut Ptr, bytes: u32) {
    // SAFETY: the caller passes a writable pointer slot or null.
    let Some(slot) = (unsafe { slot.as_mut() }) else {
        return;
    };
    let old = *slot;
    let before = size(old);
    // SetPtrSize only resizes an existing allocation. Leave null and foreign slots alone.
    if before == 0 || bytes == before {
        return;
    }
    let new = allocate(bytes);
    if bytes != 0 && new.is_null() {
        return;
    }
    // SAFETY: the caller owns the old allocation exclusively until this call
    // returns. Both allocations contain at least the prefix copied here.
    unsafe {
        if before.min(bytes) != 0 {
            std::ptr::copy_nonoverlapping(old.cast::<u8>(), new.cast(), before.min(bytes) as usize);
        }
        dispose(old);
    }
    *slot = new;
}

extern "C" fn handle(bytes: u32) -> Handle {
    super::new_handle(bytes as usize)
}

unsafe extern "C" fn change(mut h: Handle, bytes: u32) -> i16 {
    // SAFETY: the slot is local. The host checks ownership and keeps the master pointer.
    unsafe { super::host_resize_handle(u64::from(bytes), &mut h) as i16 }
}

unsafe extern "C" fn count(h: Handle) -> u32 {
    // SAFETY: the host checks ownership before reading the size.
    unsafe { super::host_get_handle_size(h) as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premiere_memory_v4_preserves_allocations_and_declines_cache_requests_as_in_ae() {
        assert_eq!(size_of::<Memory>(), 16 * size_of::<usize>());
        let mut table = std::ptr::null();
        let name = NAME.as_ptr().cast();
        // SAFETY: AcquireSuite returns the host's v4 table. Only read and write
        // within our allocation and return it through its matching disposal slot.
        unsafe {
            assert_eq!(crate::host::acquire_suite(name, 4, &mut table), 0);
            assert!(!table.is_null());
            let s = &*table.cast::<Memory>();
            let (mut capacity, mut id) = (u64::MAX, u32::MAX);
            assert_eq!((s.GetMemoryManagerSize)(&mut capacity), -2147483644);
            assert_eq!((s.ReserveMemory)(1, 1024), -2147483644);
            assert_eq!(
                (s.AddBlock)(37, None, std::ptr::null_mut(), &mut id),
                -2147483644
            );
            assert_eq!((capacity, id), (u64::MAX, u32::MAX));

            assert_eq!((s.TouchBlock)(id), UNSUPPORTED);
            assert_eq!((s.RemoveBlock)(id), UNSUPPORTED);
            assert_eq!((s.AdjustReservedMemorySize)(1, -64), UNSUPPORTED);

            let mut empty = std::ptr::null_mut();
            (s.SetPtrSize)(&mut empty, 3);
            assert!(empty.is_null());
            let ordinary = (s.NewPtr)(13);
            assert_eq!((s.GetPtrSize)(ordinary), 13);
            (s.PrDisposePtr)(ordinary);
            let mut p = (s.NewPtrClear)(37);
            assert!(!p.is_null());
            assert_eq!((s.GetPtrSize)(p), 37);
            assert_eq!(std::slice::from_raw_parts(p.cast::<u8>(), 37), [0; 37]);
            p.cast::<u8>().write(17);
            for n in [79, 3] {
                (s.SetPtrSize)(&mut p, n);
                assert_eq!((s.GetPtrSize)(p), n);
                assert_eq!(*p.cast::<u8>(), 17);
            }
            (s.PrDisposePtr)(p);
            let mut other = std::ptr::from_mut(&mut id).cast();
            (s.SetPtrSize)(&mut other, 256);
            (s.PrDisposePtr)(other);
            assert_eq!(other, std::ptr::from_mut(&mut id).cast());

            let ordinary = (s.NewHandle)(13);
            assert_eq!((s.GetHandleSize)(ordinary), 13);
            (s.DisposeHandle)(ordinary);
            let h = (s.NewHandleClear)(11);
            assert!(!h.is_null() && !(*h).is_null());
            assert_eq!(*(*h).cast::<u8>(), 0);
            (*h).cast::<u8>().write(27);
            for n in [41, 5] {
                assert_eq!((s.SetHandleSize)(h, n), 0);
                assert_eq!((s.GetHandleSize)(h), n);
                assert_eq!(*(*h).cast::<u8>(), 27);
            }
            (s.DisposeHandle)(h);
            assert_eq!(crate::host::release_suite(name, 4), 0);
        }
    }
}
