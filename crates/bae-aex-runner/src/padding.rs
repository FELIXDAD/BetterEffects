//! An independently passed callback table may have a longer prefix in a
//! newer SDK. Keep the ABI of the complete prefix, including reserved fields.
//! Never insert bytes into an inline field of an SDK struct.

#![allow(clippy::unnecessary_cast)] // SDK constants differ on Windows and macOS.

use after_effects_sys as ae;
use std::mem::MaybeUninit;
use std::sync::{Mutex, OnceLock};

/// Extra positions beyond the known prefix, including traced copies.
pub(crate) const EXTRA: usize = 8;
type Tail = unsafe extern "C" fn() -> ae::PF_Err;
pub(crate) type Row = [Tail; EXTRA];

#[repr(C)]
pub(crate) struct Padded<T> {
    pub(crate) real: T,
    tail: Row,
}

// The ABI has no context parameter. Entry points pass just a slot number.
type Origin = (Box<[u8]>, usize);
static ORIGINS: Mutex<Vec<Origin>> = Mutex::new(Vec::new());

#[inline(never)]
fn register(name: &[u8], first: usize) -> &'static Row {
    let mut list = ORIGINS.lock().unwrap_or_else(|e| e.into_inner());
    let index = list.iter().position(|(n, i)| &**n == name && *i == first);
    &ROWS[index.unwrap_or_else(|| {
        if list.len() == ROWS.len() - 1 {
            return list.len(); // Shared overflow row, never attributed to a real table.
        }
        list.push((name.into(), first));
        list.len() - 1
    })]
}

impl<T> Padded<T> {
    pub(crate) fn new(real: T, name: &[u8], row: &OnceLock<&'static Row>) -> Self {
        const { assert!(size_of::<T>().is_multiple_of(size_of::<Tail>())) };
        let tail = row.get_or_init(|| register(name, size_of::<T>() / size_of::<Tail>()));
        Self { real, tail: **tail }
    }

    #[cfg(test)]
    pub(crate) fn check_tail(&self) {
        assert_eq!(std::mem::offset_of!(Self, tail), size_of::<T>());
        for call in [self.tail[0], self.tail[EXTRA - 1]] {
            // SAFETY: the tail has the uniform, argument-free error signature.
            assert_eq!(unsafe { call() }, ae::PF_Err_INVALID_CALLBACK as ae::PF_Err);
        }
    }
}

type Slot = [MaybeUninit<u8>; size_of::<usize>()];
pub(crate) type Table = OnceLock<Box<[MaybeUninit<usize>]>>;

pub(crate) fn slots<T: Copy + Sync>(real: &T) -> &[Slot] {
    const { assert!(size_of::<T>().is_multiple_of(size_of::<Slot>())) };
    const { assert!(align_of::<T>() <= align_of::<usize>()) };
    let len = size_of::<T>() / size_of::<Slot>();
    // SAFETY: packed tables also have byte alignment. No padding bytes are interpreted.
    unsafe { std::slice::from_raw_parts(std::ptr::from_ref(real).cast(), len) }
}

// Keep one allocator and one initializer across all immutable suite types.
#[inline(never)]
pub(crate) fn suite(
    cell: &'static Table,
    name: &[u8],
    prefix: &'static [Slot],
) -> *const std::ffi::c_void {
    cell.get_or_init(|| {
        let tail = register(name, prefix.len());
        let mut table = Box::<[usize]>::new_uninit_slice(prefix.len() + EXTRA);
        // SAFETY: same slot size, byte alignment, and exclusive access to the whole allocation.
        let out: &mut [Slot] =
            unsafe { std::slice::from_raw_parts_mut(table.as_mut_ptr().cast(), table.len()) };
        out[..prefix.len()].copy_from_slice(prefix);
        out[prefix.len()..].copy_from_slice(slots(tail));
        #[cfg(test)]
        record(table.as_ptr().cast(), table.len(), tail.len());
        table
    })
    .as_ptr()
    .cast()
}

// Never read arguments or guess output pointers for an extension slot.
#[inline(never)]
extern "C" fn missing(id: usize) -> ae::PF_Err {
    let slot = {
        let list = ORIGINS.lock().unwrap_or_else(|e| e.into_inner());
        let (name, first) = list
            .get(id / EXTRA)
            .map_or(("其他".as_bytes(), 0), |(n, i)| (&**n, *i));
        let name = String::from_utf8_lossy(name.strip_suffix(b"\0").unwrap_or(name));
        format!("{name} #{}", first + id % EXTRA)
    };
    crate::gaps::once(crate::gaps::Key::Text(slot.clone()), || {
        format!("callback not provided: {slot}")
    });
    ae::PF_Err_INVALID_CALLBACK as ae::PF_Err
}

unsafe extern "C" fn gap<const R: usize, const I: usize>() -> ae::PF_Err {
    missing(R * EXTRA + I)
}

macro_rules! rows {
    (row $r:literal; $($i:literal)*) => { [$(gap::<$r, $i>),*] };
    ($($r:literal)*) => { [$(rows!(row $r; 0 1 2 3 4 5 6 7)),*] };
}
static ROWS: [Row; 65] = rows!(
     0  1  2  3  4  5  6  7  8  9 10 11 12 13 14 15
    16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
    32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47
    48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63 64
);

macro_rules! pad {
    ($name:expr, $real:expr) => {{
        static ROW: std::sync::OnceLock<&$crate::padding::Row> = std::sync::OnceLock::new();
        $crate::padding::Padded::new($real, $name, &ROW)
    }};
}

// One stable address per suite, including for tables built lazily.
macro_rules! padded_suite {
    ($name:expr, $real:expr) => {{
        static TABLE: $crate::padding::Table = std::sync::OnceLock::new();
        $crate::padding::suite(&TABLE, $name, $crate::padding::slots(&$real))
    }};
}

// Record counts at allocation. Never scan past an unpadded table for a sentinel.
#[cfg(test)]
static TAILS: std::sync::Mutex<Vec<(usize, usize, usize)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn record(table: *const std::ffi::c_void, total: usize, tail: usize) {
    TAILS.lock().unwrap().push((table as usize, total, tail));
}

#[test]
fn all_host_tables_have_extension_slots() {
    const { assert!(EXTRA >= 8) };
    crate::host::check_direct_callbacks();
    for &(name, versions) in crate::ae_suites::SUITES {
        for &version in versions {
            let table = crate::host::given(name, version).expect("a suite AE gives");
            let tails = TAILS.lock().unwrap();
            let entry = tails.iter().find(|t| t.0 == table as usize);
            let (_, total, tail) = entry.copied().unwrap_or_default();
            let known = crate::suite_table::SUITES
                .iter()
                .find(|s| s.name == name && s.version == version)
                .map_or(0, |s| s.fns.len());
            let extra = tail.min(total.saturating_sub(known));
            assert!(
                extra >= EXTRA,
                "{} v{version} has {total} slots with {extra} spare",
                String::from_utf8_lossy(name)
            );
        }
    }
}
