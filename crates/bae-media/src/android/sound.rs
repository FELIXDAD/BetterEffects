//! Sound decoded by MediaCodec, for [`crate::system_sound`]: what BAE's own
//! reader cannot, such as Opus and Vorbis in WebM and AAC with band replication.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::ffi::Format;
use super::{Track, platform, sound_info};
use crate::system_sound::Block;
use crate::{AudioInfo, MediaError};

pub(crate) struct Decoder {
    track: Track,
    /// Of what comes out: with band replication not what the file says.
    rate: u32,
    channels: u16,
    float: bool,
    /// The sample frame the next buffer begins at; `None`: as its time says.
    at: Option<i64>,
}

impl Decoder {
    pub(crate) fn open(
        path: &Path,
        _: Option<u32>,
    ) -> Result<(Self, AudioInfo, Block), MediaError> {
        let (track, _) = Track::open(path, "audio/")?;
        let mut info = sound_info(&track.format)
            .ok_or_else(|| MediaError::decode(path, "sound without rate or channels"))?;
        let mut decoder = Self {
            track,
            rate: info.sample_rate,
            channels: info.channels,
            float: false,
            at: None,
        };
        let first = decoder
            .next()?
            .ok_or_else(|| MediaError::decode(path, "a sound track without sound"))?;
        let scale = f64::from(decoder.rate) / f64::from(info.sample_rate.max(1));
        info.frame_count = info.frame_count.map(|n| (n as f64 * scale).round() as u64);
        info.sample_rate = decoder.rate;
        info.channels = decoder.channels;
        Ok((decoder, info, first))
    }

    pub(crate) fn seek(&mut self, frame: u64) -> Result<(), MediaError> {
        let time = frame as f64 * 1e6 / f64::from(self.rate.max(1));
        self.at = None;
        self.track.seek(time as i64)
    }

    pub(crate) fn next(&mut self) -> Result<Option<Block>, MediaError> {
        let Some(lent) = self.track.next(&AtomicBool::new(false))? else {
            return Ok(None);
        };
        let decoder = self.track.decoder.as_ref().ok_or_else(|| platform(-1))?;
        if let Some(format) = decoder.format() {
            let number = |format: &Format, name| format.int(name).filter(|v| *v > 0);
            if let Some(rate) = number(&format, c"sample-rate") {
                self.rate = rate as u32;
            }
            if let Some(channels) = number(&format, c"channel-count") {
                self.channels = channels as u16;
            }
            // AudioFormat.ENCODING_PCM_FLOAT; 16 bits otherwise.
            self.float = format.int(c"pcm-encoding") == Some(4);
        }
        let bytes = decoder.bytes(lent.index, &lent.info).unwrap_or_default();
        let samples: Vec<f32> = match self.float {
            true => (bytes.as_chunks::<4>().0.iter())
                .map(|b| f32::from_le_bytes(*b))
                .collect(),
            false => (bytes.as_chunks::<2>().0.iter())
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
                .collect(),
        };
        let said = (lent.info.time as f64 * f64::from(self.rate) / 1e6).round() as i64;
        let start = self.at.unwrap_or(said);
        self.track.release(lent);
        self.at = Some(start + (samples.len() / usize::from(self.channels.max(1))) as i64);
        Ok(Some(Block { start, samples }))
    }
}
