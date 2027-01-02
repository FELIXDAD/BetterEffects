//! The lifetime of the shared output buffer. Only the runner builds AEIO specs.
use super::*;
use crate::service::{Op, UNAVAILABLE};
use serde_json::Value;

impl Runner {
    /// Check that this runner registered the same module as the initial scan.
    pub fn check_format(&mut self, plugin: &Path, format: &FileFormat) -> Result<(), RunnerError> {
        if self
            .discover_formats(plugin, format.register6)?
            .get(format.index)
            != Some(format)
        {
            return Err(RunnerError::Failed("file registration changed".into()));
        }
        Ok(())
    }

    fn configure_file(
        &mut self,
        format: &FileFormat,
        mut data: Value,
    ) -> Result<Reply, RunnerError> {
        if data[0] == "options" && !self.for_user {
            return Err(RunnerError::Failed(
                "plug-in dialog requires a user action".into(),
            ));
        }
        self.set_service("io", move |call, _| {
            if call.op == Op::Read && call.path == "io/file" && !data.is_null() {
                Ok((data.take(), None))
            } else {
                Err(UNAVAILABLE)
            }
        });
        self.loads(&Request::OpenFile(format.index, format.signature, None))
    }

    /// The caller checks that the result is a sibling of the selected file.
    pub fn import_file(
        &mut self,
        format: &FileFormat,
        data: Value,
    ) -> Result<PathBuf, RunnerError> {
        match self.configure_file(format, data)? {
            Reply::FileData(Value::String(path)) => Ok(path.into()),
            other => Err(other.unexpected()),
        }
    }

    /// Call the options dialog only as a result of an explicit user action.
    pub fn movie_options(
        &mut self,
        format: &FileFormat,
        data: Value,
    ) -> Result<Option<Vec<u8>>, RunnerError> {
        match self.configure_file(format, data)? {
            Reply::FileData(Value::String(bytes)) => bae_model::base64_bytes::decode(&bytes)
                .map(Some)
                .map_err(|why| RunnerError::Failed(why.into())),
            Reply::Done => Ok(None),
            other => Err(other.unexpected()),
        }
    }

    /// Check the runner's returned layout before allocating the shared buffer.
    pub fn begin_movie(
        mut self,
        format: &FileFormat,
        size: [u32; 2],
        rate: bae_model::FrameRate,
        with_audio: bool,
        data: Value,
    ) -> Result<MovieEncoder, RunnerError> {
        let invalid = || RunnerError::Failed("invalid AEIO movie dimensions, rate or audio".into());
        let len = format
            .movie
            .and_then(|m| m.argb_bytes(size))
            .ok_or_else(invalid)?;
        let reply = self.configure_file(format, data)?;
        let Reply::FileData(mut layout) = reply else {
            return Err(reply.unexpected());
        };
        let number = |v: &Value| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or_default()
        };
        let clock = bae_model::FrameRate {
            num: number(&layout[0]),
            den: number(&layout[1]),
        };
        if clock.num == 0
            || clock.den == 0
            || rate.num == 0
            || rate.den == 0
            || (clock.as_f64() - rate.as_f64()).abs() >= 0.001
            || layout.get(2).is_none_or(|a| a.is_null() == with_audio)
        {
            return Err(invalid());
        }
        let sound = if with_audio {
            let a = &mut layout[2];
            let rate = number(&a[0]);
            let channels = number(&a[1]);
            if !(8000..=192000).contains(&rate)
                || !matches!(channels, 1 | 2)
                || !matches!(
                    a[2].as_str(),
                    Some(
                        "pcm_s8"
                            | "pcm_u8"
                            | "pcm_s16le"
                            | "pcm_u16le"
                            | "pcm_s32le"
                            | "pcm_u32le"
                            | "pcm_f32le"
                    )
                )
            {
                return Err(invalid());
            }
            let Value::String(codec) = a[2].take() else {
                return Err(invalid());
            };
            Some((rate, channels as u16, codec))
        } else {
            None
        };
        let audio = sound.as_ref().map_or(0, |(rate, channels, _)| {
            *rate as usize * usize::from(*channels) * 4
        });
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
    sound: Option<(u32, u16, String)>,
    runner: Runner,
    size: [u32; 2],
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl MovieEncoder {
    /// Not necessarily the layout requested before InitOutputSpec.
    pub fn layout(&self) -> Option<&(u32, u16, String)> {
        self.sound.as_ref()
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

    /// Lend interleaved floats for up to one second. The runner packs the
    /// negotiated PCM layout in-place before borrowing the block to the plug-in.
    pub fn sound(&mut self, samples: &[f32]) -> Result<(), RunnerError> {
        let Some(&(rate, channels, _)) = self.layout() else {
            return Err(RunnerError::Failed("silent AEIO movie".into()));
        };
        let channels = usize::from(channels);
        if samples.is_empty()
            || samples.len() > rate as usize * channels
            || !samples.len().is_multiple_of(channels)
        {
            return Err(RunnerError::Failed("invalid AEIO audio block".into()));
        }
        let map = &mut self
            .runner
            .shm
            .as_mut()
            .expect("reserved by begin_movie")
            .map;
        for (dst, sample) in map.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
            *dst = sample.to_ne_bytes();
        }
        self.send_part(Some((samples.len() / channels) as u32))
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
            other => Err(other.unexpected()),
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
            other => Err(other.unexpected()),
        }
    }
}
