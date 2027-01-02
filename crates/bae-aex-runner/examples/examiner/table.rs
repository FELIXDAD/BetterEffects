//! A test plug-in borrows each table only for its current callback.
use super::{ae, log};
use std::ffi::CStr;
use std::ptr::null;

pub(super) struct Suite<'a, T> {
    basic: &'a ae::SPBasicSuite,
    name: &'static CStr,
    version: i32,
    pub(super) table: &'a T,
}

impl<T> Drop for Suite<'_, T> {
    fn drop(&mut self) {
        // SAFETY: this is the acquisition made below, still in its callback.
        unsafe {
            self.basic.ReleaseSuite.unwrap()(self.name.as_ptr(), self.version);
        }
    }
}

pub(super) unsafe fn acquire<'a, T>(
    basic: &'a ae::SPBasicSuite,
    name: &'static CStr,
    version: i32,
) -> Option<Suite<'a, T>> {
    let mut ptr = null();
    // SAFETY: the caller selects T for this exact suite and version.
    unsafe {
        let err = basic.AcquireSuite?(name.as_ptr(), version, &mut ptr);
        log::note(
            "AcquireSuite",
            name.to_str().ok()?,
            &version.to_string(),
            err as i32,
            "",
        );
        if err != 0 {
            return None;
        }
        Some(Suite {
            basic,
            name,
            version,
            table: ptr.cast::<T>().as_ref()?,
        })
    }
}
