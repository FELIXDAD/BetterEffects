//! Console handling for the Windows GUI-subsystem binary.
//!
//! Release builds of `bae.exe` use the Windows GUI subsystem so double-clicking
//! does not open a console window. When the same binary is started from a terminal
//! (`bae gpu-info`, `bae --headless …`), [`attach_parent_console`] reconnects
//! stdout/stderr to that terminal. On other platforms it is a no-op.

use std::fmt::Arguments;
use std::io::{ErrorKind, Write};

/// `println!` for what a command says: it goes on when nobody reads it any more. In
/// `bae render … | head` only `head` ends after ten lines; `println!` would end the render
/// with a crash report and leave half a movie.
#[macro_export]
macro_rules! outln {
    () => { $crate::console::line(&mut ::std::io::stdout().lock(), ::std::format_args!("")) };
    ($($text:tt)*) => {
        $crate::console::line(&mut ::std::io::stdout().lock(), ::std::format_args!($($text)*))
    };
}

/// [`outln!`] to standard error.
#[macro_export]
macro_rules! errln {
    ($($text:tt)*) => {
        $crate::console::line(&mut ::std::io::stderr().lock(), ::std::format_args!($($text)*))
    };
}

/// Writes `text` and a line end to `to`, unless its reader is gone.
///
/// # Panics
/// When it cannot be written for another reason (the disk a file on it is on is full).
pub fn line(to: &mut impl Write, text: Arguments<'_>) {
    match writeln!(to, "{text}") {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => panic!("cannot print: {error}"),
        _ => {}
    }
}

/// Attaches to the parent process's console if this process has no usable stderr.
/// Returns `true` if a console was attached.
pub fn attach_parent_console() -> bool {
    #[cfg(windows)]
    {
        windows_impl::attach()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
mod windows_impl {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE,
    };

    pub(super) fn attach() -> bool {
        // SAFETY: plain Win32 calls without pointers; failure is reported through
        // the return values, which we check.
        unsafe {
            let handle = GetStdHandle(STD_ERROR_HANDLE);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                // Inherited handles (redirected to a file or pipe): keep them.
                return false;
            }
            AttachConsole(ATTACH_PARENT_PROCESS) != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fails(ErrorKind);

    impl Write for Fails {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_line_is_written_as_it_is() {
        let mut out = Vec::new();
        line(&mut out, format_args!("{} of {}", 3, 4));
        assert_eq!(out, b"3 of 4\n");
    }

    #[test]
    fn a_reader_that_is_gone_ends_nothing() {
        line(&mut Fails(ErrorKind::BrokenPipe), format_args!("frame 12"));
    }

    #[test]
    #[should_panic(expected = "cannot print")]
    fn a_full_disk_is_not_passed_over() {
        line(&mut Fails(ErrorKind::StorageFull), format_args!("frame 12"));
    }
}
