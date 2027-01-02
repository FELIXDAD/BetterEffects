//! Plain file settings and the lifetime of a single shared output buffer.
use super::*;

/// The interleaved layout agreed with this output module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieSound {
    /// AEIO encoding: 1 unsigned, 2 signed, 3 floating point.
    pub encoding: i16,
    /// Samples per second, per channel.
    pub rate: u32,
    /// Mono or stereo.
    pub channels: u16,
    /// Bytes per channel sample.
    pub bytes: u16,
}
impl MovieSound {
    /// Exact PCM type accepted by this module.
    pub fn codec(self) -> Option<&'static str> {
        Some(match (self.encoding, self.bytes) {
            (1, 1) => "pcm_u8",
            (1, 2) => "pcm_u16le",
            (1, 4) => "pcm_u32le",
            (2, 1) => "pcm_s8",
            (2, 2) => "pcm_s16le",
            (2, 4) => "pcm_s32le",
            (3, 4) => "pcm_f32le",
            _ => return None,
        })
    }

    /// One second at most (192 kHz, stereo, 32-bit = 1536000 bytes).
    pub fn len_for(self, samples: u32) -> Option<usize> {
        ((1..=self.rate).contains(&samples)
            && (8_000..=192_000).contains(&self.rate)
            && matches!(self.channels, 1 | 2)
            && self.codec().is_some())
        .then(|| samples as usize * usize::from(self.channels) * usize::from(self.bytes))
    }
}

/// The RGB representation already produced by the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovieAlpha {
    /// 24-bit RGB output. The 8bpc world keeps premultiplied color and coverage.
    Rgb,
    /// 32-bit ARGB with unassociated color.
    Straight,
    /// 32-bit ARGB over black.
    Premultiplied,
}

/// Exact output timeline, independent of the legacy 16.16 rate and of
/// the zero-based frame and sample indices passed to the encoder.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MovieTiming {
    /// Number of the first frame requested by the queue.
    pub first: i64,
    /// Original rational rate before fixed-point conversion.
    pub rate: bae_model::FrameRate,
}

/// Composition picture metadata carried into each output spec.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct MoviePicture {
    /// Horizontal scale as a ratio. An absent value means square pixels.
    pub aspect: Option<[u32; 2]>,
    /// Composition poster time.
    pub poster: bae_model::Time,
    /// Drop-frame numbering.
    pub drop_frame: bool,
}

/// Plain settings shared by the separate editor and encoder processes.
#[derive(Debug, Serialize, Deserialize)]
pub struct MovieSpec {
    /// Registration to recheck in the new runner.
    pub format: FileFormat,
    /// Proposed file in the editor or staging file for the encoder.
    pub path: PathBuf,
    /// Size after scaling and crop.
    pub size: [u32; 2],
    /// Signed 16.16 frame rate.
    pub fps: i32,
    /// Time queries on both the settings and render copies.
    pub timing: MovieTiming,
    /// Number of pictures in the current export range, when known.
    pub frames: Option<u64>,
    /// Display metadata shared by both specs.
    #[serde(default)]
    pub picture: MoviePicture,
    /// Optional RGB output code points including full-range flag.
    #[serde(default)]
    pub cicp: Option<[u8; 4]>,
    /// ICC bytes for the output plug-in. Never a runner profile handle.
    #[serde(default, with = "bae_model::base64_bytes")]
    pub icc: Vec<u8>,
    /// Same association for the output label and the mapped pixels.
    pub alpha: MovieAlpha,
    /// None for a silent movie.
    pub sound: Option<MovieSound>,
    /// Private flattened data.
    #[serde(with = "bae_model::base64_bytes")]
    pub options: Vec<u8>,
}

/// One ordinary file import. The runner receives no project handles.
#[derive(Debug, Serialize, Deserialize)]
pub struct FileImport {
    /// File selected by the user.
    pub path: PathBuf,
    /// None for a still, otherwise whether members are sorted by name.
    pub sequence: Option<bool>,
    /// Inclusive first and last file numbers, when restricted.
    pub range: Option<(i64, i64)>,
}

impl Runner {
    /// Call the options dialog only as a result of an explicit user action.
    pub fn movie_options(&mut self, spec: MovieSpec) -> Result<Option<Vec<u8>>, RunnerError> {
        if !self.for_user {
            return Err(RunnerError::Failed(
                "plug-in dialog requires a user action".into(),
            ));
        }
        match self.loads(&Request::OpenFile(FileOpen::Options(Box::new(spec))))? {
            Reply::OpenedFile(FileOpened::Options(data)) => Ok(Some(data)),
            Reply::Done => Ok(None),
            other => Err(RunnerError::Failed(format!("unexpected reply {other:?}"))),
        }
    }

    /// Reserve a single shared world for the whole export. Consuming this
    /// runner keeps any other requests from swapping out the frame memory.
    pub fn begin_movie(mut self, spec: MovieSpec) -> Result<MovieEncoder, RunnerError> {
        let MovieSpec {
            size, fps, sound, ..
        } = spec;
        let len = spec
            .format
            .movie
            .and_then(|m| m.argb_bytes(size))
            .filter(|_| fps > 0)
            .ok_or_else(|| RunnerError::Failed("invalid AEIO movie dimensions or rate".into()))?;
        let declared = spec.timing.rate.as_f64();
        let ask = Request::OpenFile(FileOpen::Write(Box::new(spec)));
        let (sound, clock) = match self.loads(&ask)? {
            Reply::OpenedFile(FileOpened::Writer(actual, clock))
                if actual.is_some() == sound.is_some()
                    && clock.num != 0
                    && clock.den != 0
                    && (clock.as_f64() - declared).abs() < 0.001 =>
            {
                (actual, clock)
            }
            other => return Err(RunnerError::Failed(format!("unexpected reply {other:?}"))),
        };
        let audio = match sound {
            Some(s) => s
                .len_for(s.rate)
                .ok_or_else(|| RunnerError::Failed("invalid AEIO audio".into()))?,
            None => 0,
        };
        // Unlike a preview, this process owns only the current staging file.
        // On Stop we can abandon a non-cooperative writer immediately.
        self.patience.min = Duration::ZERO;
        self.patience.every = Duration::from_millis(125);
        self.frame_memory(len.max(audio) + WORLD_SLACK + 1)?;
        *self.shm.as_mut().unwrap().map.last_mut().unwrap() = 0;
        Ok(MovieEncoder {
            runner: self,
            size,
            clock,
            sound,
            cancel: None,
        })
    }
}

/// One writer, with a fixed mapping owned until its last reply.
pub struct MovieEncoder {
    /// Time base accepted by the writer, including fractional frame rates.
    pub clock: bae_model::FrameRate,
    sound: Option<MovieSound>,
    runner: Runner,
    size: [u32; 2],
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl MovieEncoder {
    /// Not necessarily the layout requested before InitOutputSpec.
    pub fn layout(&self) -> Option<MovieSound> {
        self.sound
    }
    /// Share the render queue's stop flag, including while closing the file.
    pub fn set_cancel(&mut self, cancel: Arc<std::sync::atomic::AtomicBool>) {
        self.cancel = Some(cancel.clone());
        self.runner.set_wanted(Some(Arc::new(move || {
            !cancel.load(std::sync::atomic::Ordering::Relaxed)
        })));
    }

    /// Swizzle the borrowed rows directly into the runner's shared frame.
    /// Wait for AddFrame to return before releasing the mapping for reuse.
    pub fn append(&mut self, stride: usize, rows: &[u8]) -> Result<(), RunnerError> {
        let r = &mut self.runner;
        let shm = r.shm.as_mut().expect("reserved by begin_movie");
        crate::pixel::rgba8_into_argb(
            self.size,
            stride,
            rows,
            Depth::Eight.row_bytes(self.size[0]),
            &mut shm.map,
        )
        .map_err(|e| RunnerError::Failed(e.to_string()))?;
        self.send_part(None)
    }

    /// Convert a bounded PCM block straight into the shared area. The
    /// previous frame is no longer borrowed after the synchronous reply.
    pub fn sound(&mut self, samples: u32, fill: impl FnOnce(&mut [u8])) -> Result<(), RunnerError> {
        let len = self
            .sound
            .and_then(|s| s.len_for(samples))
            .ok_or_else(|| RunnerError::Failed("invalid AEIO audio block".into()))?;
        fill(
            &mut self
                .runner
                .shm
                .as_mut()
                .expect("reserved by begin_movie")
                .map[..len],
        );
        self.send_part(Some(samples))
    }

    fn send_part(&mut self, samples: Option<u32>) -> Result<(), RunnerError> {
        let read = FileRead::Write(samples);
        self.check_cancel()?;
        let r = &mut self.runner;
        let ask = Request::ReadFile {
            id: 0,
            read,
            shm: (!r.mapped).then(|| r.shm.as_ref().unwrap().spec()),
        };
        r.told_where = true;
        let reply = r.exchange_frame(&ask);
        self.check_cancel()?;
        match reply? {
            Reply::Rendered => {
                self.runner.mapped = true;
                Ok(())
            }
            other => Err(RunnerError::Failed(format!("unexpected reply {other:?}"))),
        }
    }

    fn check_cancel(&self) -> Result<(), RunnerError> {
        if self
            .cancel
            .as_ref()
            .is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        {
            return Err(RunnerError::Cancelled);
        }
        Ok(())
    }

    /// End and flush before the caller can replace a previous export.
    pub fn finish(mut self) -> Result<(), RunnerError> {
        self.check_cancel()?;
        let reply = self.runner.exchange_frame(&Request::CloseFile(0));
        self.check_cancel()?;
        match reply? {
            Reply::Done => Ok(()),
            other => Err(RunnerError::Failed(format!("unexpected reply {other:?}"))),
        }
    }
}
