//! Uncompressed PCM WAV and AIFF output: 8 (unsigned in WAV), 16 or 24-bit integer or
//! 32-bit float, mono or stereo. The final path is published only after the
//! sizes and data have been flushed successfully.
use crate::pcm::{self, Pcm};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// A WAV file, or an AIFF one.
pub struct WavWriter {
    out: BufWriter<NamedTempFile>,
    path: PathBuf,
    channels: u16,
    pcm: Pcm,
    aiff: bool,
    /// Header bytes before the samples.
    header: u32,
    bytes: u32,
    scratch: Vec<u8>,
}

impl WavWriter {
    /// Stereo 24-bit.
    pub fn create(path: &Path, rate: u32) -> io::Result<Self> {
        Self::create_with(path, rate, 2, Pcm::Int24)
    }

    pub fn create_with(path: &Path, rate: u32, channels: u16, pcm: Pcm) -> io::Result<Self> {
        Self::open(path, rate, channels, pcm, false)
    }

    /// As After Effects writes it: AIFF, or AIFF-C for floating point.
    pub fn create_aiff(path: &Path, rate: u32, channels: u16, pcm: Pcm) -> io::Result<Self> {
        Self::open(path, rate, channels, pcm, true)
    }

    fn open(path: &Path, rate: u32, channels: u16, pcm: Pcm, aiff: bool) -> io::Result<Self> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut temp = tempfile::Builder::new();
        // Temporary files are the user's alone; this one becomes the export,
        // which others may read (a shared folder).
        #[cfg(unix)]
        temp.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        let mut out = BufWriter::new(temp.tempfile_in(dir)?);
        let align = channels
            .checked_mul(pcm.bytes())
            .filter(|a| *a > 0)
            .ok_or_else(|| io::Error::other("invalid channel count"))?;
        let byte_rate = rate
            .checked_mul(u32::from(align))
            .filter(|r| *r > 0)
            .ok_or_else(|| io::Error::other("invalid sample rate"))?;
        let float = pcm.is_float();
        let made = |out, header| Self {
            out,
            path: path.to_owned(),
            channels,
            pcm,
            aiff,
            header,
            bytes: 0,
            scratch: Vec::new(),
        };
        if aiff {
            let head = aiff_header(rate, channels, pcm);
            out.write_all(&head)?;
            return Ok(made(out, head.len() as u32));
        }
        out.write_all(b"RIFF\0\0\0\0WAVEfmt ")?;
        // Float data: WAVE_FORMAT_IEEE_FLOAT with an empty extension and the
        // `fact` chunk it requires.
        out.write_all(&(if float { 18_u32 } else { 16 }).to_le_bytes())?;
        out.write_all(&(if float { 3_u16 } else { 1 }).to_le_bytes())?;
        out.write_all(&channels.to_le_bytes())?;
        out.write_all(&rate.to_le_bytes())?;
        out.write_all(&byte_rate.to_le_bytes())?;
        out.write_all(&align.to_le_bytes())?;
        out.write_all(&pcm.bits().to_le_bytes())?;
        if float {
            out.write_all(&0_u16.to_le_bytes())?;
            out.write_all(b"fact\x04\0\0\0\0\0\0\0")?;
        }
        out.write_all(b"data\0\0\0\0")?;
        Ok(made(out, if float { 58 } else { 44 }))
    }

    /// Stereo sample frames (a stereo writer).
    pub fn write(&mut self, frames: &[[f32; 2]]) -> io::Result<()> {
        if self.channels != 2 {
            return Err(io::Error::other("the WAV file is not stereo"));
        }
        self.write_interleaved(frames.as_flattened())
    }

    /// Samples interleaved by the writer's channel count.
    pub fn write_interleaved(&mut self, samples: &[f32]) -> io::Result<()> {
        let size = samples.len() as u64 * u64::from(self.pcm.bytes());
        let bytes = u64::from(self.bytes).saturating_add(size);
        if bytes > u64::from(u32::MAX - self.header - 1) {
            return Err(io::Error::other(
                "the sound is too long for this kind of file",
            ));
        }
        self.scratch.clear();
        if self.pcm == Pcm::Int8 && !self.aiff {
            // WAV's 8-bit samples are unsigned.
            self.scratch
                .extend(samples.iter().map(|&s| (pcm::int(s, 8) + 128) as u8));
        } else {
            self.pcm.write(samples, &mut self.scratch);
        }
        if self.aiff {
            // The high byte first.
            let size = usize::from(self.pcm.bytes());
            self.scratch
                .chunks_exact_mut(size)
                .for_each(<[u8]>::reverse);
        }
        self.out.write_all(&self.scratch)?;
        self.bytes = bytes as u32;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<u64> {
        if self.aiff {
            // A chunk has an even length.
            let odd = self.bytes % 2;
            self.out.write_all(&[0][..odd as usize])?;
            let frames = self.bytes / u32::from(self.channels * self.pcm.bytes());
            let sizes = [
                (4, self.bytes + self.header - 8 + odd),
                (22, frames),
                (self.header - 12, self.bytes + 8),
            ];
            for (at, size) in sizes {
                self.out.seek(SeekFrom::Start(at.into()))?;
                self.out.write_all(&size.to_be_bytes())?;
            }
            return self.publish(odd);
        }
        self.out.seek(SeekFrom::Start(4))?;
        self.out
            .write_all(&(self.bytes + self.header - 8).to_le_bytes())?;
        if self.pcm.is_float() {
            let frames = self.bytes / u32::from(self.channels * self.pcm.bytes());
            self.out.seek(SeekFrom::Start(46))?;
            self.out.write_all(&frames.to_le_bytes())?;
        }
        self.out.seek(SeekFrom::Start(u64::from(self.header) - 4))?;
        self.out.write_all(&self.bytes.to_le_bytes())?;
        self.publish(0)
    }

    fn publish(mut self, more: u32) -> io::Result<u64> {
        self.out.flush()?;
        let temp = self.out.into_inner().map_err(|e| e.into_error())?;
        temp.persist(&self.path)?;
        Ok(u64::from(self.bytes) + u64::from(self.header) + u64::from(more))
    }
}

/// Up to the samples, without the sizes.
fn aiff_header(rate: u32, channels: u16, pcm: Pcm) -> Vec<u8> {
    // The rate is a floating point number of 80 bits: the exponent, then 64 bits of which the
    // first is 1.
    let zeros = rate.leading_zeros();
    let exponent = 16383 + 31 - zeros as u16;
    let mantissa = u64::from(rate << zeros) << 32;
    let float = pcm.is_float();
    let mut out = b"FORM\0\0\0\0".to_vec();
    out.extend(if float { b"AIFC" } else { b"AIFF" });
    out.extend(b"COMM");
    out.extend(if float { 44_u32 } else { 18 }.to_be_bytes());
    out.extend(channels.to_be_bytes());
    out.extend([0; 4]);
    out.extend(pcm.bits().to_be_bytes());
    out.extend(exponent.to_be_bytes());
    out.extend(mantissa.to_be_bytes());
    if float {
        out.extend(b"fl32\x1532-bit Floating Point");
    }
    out.extend(b"SSND\0\0\0\0\0\0\0\0\0\0\0\0");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of After Effects 26.2.1, sizes aside.
    #[test]
    fn an_aiff_header_is_after_effects_s() {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let whole = aiff_header(48_000, 2, Pcm::Int16);
        assert_eq!(whole.len(), 54);
        assert_eq!(hex(&whole[20..38]), "0002000000000010400ebb80000000000000");
        let cd = aiff_header(44_100, 1, Pcm::Int8);
        assert_eq!(hex(&cd[20..38]), "0001000000000008400eac44000000000000");
        let float = aiff_header(96_000, 2, Pcm::Float32);
        assert_eq!(float.len(), 80);
        assert_eq!(hex(&float[12..20]), "434f4d4d0000002c");
        assert_eq!(hex(&float[28..42]), "400fbb80000000000000666c3332");
    }

    #[test]
    fn aiff_is_read_back() {
        use crate::audio::{AudioSource, FileAudio};
        let dir = tempfile::tempdir().unwrap();
        let samples: Vec<f32> = (0..999).map(|i| (i as f32 / 40.0).sin() * 0.5).collect();
        for (pcm, near) in [
            (Pcm::Int8, 0.01),
            (Pcm::Int16, 1e-4),
            (Pcm::Int24, 1e-6),
            (Pcm::Float32, 0.0),
        ] {
            let path = dir.path().join(format!("{}.aif", pcm.bits()));
            let mut out = WavWriter::create_aiff(&path, 44_100, 1, pcm).unwrap();
            out.write_interleaved(&samples).unwrap();
            let size = out.finish().unwrap();
            assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
            assert_eq!(size % 2, 0);
            let mut source = FileAudio::open(&path).unwrap();
            assert_eq!(source.info().frame_count, Some(999), "{pcm:?}");
            let read = source.read(0, 2000).unwrap();
            assert_eq!((read.sample_rate, read.samples.len()), (44_100, 999));
            let far = read
                .samples
                .iter()
                .zip(&samples)
                .map(|(a, b)| (a - b).abs());
            assert!(far.fold(0.0, f32::max) <= near, "{pcm:?}");
        }
    }
}
