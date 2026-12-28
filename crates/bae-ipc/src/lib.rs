//! What BAE and its helper processes (plug-in runners) share: control
//! messages as length-prefixed JSON over the child's stdin/stdout, and frames
//! in shared memory both map ([`shm`]).

use std::fs::File;
use std::io::{self, Read, Write};

use serde::Serialize;

pub mod shm;

/// Largest control message accepted (pixels never go through the channel).
pub const MAX_MESSAGE: usize = 64 << 20;

/// Writes `value` as one message.
pub fn write_message(w: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    w.write_all(&(bytes.len() as u32).to_le_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

/// Reads one message.
pub fn read_message(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

/// Whether `message`, as [`write_message`] writes it, is what comes next on `input`: nothing
/// is read of it, nor waited for.
pub fn comes_next(input: &File, message: &[u8]) -> bool {
    let mut seen = vec![0u8; message.len()];
    waiting(input, &mut seen) == message.len() && seen == message
}

/// Copies what waits on `input` to `into`, as far as it goes: how much.
fn waiting(input: &File, into: &mut [u8]) -> usize {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: an open descriptor (of a socket, or it says so) and a buffer of that size.
        let read = unsafe {
            let flags = libc::MSG_PEEK | libc::MSG_DONTWAIT;
            libc::recv(
                input.as_raw_fd(),
                into.as_mut_ptr().cast(),
                into.len(),
                flags,
            )
        };
        usize::try_from(read).unwrap_or(0)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        let mut read = 0;
        // SAFETY: an open pipe (or it says so) and a buffer of that size.
        let done = unsafe {
            windows_sys::Win32::System::Pipes::PeekNamedPipe(
                input.as_raw_handle(),
                into.as_mut_ptr().cast(),
                into.len() as u32,
                &mut read,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if done == 0 { 0 } else { read as usize }
    }
}

/// In a helper process: the protocol output, the original stdout, after
/// stdout itself was pointed at stderr (so `printf` in a plug-in cannot
/// corrupt the channel).
pub fn protocol_output() -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        // SAFETY: plain descriptor calls; the duplicate is owned by the File.
        unsafe {
            let fd = libc::dup(1);
            if fd < 0 || libc::dup2(2, 1) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_fd(fd))
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
        };

        // The CRT already owns fd 1. Keep an independent pipe handle before
        // _dup2 closes it, then redirect both C and Win32 writers.
        let channel = io::stdout().as_handle().try_clone_to_owned()?;
        // SAFETY: standard descriptors and handles in the helper at startup.
        unsafe {
            if libc::dup2(2, 1) < 0 {
                return Err(io::Error::other("cannot redirect C stdout to stderr"));
            }
            if SetStdHandle(STD_OUTPUT_HANDLE, GetStdHandle(STD_ERROR_HANDLE)) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(File::from(channel))
    }
}

#[cfg(test)]
mod pipe_tests {
    use super::*;

    /// What comes next is seen and stays there; half of it is not it.
    #[test]
    fn a_message_is_seen_before_it_is_read() {
        #[cfg(unix)]
        let (mut input, mut output) = {
            let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
            let file = |s| File::from(std::os::fd::OwnedFd::from(s));
            (file(a), file(b))
        };
        #[cfg(windows)]
        let (mut input, mut output) = {
            use std::os::windows::io::OwnedHandle;
            let (a, b) = io::pipe().unwrap();
            (
                File::from(OwnedHandle::from(a)),
                File::from(OwnedHandle::from(b)),
            )
        };
        let mut stop = Vec::new();
        write_message(&mut stop, &"stop").unwrap();
        assert!(!comes_next(&input, &stop));
        output.write_all(&stop[..5]).unwrap();
        assert!(!comes_next(&input, &stop));
        output.write_all(&stop[5..]).unwrap();
        write_message(&mut output, &7).unwrap();
        assert!(comes_next(&input, &stop) && comes_next(&input, &stop));
        assert_eq!(read_message(&mut input).unwrap(), b"\"stop\"");
        assert!(!comes_next(&input, &stop));
        assert_eq!(read_message(&mut input).unwrap(), b"7");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn plugin_stdout_stays_out_of_protocol() {
        // Redirect in a child so the other tests keep their streams.
        const CHILD: &str = "BAE_IPC_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let mut channel = protocol_output().unwrap();
            // SAFETY: the string is valid for this call. Simulate a plug-in
            // logging through the C runtime that was initialized at startup.
            unsafe {
                assert!(libc::puts(c"plugin log".as_ptr()) >= 0);
                assert_eq!(libc::fflush(std::ptr::null_mut()), 0);
            }
            println!("host log");
            write_message(&mut channel, &42).unwrap();
            return;
        }

        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::plugin_stdout_stays_out_of_protocol",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        let stderr = String::from_utf8_lossy(&child.stderr);
        for log in ["plugin log", "host log"] {
            assert!(stderr.contains(log), "{child:?}");
            assert!(!String::from_utf8_lossy(&child.stdout).contains(log));
        }
        assert!(
            child
                .stdout
                .windows(6)
                .any(|w| w == [2, 0, 0, 0, b'4', b'2'])
        );
    }
}
