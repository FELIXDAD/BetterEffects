//! One uncompressed bottom-up DIB stream. Each RIFF has an ix00 index;
//! the first RIFF also has idx1 for legacy readers and a directory of ix00s.
use crate::export::{check_frame_size, convert_frame_cow};
use crate::{
    AlphaMode, CpuFrame, EncodeOutput, EncodeSettings, Encoder, EncoderFormat, MediaError,
    PixelFormat, VideoCodec,
};
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};

const SLOTS: usize = 1024;
const HEADER: u32 = 512 + 16 * SLOTS as u32;
const LIMIT: u32 = 1 << 30;

pub(crate) struct Avi;
impl EncoderFormat for Avi {
    fn id(&self) -> &str {
        "avi"
    }
    fn supports(&self, s: &EncodeSettings) -> bool {
        s.codec == VideoCodec::Avi
    }
    fn create(&self, s: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        s.validate()?;
        let stride = (s.width * 3).next_multiple_of(4);
        let size = stride * s.height;
        let mut file =
            BufWriter::new(File::create(&s.path).map_err(|e| MediaError::write(&s.path, e))?);
        file.seek(SeekFrom::Start(u64::from(HEADER + 12)))
            .map_err(|e| MediaError::write(&s.path, e))?;
        Ok(Box::new(Writer {
            settings: s.clone(),
            file,
            stride,
            size,
            total: 0,
            count: 0,
            start: 0,
            directory: Vec::new(),
            pixels: vec![0; size as usize],
        }))
    }
}

struct Writer {
    settings: EncodeSettings,
    file: BufWriter<File>,
    stride: u32,
    size: u32,
    total: u32,
    count: u32,
    start: u64,
    directory: Vec<[u32; 4]>,
    pixels: Vec<u8>,
}

fn tag(id: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*id)
}

impl Writer {
    fn words(&mut self, data: &[u32]) -> io::Result<()> {
        for n in data {
            self.file.write_all(&n.to_le_bytes())?;
        }
        Ok(())
    }

    fn close_segment(&mut self) -> io::Result<()> {
        let first = self.start == 0;
        let base = self.start + if first { u64::from(HEADER) } else { 12 };
        let (size, n) = (self.size, self.count);
        let step = size + 8;
        let pos = base + 12 + u64::from(n * step);
        let chunk = tag(b"00db");
        self.words(&[
            tag(b"ix00"),
            24 + n * 8,
            0x01000002,
            n,
            chunk,
            base as u32,
            (base >> 32) as u32,
            0,
        ])?;
        for i in 0..n {
            self.words(&[20 + i * step, size])?;
        }
        self.directory
            .push([pos as u32, (pos >> 32) as u32, 32 + n * 8, n]);
        if first {
            self.words(&[tag(b"idx1"), 16 * n])?;
            for i in 0..n {
                self.words(&[chunk, 16, 4 + i * step, size])?;
            }
        }
        let end = self.file.stream_position()?;
        let riff = (end - self.start - 8) as u32;
        self.file.seek(SeekFrom::Start(self.start))?;
        self.words(&[
            tag(b"RIFF"),
            riff,
            tag(if first { b"AVI " } else { b"AVIX" }),
        ])?;
        self.file.seek(SeekFrom::Start(base))?;
        self.words(&[tag(b"LIST"), 4 + n * step, tag(b"movi")])?;
        self.start = end;
        self.count = 0;
        Ok(())
    }

    fn finish_file(&mut self) -> io::Result<()> {
        self.close_segment()?;
        self.file.seek(SeekFrom::Start(12))?;
        let (s, size) = (&self.settings, self.size);
        let (w, h, r) = (s.width, s.height, s.frame_rate);
        let micros = (1e6 / r.as_f64()).round() as u32;
        let speed = (size as f64 * r.as_f64()).ceil() as u32;
        let frames = self.total;
        self.words(&[tag(b"LIST"), HEADER - 20, tag(b"hdrl")])?;
        self.words(&[
            tag(b"avih"),
            56,
            micros,
            speed,
            0,
            16,
            self.directory[0][3],
            0,
            1,
            size,
            w,
            h,
            0,
            0,
            0,
            0,
        ])?;
        self.words(&[tag(b"LIST"), HEADER - 96 - 268, tag(b"strl")])?;
        self.words(&[
            tag(b"strh"),
            56,
            tag(b"vids"),
            tag(b"DIB "),
            0,
            0,
            0,
            r.den,
            r.num,
            0,
            frames,
            size,
            u32::MAX,
            0,
            0,
            w | (h << 16),
        ])?;
        self.words(&[tag(b"strf"), 40, 40, w, h, 0x00180001, 0, size, 0, 0, 0, 0])?;
        self.words(&[
            tag(b"indx"),
            24 + SLOTS as u32 * 16,
            4,
            self.directory.len() as u32,
            tag(b"00db"),
            0,
            0,
            0,
        ])?;
        for i in 0..self.directory.len() {
            let entry = self.directory[i];
            self.words(&entry)?;
        }
        self.file.seek(SeekFrom::Start(u64::from(HEADER - 268)))?;
        self.words(&[tag(b"LIST"), 260, tag(b"odml"), tag(b"dmlh"), 248, frames])?;
        self.file.flush()
    }

    fn append(&mut self) -> io::Result<()> {
        // Bound both the RIFF size and the time spent emitting a tiny frame's index.
        if self.count >= (LIMIT - HEADER - 64) / (self.size + 32) || self.count >= 1_000_000 {
            if self.directory.len() + 1 == SLOTS {
                return Err(io::Error::other("AVI index full"));
            }
            self.close_segment()?;
            self.file.seek(SeekFrom::Start(self.start + 24))?;
        }
        self.words(&[tag(b"00db"), self.size])?;
        self.file.write_all(&self.pixels)?;
        self.count += 1;
        self.total += 1;
        Ok(())
    }
}

impl Encoder for Writer {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }
    fn frames_written(&self) -> u64 {
        self.total.into()
    }
    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        check_frame_size(&self.settings, frame)?;
        let frame = convert_frame_cow(frame, PixelFormat::Rgba8, AlphaMode::Opaque);
        let rows = frame.data.chunks_exact(frame.width as usize * 4);
        for (src, dst) in rows
            .rev()
            .zip(self.pixels.chunks_exact_mut(self.stride as usize))
        {
            for (p, q) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0)
            {
                q.copy_from_slice(&[p[2], p[1], p[0]]);
            }
        }
        self.append()
            .map_err(|e| MediaError::write(&self.settings.path, e))
    }
    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        self.finish_file()
            .map_err(|e| MediaError::write(&self.settings.path, e))?;
        Ok(EncodeOutput {
            files: vec![self.settings.path],
            frames: self.total.into(),
            ..Default::default()
        })
    }
    fn abort(self: Box<Self>) {
        drop(self.file);
        let _ = std::fs::remove_file(self.settings.path);
    }
}
