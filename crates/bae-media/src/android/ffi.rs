//! What BAE uses of Android's `libmediandk.so` (NDK, `media/NdkMedia*.h`), in
//! owners that give things back.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::os::fd::AsRawFd as _;
use std::ptr::{NonNull, null_mut};

#[repr(C)]
struct RawExtractor(c_void);
#[repr(C)]
struct RawCodec(c_void);
#[repr(C)]
struct RawFormat(c_void);
#[repr(C)]
struct RawMuxer(c_void);

/// `AMediaCodecBufferInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BufferInfo {
    pub offset: i32,
    pub size: i32,
    /// Microseconds.
    pub time: i64,
    pub flags: u32,
}

/// `AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG`: what a decoder needs before the first
/// picture.
pub const CONFIG: u32 = 2;
/// `AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM`.
pub const END: u32 = 4;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaExtractor_new() -> *mut RawExtractor;
    fn AMediaExtractor_delete(e: *mut RawExtractor) -> i32;
    fn AMediaExtractor_setDataSourceFd(
        e: *mut RawExtractor,
        file: c_int,
        offset: i64,
        length: i64,
    ) -> i32;
    fn AMediaExtractor_getTrackCount(e: *mut RawExtractor) -> usize;
    fn AMediaExtractor_getTrackFormat(e: *mut RawExtractor, track: usize) -> *mut RawFormat;
    fn AMediaExtractor_selectTrack(e: *mut RawExtractor, track: usize) -> i32;
    fn AMediaExtractor_readSampleData(
        e: *mut RawExtractor,
        buffer: *mut u8,
        capacity: usize,
    ) -> isize;
    fn AMediaExtractor_getSampleTime(e: *mut RawExtractor) -> i64;
    fn AMediaExtractor_advance(e: *mut RawExtractor) -> bool;
    fn AMediaExtractor_seekTo(e: *mut RawExtractor, time: i64, mode: c_int) -> i32;

    fn AMediaCodec_createCodecByName(name: *const c_char) -> *mut RawCodec;
    fn AMediaCodec_createDecoderByType(mime: *const c_char) -> *mut RawCodec;
    fn AMediaCodec_createEncoderByType(mime: *const c_char) -> *mut RawCodec;
    fn AMediaCodec_getInputFormat(c: *mut RawCodec) -> *mut RawFormat;
    fn AMediaCodec_delete(c: *mut RawCodec) -> i32;
    fn AMediaCodec_configure(
        c: *mut RawCodec,
        format: *const RawFormat,
        surface: *mut c_void,
        crypto: *mut c_void,
        flags: u32,
    ) -> i32;
    fn AMediaCodec_start(c: *mut RawCodec) -> i32;
    fn AMediaCodec_stop(c: *mut RawCodec) -> i32;
    fn AMediaCodec_flush(c: *mut RawCodec) -> i32;
    fn AMediaCodec_dequeueInputBuffer(c: *mut RawCodec, wait: i64) -> isize;
    fn AMediaCodec_getInputBuffer(c: *mut RawCodec, index: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_queueInputBuffer(
        c: *mut RawCodec,
        index: usize,
        offset: i64,
        size: usize,
        time: u64,
        flags: u32,
    ) -> i32;
    fn AMediaCodec_dequeueOutputBuffer(c: *mut RawCodec, info: *mut BufferInfo, wait: i64)
    -> isize;
    fn AMediaCodec_getOutputBuffer(c: *mut RawCodec, index: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_getOutputFormat(c: *mut RawCodec) -> *mut RawFormat;
    fn AMediaCodec_getBufferFormat(c: *mut RawCodec, index: usize) -> *mut RawFormat;
    fn AMediaCodec_releaseOutputBuffer(c: *mut RawCodec, index: usize, render: bool) -> i32;

    fn AMediaFormat_new() -> *mut RawFormat;
    fn AMediaFormat_delete(f: *mut RawFormat) -> i32;
    fn AMediaFormat_getInt32(f: *mut RawFormat, name: *const c_char, out: *mut i32) -> bool;
    fn AMediaFormat_getInt64(f: *mut RawFormat, name: *const c_char, out: *mut i64) -> bool;
    fn AMediaFormat_getString(
        f: *mut RawFormat,
        name: *const c_char,
        out: *mut *const c_char,
    ) -> bool;
    fn AMediaFormat_getBuffer(
        f: *mut RawFormat,
        name: *const c_char,
        out: *mut *const u8,
        size: *mut usize,
    ) -> bool;
    fn AMediaFormat_getRect(
        f: *mut RawFormat,
        name: *const c_char,
        left: *mut i32,
        top: *mut i32,
        right: *mut i32,
        bottom: *mut i32,
    ) -> bool;
    fn AMediaFormat_setInt32(f: *mut RawFormat, name: *const c_char, value: i32);
    fn AMediaFormat_setFloat(f: *mut RawFormat, name: *const c_char, value: f32);
    fn AMediaFormat_setString(f: *mut RawFormat, name: *const c_char, value: *const c_char);

    fn AMediaMuxer_new(file: c_int, format: c_int) -> *mut RawMuxer;
    fn AMediaMuxer_delete(m: *mut RawMuxer) -> i32;
    fn AMediaMuxer_addTrack(m: *mut RawMuxer, format: *const RawFormat) -> isize;
    fn AMediaMuxer_start(m: *mut RawMuxer) -> i32;
    fn AMediaMuxer_stop(m: *mut RawMuxer) -> i32;
    fn AMediaMuxer_writeSampleData(
        m: *mut RawMuxer,
        track: usize,
        data: *const u8,
        info: *const BufferInfo,
    ) -> i32;
}

/// `media_status_t` as a result.
fn done(status: i32) -> Result<(), i32> {
    if status == 0 { Ok(()) } else { Err(status) }
}

/// A description of a track or of what a decoder puts out: names and values.
pub struct Format(NonNull<RawFormat>);

// SAFETY: plain data behind the pointer, used by one thread at a time.
unsafe impl Send for Format {}

impl Drop for Format {
    fn drop(&mut self) {
        // SAFETY: owned, given back once.
        unsafe { AMediaFormat_delete(self.0.as_ptr()) };
    }
}

impl Format {
    /// An empty one.
    pub fn new() -> Self {
        // SAFETY: allocates; there is no more memory otherwise.
        Self(NonNull::new(unsafe { AMediaFormat_new() }).expect("memory for a format"))
    }

    pub fn int(&self, name: &CStr) -> Option<i32> {
        let mut value = 0;
        // SAFETY: a live format, a string with its zero, a place for the value.
        unsafe { AMediaFormat_getInt32(self.0.as_ptr(), name.as_ptr(), &mut value) }
            .then_some(value)
    }

    pub fn long(&self, name: &CStr) -> Option<i64> {
        let mut value = 0;
        // SAFETY: as in `int`.
        unsafe { AMediaFormat_getInt64(self.0.as_ptr(), name.as_ptr(), &mut value) }
            .then_some(value)
    }

    pub fn text(&self, name: &CStr) -> Option<CString> {
        let mut value = std::ptr::null();
        // SAFETY: as in `int`; the string belongs to the format and is copied at once.
        unsafe {
            (AMediaFormat_getString(self.0.as_ptr(), name.as_ptr(), &mut value) && !value.is_null())
                .then(|| CStr::from_ptr(value).to_owned())
        }
    }

    pub fn bytes(&self, name: &CStr) -> Option<&[u8]> {
        let (mut start, mut size) = (std::ptr::null(), 0);
        // SAFETY: as in `int`; the bytes belong to the format and stay as long as it does.
        unsafe {
            (AMediaFormat_getBuffer(self.0.as_ptr(), name.as_ptr(), &mut start, &mut size)
                && !start.is_null())
            .then(|| std::slice::from_raw_parts(start, size))
        }
    }

    /// Left, top, right and bottom, the last two inclusive.
    pub fn rect(&self, name: &CStr) -> Option<[i32; 4]> {
        let [mut l, mut t, mut r, mut b] = [0; 4];
        // SAFETY: as in `int`.
        unsafe {
            AMediaFormat_getRect(
                self.0.as_ptr(),
                name.as_ptr(),
                &mut l,
                &mut t,
                &mut r,
                &mut b,
            )
        }
        .then_some([l, t, r, b])
    }

    pub fn set_int(&self, name: &CStr, value: i32) {
        // SAFETY: as in `int`.
        unsafe { AMediaFormat_setInt32(self.0.as_ptr(), name.as_ptr(), value) };
    }

    pub fn set_float(&self, name: &CStr, value: f32) {
        // SAFETY: as in `int`.
        unsafe { AMediaFormat_setFloat(self.0.as_ptr(), name.as_ptr(), value) };
    }

    pub fn set_text(&self, name: &CStr, value: &CStr) {
        // SAFETY: as in `int`; the value is copied.
        unsafe { AMediaFormat_setString(self.0.as_ptr(), name.as_ptr(), value.as_ptr()) };
    }
}

/// Reads the samples of a file's tracks.
pub struct Extractor {
    raw: NonNull<RawExtractor>,
    _file: File,
}

// SAFETY: not bound to a thread, used by one at a time.
unsafe impl Send for Extractor {}

impl Drop for Extractor {
    fn drop(&mut self) {
        // SAFETY: owned, given back once.
        unsafe { AMediaExtractor_delete(self.raw.as_ptr()) };
    }
}

impl Extractor {
    pub fn open(file: File) -> Result<Self, i32> {
        let length = file.metadata().map_or(i64::MAX, |m| m.len() as i64);
        // SAFETY: a new extractor and an open file, which stays open as long as it.
        unsafe {
            let raw = NonNull::new(AMediaExtractor_new()).ok_or(-1)?;
            let this = Self { raw, _file: file };
            done(AMediaExtractor_setDataSourceFd(
                raw.as_ptr(),
                this._file.as_raw_fd(),
                0,
                length,
            ))?;
            Ok(this)
        }
    }

    pub fn tracks(&self) -> Vec<Format> {
        // SAFETY: a live extractor; the formats are the caller's.
        unsafe {
            (0..AMediaExtractor_getTrackCount(self.raw.as_ptr()))
                .filter_map(|i| {
                    NonNull::new(AMediaExtractor_getTrackFormat(self.raw.as_ptr(), i)).map(Format)
                })
                .collect()
        }
    }

    pub fn select(&self, track: usize) -> Result<(), i32> {
        // SAFETY: a live extractor.
        done(unsafe { AMediaExtractor_selectTrack(self.raw.as_ptr(), track) })
    }

    /// Goes to the last sample before `time` (microseconds) that needs no other.
    pub fn seek(&self, time: i64) -> Result<(), i32> {
        const PREVIOUS_SYNC: c_int = 0;
        // SAFETY: a live extractor.
        done(unsafe { AMediaExtractor_seekTo(self.raw.as_ptr(), time, PREVIOUS_SYNC) })
    }

    /// The time of the sample that comes next; `None` after the last.
    pub fn time(&self) -> Option<i64> {
        // SAFETY: a live extractor. (-1 after the last; a sample can be before 0.)
        let time = unsafe { AMediaExtractor_getSampleTime(self.raw.as_ptr()) };
        (time != -1).then_some(time)
    }

    pub fn advance(&self) -> bool {
        // SAFETY: a live extractor.
        unsafe { AMediaExtractor_advance(self.raw.as_ptr()) }
    }

    fn read(&self, buffer: &mut [u8]) -> Option<usize> {
        // SAFETY: a live extractor; it writes no more than the buffer has room for.
        let size = unsafe {
            AMediaExtractor_readSampleData(self.raw.as_ptr(), buffer.as_mut_ptr(), buffer.len())
        };
        usize::try_from(size).ok()
    }
}

/// What a decoder answered when it was asked for its output.
pub enum Output {
    /// Buffer number and what is in it.
    Buffer(usize, BufferInfo),
    /// The next buffers are laid out in another way.
    NewFormat,
    /// Nothing yet.
    Later,
}

/// A started decoder or encoder.
pub struct Codec(NonNull<RawCodec>);

// SAFETY: not bound to a thread, used by one at a time.
unsafe impl Send for Codec {}

impl Drop for Codec {
    fn drop(&mut self) {
        // SAFETY: owned, given back once; no buffer of it is lent any more (they borrow it).
        unsafe {
            AMediaCodec_stop(self.0.as_ptr());
            AMediaCodec_delete(self.0.as_ptr());
        }
    }
}

impl Codec {
    /// A decoder for `mime`, or the one called `name`, started for the track `format`.
    pub fn start(mime: &CStr, name: Option<&CStr>, format: &Format) -> Result<Self, i32> {
        // SAFETY: a string with its zero, a live format, no window and no key.
        unsafe {
            let raw = match name {
                Some(name) => AMediaCodec_createCodecByName(name.as_ptr()),
                None => AMediaCodec_createDecoderByType(mime.as_ptr()),
            };
            let raw = NonNull::new(raw).ok_or(-1)?;
            let this = Self(raw);
            let format = format.0.as_ptr();
            done(AMediaCodec_configure(
                raw.as_ptr(),
                format,
                null_mut(),
                null_mut(),
                0,
            ))?;
            done(AMediaCodec_start(raw.as_ptr()))?;
            Ok(this)
        }
    }

    /// An encoder for `mime`, started to write what `format` says.
    pub fn encoder(mime: &CStr, format: &Format) -> Result<Self, i32> {
        // `AMEDIACODEC_CONFIGURE_FLAG_ENCODE`
        const ENCODE: u32 = 1;
        // SAFETY: as in `start`.
        unsafe {
            let raw = NonNull::new(AMediaCodec_createEncoderByType(mime.as_ptr())).ok_or(-1)?;
            let this = Self(raw);
            let format = format.0.as_ptr();
            done(AMediaCodec_configure(
                raw.as_ptr(),
                format,
                null_mut(),
                null_mut(),
                ENCODE,
            ))?;
            done(AMediaCodec_start(raw.as_ptr()))?;
            Ok(this)
        }
    }

    /// How an encoder wants its input.
    pub fn input_format(&self) -> Option<Format> {
        // SAFETY: a started encoder; the format is the caller's.
        NonNull::new(unsafe { AMediaCodec_getInputFormat(self.0.as_ptr()) }).map(Format)
    }

    /// An empty input buffer, waited for up to `wait` microseconds.
    pub fn room(&self, wait: i64) -> Result<Option<usize>, i32> {
        // SAFETY: started.
        let index = unsafe { AMediaCodec_dequeueInputBuffer(self.0.as_ptr(), wait) };
        match index {
            0.. => Ok(Some(index as usize)),
            -1 => Ok(None),
            code => Err(code as i32),
        }
    }

    /// The input buffer `index`, ours until it is queued.
    pub fn input(&mut self, index: usize) -> Option<&mut [u8]> {
        let mut size = 0;
        // SAFETY: a buffer that was handed out and not queued yet; `&mut self` lends it once.
        unsafe {
            let start = AMediaCodec_getInputBuffer(self.0.as_ptr(), index, &mut size);
            (!start.is_null()).then(|| std::slice::from_raw_parts_mut(start, size))
        }
    }

    pub fn queue(&mut self, index: usize, size: usize, time: u64, flags: u32) -> Result<(), i32> {
        // SAFETY: a buffer that was handed out; nothing borrows it (`&mut self`).
        done(unsafe { AMediaCodec_queueInputBuffer(self.0.as_ptr(), index, 0, size, time, flags) })
    }

    pub fn flush(&self) -> Result<(), i32> {
        // SAFETY: a started decoder.
        done(unsafe { AMediaCodec_flush(self.0.as_ptr()) })
    }

    /// Gives it the next sample of `from`, if it has room for one now. `Ok(true)`: that was
    /// the end of the track.
    pub fn feed(&self, from: &Extractor) -> Result<Option<bool>, i32> {
        // SAFETY: the buffer is this decoder's and ours until it is queued.
        unsafe {
            let index = AMediaCodec_dequeueInputBuffer(self.0.as_ptr(), 0);
            let Ok(index) = usize::try_from(index) else {
                return Ok(None);
            };
            let mut room = 0;
            let buffer = AMediaCodec_getInputBuffer(self.0.as_ptr(), index, &mut room);
            if buffer.is_null() {
                return Err(-1);
            }
            let time = from.time();
            let read = from.read(std::slice::from_raw_parts_mut(buffer, room));
            let (size, time, end) = match (read, time) {
                (Some(size), Some(time)) => (size, time, false),
                _ => (0, 0, true),
            };
            let flags = if end { END } else { 0 };
            done(AMediaCodec_queueInputBuffer(
                self.0.as_ptr(),
                index,
                0,
                size,
                time as u64,
                flags,
            ))?;
            if !end {
                from.advance();
            }
            Ok(Some(end))
        }
    }

    /// Waits up to `wait` microseconds for output.
    pub fn output(&self, wait: i64) -> Result<Output, i32> {
        let mut info = BufferInfo::default();
        // SAFETY: a started decoder and a place for the description.
        let answer = unsafe { AMediaCodec_dequeueOutputBuffer(self.0.as_ptr(), &mut info, wait) };
        match answer {
            0.. => Ok(Output::Buffer(answer as usize, info)),
            -2 => Ok(Output::NewFormat),
            // (-3: the buffers are others, which nobody kept.)
            -1 | -3 => Ok(Output::Later),
            code => Err(code as i32),
        }
    }

    /// How its buffers are laid out from now on.
    /// Of what comes out.
    pub fn format(&self) -> Option<Format> {
        // SAFETY: a started codec; the format is the caller's.
        NonNull::new(unsafe { AMediaCodec_getOutputFormat(self.0.as_ptr()) }).map(Format)
    }

    /// Of what is in the buffer `index`: with the layout of a picture.
    pub fn format_of(&self, index: usize) -> Option<Format> {
        // SAFETY: a started decoder; the format is the caller's.
        NonNull::new(unsafe { AMediaCodec_getBufferFormat(self.0.as_ptr(), index) }).map(Format)
    }

    /// What is in the buffer `index`, until it is given back.
    pub fn bytes(&self, index: usize, info: &BufferInfo) -> Option<&[u8]> {
        let mut size = 0;
        // SAFETY: a buffer that was handed out and not given back: it stays where it is.
        unsafe {
            let start = AMediaCodec_getOutputBuffer(self.0.as_ptr(), index, &mut size);
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, size);
            let from = usize::try_from(info.offset).ok()?;
            bytes.get(from..from.checked_add(usize::try_from(info.size).ok()?)?)
        }
    }

    /// Gives a buffer back.
    pub fn release(&mut self, index: usize) {
        // SAFETY: as in `bytes`; nothing borrows it (`&mut self`).
        unsafe { AMediaCodec_releaseOutputBuffer(self.0.as_ptr(), index, false) };
    }
}

/// Writes tracks into an MP4 file.
pub struct Muxer {
    raw: NonNull<RawMuxer>,
    _file: File,
}

// SAFETY: not bound to a thread, used by one at a time.
unsafe impl Send for Muxer {}

impl Drop for Muxer {
    fn drop(&mut self) {
        // SAFETY: owned, given back once.
        unsafe { AMediaMuxer_delete(self.raw.as_ptr()) };
    }
}

impl Muxer {
    /// `file`: open for reading and writing, empty.
    pub fn new(file: File) -> Result<Self, i32> {
        const MP4: c_int = 0;
        // SAFETY: an open file, which stays open as long as the muxer.
        let raw = unsafe { AMediaMuxer_new(file.as_raw_fd(), MP4) };
        let raw = NonNull::new(raw).ok_or(-1)?;
        Ok(Self { raw, _file: file })
    }

    /// The new track's number.
    pub fn add(&self, format: &Format) -> Result<usize, i32> {
        // SAFETY: a muxer that was not started, a live format.
        let number = unsafe { AMediaMuxer_addTrack(self.raw.as_ptr(), format.0.as_ptr()) };
        usize::try_from(number).map_err(|_| number as i32)
    }

    pub fn start(&self) -> Result<(), i32> {
        // SAFETY: a live muxer.
        done(unsafe { AMediaMuxer_start(self.raw.as_ptr()) })
    }

    pub fn stop(&self) -> Result<(), i32> {
        // SAFETY: a live muxer.
        done(unsafe { AMediaMuxer_stop(self.raw.as_ptr()) })
    }

    pub fn write(&self, track: usize, sample: &[u8], info: &BufferInfo) -> Result<(), i32> {
        let info = BufferInfo {
            offset: 0,
            size: sample.len() as i32,
            ..*info
        };
        // SAFETY: a started muxer; it reads `size` bytes of the sample.
        done(unsafe {
            AMediaMuxer_writeSampleData(self.raw.as_ptr(), track, sample.as_ptr(), &info)
        })
    }
}
