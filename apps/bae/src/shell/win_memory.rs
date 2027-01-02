//! Windows may be unable to grow a stack even with plenty of free RAM.
//! Recovery cannot depend on the failing thread or create its dialog thread
//! after the failure. Both workers sleep until a terminal failure.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::File;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER,
    SetUnhandledExceptionFilter,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, Sleep, TerminateProcess, WaitOnAddress, WakeByAddressAll,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
};
use windows::core::{HSTRING, w};

use bae_platform::{crash, logging, memory};
use bae_ui::tr;

static READY: AtomicBool = AtomicBool::new(false);
static FAULT: AtomicU32 = AtomicU32::new(0);
static RESULT: AtomicU32 = AtomicU32::new(0);
static LOG: OnceLock<File> = OnceLock::new();
static PREVIOUS: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();

const STACK_OVERFLOW: u32 = 0xc00000fd;
const NO_MEMORY: u32 = 0xc0000017;
const COMMIT_LIMIT: u32 = 0xc000012d;

/// Untouched committed pages. The saver and the dialog have independent
/// reserves; even a large save that runs out again cannot take the latter.
struct Spare(usize);

impl Spare {
    fn new(bytes: usize) -> Self {
        // SAFETY: anonymous private memory, never dereferenced.
        Self(
            unsafe { VirtualAlloc(None, bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize,
        )
    }
}

impl Drop for Spare {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: the unique base address of the allocation above.
            let _ = unsafe { VirtualFree(self.0 as *mut _, 0, MEM_RELEASE) };
        }
    }
}

fn exhausted(bytes: usize) -> bool {
    // A job limit can be lower than the system-wide figure. Probe only
    // on failure. A normal stack overflow must retain its normal handling.
    memory::available_with_commit().is_some_and(|(_, left)| left < 32 << 20)
        || Spare::new(bytes.clamp(4 << 20, 64 << 20)).0 == 0
}

fn record(code: u32) {
    if let Some(mut log) = LOG.get() {
        let _ = writeln!(log, "Windows exception 0x{code:08X}");
    }
}

fn stop(code: u32) -> ! {
    if FAULT
        .compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        // SAFETY: the workers wait on this static word.
        unsafe { WakeByAddressAll(FAULT.as_ptr().cast()) }
    }
    // Leave the failing thread and its locks alone. The dialog terminates
    // the process, even if a second allocation failed in the saver.
    loop {
        // SAFETY: simply suspends this thread.
        unsafe { Sleep(u32::MAX) }
    }
}

fn wait() {
    while FAULT.load(Ordering::Acquire) == 0 {
        let zero = 0u32;
        // SAFETY: both words remain valid for the duration of the wait.
        let _ = unsafe {
            WaitOnAddress(
                FAULT.as_ptr().cast(),
                (&raw const zero).cast(),
                4,
                Some(u32::MAX),
            )
        };
    }
}

unsafe extern "system" fn stack(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system supplies both records for this call.
    let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode.0 as u32 };
    if code == STACK_OVERFLOW && exhausted(0) {
        stop(code);
    }
    0
}

unsafe extern "system" fn unhandled(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system supplies both records for this call.
    let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode.0 as u32 };
    if matches!(code, NO_MEMORY | COMMIT_LIMIT) {
        stop(code);
    }
    record(code);
    // SAFETY: preserve the previously installed filter and its arguments.
    unsafe { PREVIOUS.get().copied().flatten().map_or(0, |f| f(info)) }
}

pub(super) fn prepare() {
    if let Some(path) = logging::current_log_file()
        && let Ok(log) = File::options().append(true).open(path)
    {
        let _ = LOG.set(log);
    }
    let text = |line| {
        HSTRING::from(format!(
            "{}\n{}\n{}",
            tr("Windows has run out of virtual memory and BAE has to close."),
            tr(line),
            tr("Before reopening, close some apps or increase the virtual memory size.")
        ))
    };
    let saved = text("Your project was saved and can be recovered the next time you open BAE.");
    let lost = text("Your latest changes could not be saved.");
    let dialog = Spare::new(2 << 20);
    let save = Spare::new(16 << 20);
    let armed = std::thread::Builder::new()
        .name("bae-memory-dialog".into())
        .spawn(move || {
            wait();
            // An emergency save allows 10 s for the original folder, then 5 s locally.
            for _ in 0..340 {
                if RESULT.load(Ordering::Acquire) != 0 {
                    break;
                }
                // SAFETY: no locks or allocations in this wait.
                unsafe { Sleep(50) }
            }
            let text = if RESULT.load(Ordering::Acquire) == 1 {
                &saved
            } else {
                &lost
            };
            drop(dialog);
            // SAFETY: all text predates the fault, on a thread without windows.
            unsafe {
                MessageBoxW(
                    None,
                    text,
                    w!("BAE"),
                    MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
                );
                let _ = TerminateProcess(GetCurrentProcess(), 1);
            }
            std::process::abort();
        });
    if armed.is_err() {
        return;
    }
    let saving = std::thread::Builder::new()
        .name("bae-memory-save".into())
        .spawn(move || {
            wait();
            drop(save);
            record(FAULT.load(Ordering::Acquire));
            crash::hold_other_crashes();
            let recovered = crash::save_on_exhaustion()
                .and_then(|path| crate::emergency::recovery_copy(&path))
                .is_some();
            RESULT.store(if recovered { 1 } else { 2 }, Ordering::Release);
        });
    if saving.is_err() {
        RESULT.store(2, Ordering::Release);
    }
    READY.store(true, Ordering::Release);
    // SAFETY: both callbacks live until process exit.
    unsafe {
        let _ = PREVIOUS.set(SetUnhandledExceptionFilter(Some(unhandled)));
        AddVectoredExceptionHandler(1, Some(stack));
    }
}

// Stable Rust aborts without a panic hook on an infallible allocation
// failure. Keep the system allocator and inspect only null returns.
#[global_allocator]
static ALLOCATOR: Checked = Checked;
struct Checked;

#[cold]
#[inline(never)]
fn failure(size: usize) {
    if READY.load(Ordering::Acquire) && exhausted(size) {
        stop(NO_MEMORY);
    }
}

#[inline]
fn checked(ptr: *mut u8, size: usize) -> *mut u8 {
    if ptr.is_null() {
        failure(size);
    }
    ptr
}

// SAFETY: exactly System's allocation, zeroing, alignment and lifetime
// rules. No Rust allocation or unwinding on the failure path.
unsafe impl GlobalAlloc for Checked {
    // Keep the null check out of thousands of allocation call sites under LTO.
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: delegated unchanged.
        checked(unsafe { System.alloc(layout) }, layout.size())
    }

    #[inline(never)]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: delegated unchanged.
        checked(unsafe { System.alloc_zeroed(layout) }, layout.size())
    }

    #[inline(never)]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: delegated unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }

    #[inline(never)]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: delegated unchanged.
        checked(unsafe { System.realloc(ptr, layout, size) }, size)
    }
}
