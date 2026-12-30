//! A movie for Media Foundation with some of its header hidden ([`crate::mp4::Masked`]).
//!
//! Of a movie that is cut without encoding, the pictures cut away are still in the file, and its
//! edit list says where it begins. Windows says 0 of the time of each of them. H.264 decoders then
//! make up times for some, so that now and then one was shown at the first frames; those of HEVC
//! mix up the times of all pictures, far behind the cut, too. Without its edits every picture
//! comes at a time of its own, on every version of Windows, and [`crate::mp4::Cut`] says at which
//! the movie begins. The file itself is only read.

use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom};

use parking_lot::Mutex;
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, S_OK, STG_E_ACCESSDENIED, STG_E_READFAULT};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM,
    STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{Error, HRESULT, Ref, Result, implement};

#[implement(IStream)]
pub(super) struct MaskedStream {
    movie: Mutex<crate::mp4::Masked>,
    length: u64,
}

impl MaskedStream {
    pub(super) fn new(movie: crate::mp4::Masked) -> std::io::Result<IStream> {
        let length = movie.length()?;
        let movie = Mutex::new(movie);
        Ok(Self { movie, length }.into())
    }
}

impl ISequentialStream_Impl for MaskedStream_Impl {
    fn Read(&self, into: *mut c_void, most: u32, read: *mut u32) -> HRESULT {
        if into.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller's buffer has `most` bytes, and nobody else has it meanwhile.
        let into = unsafe { std::slice::from_raw_parts_mut(into.cast::<u8>(), most as usize) };
        let mut movie = self.movie.lock();
        let mut done = 0;
        let mut end = S_OK;
        // (A file may give less than is asked for before its end.)
        while done < into.len() {
            match movie.read(&mut into[done..]) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    end = STG_E_READFAULT;
                    break;
                }
            }
        }
        if !read.is_null() {
            // SAFETY: a valid out parameter.
            unsafe { *read = done as u32 };
        }
        end
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for MaskedStream_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, at: *mut u64) -> Result<()> {
        let to = match from {
            STREAM_SEEK_SET => SeekFrom::Start(by as u64),
            STREAM_SEEK_CUR => SeekFrom::Current(by),
            STREAM_SEEK_END => SeekFrom::End(by),
            _ => return Err(E_NOTIMPL.into()),
        };
        let now = self.movie.lock().seek(to);
        let now = now.map_err(|_| Error::from(STG_E_READFAULT))?;
        if !at.is_null() {
            // SAFETY: a valid out parameter.
            unsafe { *at = now };
        }
        Ok(())
    }

    fn Stat(&self, says: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if says.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: a valid out parameter. (No name: nobody has to free one.)
        unsafe {
            says.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.length,
                ..STATSTG::default()
            });
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}
