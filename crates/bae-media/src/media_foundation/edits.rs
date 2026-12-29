//! What Windows makes of the edit list of an MP4 or QuickTime file: which part of a track is
//! shown, and from when on. Nearly every such file has one, as an encoder that reorders its
//! pictures gives the first one a time after 0 and the edit list takes that off again.
//!
//! Its reader does so in Windows Server 2025 (26100), and says 0 of all that is cut away. The one
//! of Server 2022 (20348) adds it instead, so the pictures come twice as late as they would
//! without any edits, and others leave it out (#3109). The file says itself when each of its
//! samples is shown: the first ones the reader gives are compared with that, by their sizes, too,
//! as a reader may begin with a later one.

use std::path::Path;

use windows::Win32::Media::MediaFoundation::*;

use super::platform::Platform;
use crate::mp4::Track;

/// How much later than the file says the reader gives the samples of its first `track`, in
/// 100 ns. `None` where that cannot be told: then, too, where it takes the edits off.
pub(super) fn late(platform: &Platform, path: &Path, moov: &[u8], track: Track) -> Option<i64> {
    if !crate::mp4::is_edited(moov, track) {
        return Some(0);
    }
    let first = crate::mp4::edited(moov, track)?;
    let reader = platform
        .open_reader(path, &platform.attributes().ok()?)
        .ok()?;
    let stream = match track {
        Track::Picture => MF_SOURCE_READER_FIRST_VIDEO_STREAM,
        Track::Sound => MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    }
    .0 as u32;
    // SAFETY: the reader keeps what it is given.
    unsafe {
        let every = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
        reader.SetStreamSelection(every, false).ok()?;
        reader.SetStreamSelection(stream, true).ok()?;
    }
    let late = crate::mp4::lateness(&first, || packet(&reader, stream))?;
    if late != 0 {
        tracing::debug!(
            ?track,
            late_ms = late as f64 / 1e4,
            "Windows gives the times of this movie without its edits: {}",
            path.display()
        );
    }
    Some(late)
}

/// When the next sample of `stream` comes, as `reader` gives it, and its size. `None` at the end.
pub(super) fn packet(reader: &IMFSourceReader, stream: u32) -> Option<(i64, u32)> {
    loop {
        let (mut flags, mut time, mut sample) = (0, 0, None::<IMFSample>);
        // SAFETY: valid out parameters.
        unsafe {
            let out = (
                Some(&raw mut flags),
                Some(&raw mut time),
                Some(&raw mut sample),
            );
            reader
                .ReadSample(stream, 0, None, out.0, out.1, out.2)
                .ok()?;
        }
        if let Some(sample) = sample {
            // SAFETY: a query.
            return Some((time, unsafe { sample.GetTotalLength() }.ok()?));
        }
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
            return None;
        }
    }
}
