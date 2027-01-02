//! Shared frame storage. The host owns the segment for its whole lifetime.
//! Only one side accesses the pixels at a time, across a request/reply boundary.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShmSpec {
    len: usize,
    #[cfg(windows)]
    name: String,
}

#[cfg(unix)]
pub use platform::send_file;
pub use platform::{Mapping, Shm};

/// One device allocation paired with a generation of the frame mapping.
/// The plugin receives only a handle duplicated into its own process.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct DeviceFrame {
    /// Dedicated allocation size, including device-specific padding.
    pub allocation: u64,
    /// Addressable part of the allocation.
    pub bytes: u64,
    /// Vulkan device UUID or zero-extended DXGI adapter LUID.
    pub adapter: [u8; 16],
    #[cfg(windows)]
    handle: u64,
}

impl DeviceFrame {
    /// Duplicate the handle on Windows. Unix transfers the descriptor after the message.
    pub fn new(
        allocation: u64,
        bytes: u64,
        adapter: [u8; 16],
        _file: &std::fs::File,
        _child: &std::process::Child,
    ) -> std::io::Result<Self> {
        Ok(Self {
            allocation,
            bytes,
            adapter,
            #[cfg(windows)]
            handle: platform::duplicate(_file, _child)?,
        })
    }

    /// Take ownership of the handle accompanying a single request.
    ///
    /// # Safety
    /// On Windows this must be the first call for a message from the trusted
    /// editor containing a fresh handle duplicated into this process.
    pub unsafe fn receive(&self) -> std::io::Result<std::fs::File> {
        #[cfg(unix)]
        return platform::receive_file();
        #[cfg(windows)]
        {
            use std::os::windows::io::FromRawHandle;
            // SAFETY: the editor transferred one valid, owned handle.
            Ok(unsafe { std::fs::File::from_raw_handle(self.handle as _) })
        }
    }
}

impl Shm {
    /// Set a one-way signal in the last byte, reserved by the frame protocol.
    /// While a frame is in flight the other side only reads that byte atomically.
    pub fn signal(&mut self) {
        use std::sync::atomic::{AtomicU8, Ordering};

        let last = self.map.last_mut().expect("nonempty frame mapping");
        // SAFETY: AtomicU8 has alignment one. The borrow keeps the mapping
        // alive and excludes any other local access until the store completes.
        unsafe { AtomicU8::from_ptr(last) }.store(1, Ordering::Relaxed);
    }
}

#[cfg(unix)]
mod platform {
    use std::fs::File;
    use std::io::{self, IoSlice, IoSliceMut};
    use std::mem::MaybeUninit;
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use rustix::io::Errno;
    use rustix::net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
    };
    use rustix::shm::{self, Mode, OFlags};

    use super::ShmSpec;
    pub type Mapping = memmap2::MmapMut;

    /// How long a message may lie unread: a runner loads its plug-in before it reads
    /// the first one. (One that ended is an error at once.)
    const UNREAD: Duration = Duration::from_secs(60);

    pub struct Shm {
        file: File,
        pub map: Mapping,
    }

    impl Shm {
        pub fn create(len: usize) -> io::Result<Self> {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "/bae-{:x}-{:x}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let fd = shm::open(
                &*name,
                OFlags::CREATE | OFlags::EXCL | OFlags::RDWR,
                Mode::RUSR | Mode::WUSR,
            )?;
            shm::unlink(&*name)?;
            let file = File::from(fd);
            file.set_len(len as u64)?;
            // SAFETY: only this pair can access the descriptor. Its size is fixed.
            let map = unsafe { Mapping::map_mut(&file) }?;
            Ok(Self { file, map })
        }

        pub fn spec(&self) -> ShmSpec {
            ShmSpec {
                len: self.map.len(),
            }
        }

        /// Send the descriptor just after the Render message on the stdin socket.
        ///
        /// While the other side has not read enough of that message there is no room
        /// for the descriptor. macOS does not wait then, it refuses (`EMSGSIZE`).
        pub fn send_fd(&self, socket: &UnixStream) -> io::Result<()> {
            send_file(&self.file, socket)
        }
    }

    /// Transfer one owned file reference on the same socket as the preceding request.
    pub fn send_file(file: &File, socket: &UnixStream) -> io::Result<()> {
        let until = Instant::now() + UNREAD;
        loop {
            match try_send_fd(file, socket) {
                Err(Errno::MSGSIZE) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_micros(200));
                }
                sent => return Ok(sent?),
            }
        }
    }

    fn try_send_fd(file: &File, socket: &UnixStream) -> Result<(), Errno> {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let fds = [file.as_fd()];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let added = control.push(SendAncillaryMessage::ScmRights(&fds));
        debug_assert!(added);
        sendmsg(
            socket,
            &[IoSlice::new(&[0])],
            &mut control,
            SendFlags::empty(),
        )?;
        Ok(())
    }
    pub(super) fn receive_file() -> io::Result<File> {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        recvmsg(
            io::stdin(),
            &mut [IoSliceMut::new(&mut [0])],
            &mut control,
            RecvFlags::empty(),
        )?;
        control
            .drain()
            .find_map(|msg| match msg {
                RecvAncillaryMessage::ScmRights(mut rights) => rights.next().map(File::from),
                _ => None,
            })
            .ok_or_else(|| io::Error::other("missing shared memory descriptor"))
    }

    impl ShmSpec {
        pub fn open(&self) -> io::Result<Mapping> {
            let file = receive_file()?;
            // SAFETY: the host sized this object once. It waits for our reply before reuse.
            unsafe { Mapping::map_mut(&file) }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{IoSliceMut, Read as _, Write as _};
    use std::mem::MaybeUninit;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

    use super::Shm;

    /// The runner has not read the frame's message yet, and it fills the socket: the
    /// frame memory waits for it. (An effect was left out of an export.)
    #[test]
    fn frame_memory_waits_for_a_reader_that_is_behind() {
        let (mut host, mut runner) = UnixStream::pair().unwrap();
        // As full as it gets.
        host.set_nonblocking(true).unwrap();
        let mut unread = 0;
        while let Ok(n) = host.write(&[7; 1000]) {
            unread += n;
        }
        while let Ok(n) = host.write(&[7]) {
            unread += n;
        }
        host.set_nonblocking(false).unwrap();
        let shm = Shm::create(16).unwrap();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            runner.read_exact(&mut vec![0; unread]).unwrap();
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let mut byte = [9];
            let into = &mut [IoSliceMut::new(&mut byte)];
            recvmsg(&runner, into, &mut control, RecvFlags::empty()).unwrap();
            let files = control.drain().map(|m| match m {
                RecvAncillaryMessage::ScmRights(files) => files.count(),
                _ => 0,
            });
            files.sum::<usize>()
        });
        shm.send_fd(&host).unwrap();
        assert_eq!(reader.join().unwrap(), 1);

        // Nobody will read it: said at once.
        let (host, runner) = UnixStream::pair().unwrap();
        drop(runner);
        assert!(shm.send_fd(&host).is_err());
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::ops::{Deref, DerefMut};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::NonNull;

    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    };

    use super::ShmSpec;

    pub(super) fn duplicate(file: &std::fs::File, child: &std::process::Child) -> io::Result<u64> {
        use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut handle = std::ptr::null_mut();
        // SAFETY: both objects stay alive until the call returns. The new
        // handle belongs to the child and is never dereferenced here.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                file.as_raw_handle(),
                child.as_raw_handle(),
                &mut handle,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(handle as u64)
        }
    }

    pub struct Mapping {
        _section: OwnedHandle,
        base: NonNull<u8>,
        len: usize,
    }

    // SAFETY: the view has no thread affinity. The runner client's mutex and
    // the request/reply protocol serialize access to it.
    unsafe impl Send for Mapping {}

    impl Mapping {
        /// The file mapping (section) this is a view of.
        pub fn section(&self) -> *mut std::ffi::c_void {
            self._section.as_raw_handle()
        }

        fn view(section: OwnedHandle, len: usize) -> io::Result<Self> {
            // SAFETY: section is live, and a successful view covers len bytes.
            let addr = unsafe { MapViewOfFile(section.as_raw_handle(), FILE_MAP_WRITE, 0, 0, len) };
            let base = NonNull::new(addr.Value.cast()).ok_or_else(io::Error::last_os_error)?;
            Ok(Self {
                _section: section,
                base,
                len,
            })
        }
    }

    impl Deref for Mapping {
        type Target = [u8];
        fn deref(&self) -> &[u8] {
            // SAFETY: this view remains mapped until Drop. See module access protocol.
            unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
        }
    }

    impl DerefMut for Mapping {
        fn deref_mut(&mut self) -> &mut [u8] {
            // SAFETY: the caller holds exclusive access during this protocol phase.
            unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.len) }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            // SAFETY: this object owns the view returned by MapViewOfFile.
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.base.as_ptr().cast(),
                })
            };
        }
    }

    pub struct Shm {
        name: String,
        pub map: Mapping,
    }

    fn wide(name: &str) -> Vec<u16> {
        name.encode_utf16().chain(Some(0)).collect()
    }

    impl Shm {
        pub fn create(len: usize) -> io::Result<Self> {
            let name = format!(r"Local\BAE-{}", uuid::Uuid::new_v4());
            let wide_name = wide(&name);
            // SAFETY: a pagefile-backed section, default security, live UTF-16 name.
            let raw = unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    ((len as u64) >> 32) as u32,
                    len as u32,
                    wide_name.as_ptr(),
                )
            };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: successful CreateFileMappingW gives us an owned handle.
            let section = unsafe { OwnedHandle::from_raw_handle(raw) };
            Ok(Self {
                name,
                map: Mapping::view(section, len)?,
            })
        }

        pub fn spec(&self) -> ShmSpec {
            ShmSpec {
                name: self.name.clone(),
                len: self.map.len(),
            }
        }
    }

    impl ShmSpec {
        pub fn open(&self) -> io::Result<Mapping> {
            let wide_name = wide(&self.name);
            // SAFETY: the name is NUL-terminated and valid for the call.
            let raw = unsafe { OpenFileMappingW(FILE_MAP_WRITE, 0, wide_name.as_ptr()) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: successful OpenFileMappingW gives us an owned handle.
            Mapping::view(unsafe { OwnedHandle::from_raw_handle(raw) }, self.len)
        }
    }
}
