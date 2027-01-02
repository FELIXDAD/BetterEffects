//! Mix once per requested audio block; deliver the samples in video timestamp order.
use super::{CompEvaluator, ExportJob, RenderError, media_error};
use bae_media::audio::time_to_sample;
use bae_media::mix::{AudioMix, Switches};
use bae_model::Time;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

struct Writing<'a>(Option<&'a AtomicBool>);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        if let Some(flag) = self.0 {
            flag.store(false, Ordering::Relaxed);
        }
    }
}

pub(super) struct ExportAudio {
    pub(super) cancel: Option<Arc<AtomicBool>>,
    pub(super) writing: Option<Arc<AtomicBool>>,
    mix: AudioMix,
    times: Vec<Time>,
    frame_duration: Time,
    block_samples: i64,
    next_movie_frame: usize,
    first: i64,
    pcm: Vec<[f32; 2]>,
    /// Output sample rate and channels (mono mixes left and right down).
    rate: u32,
    channels: u16,
    /// Samples handed to the writer, interleaved by `channels`.
    out: Vec<f32>,
}

impl ExportAudio {
    pub(super) fn new(job: &ExportJob<'_>, evaluator: &dyn CompEvaluator) -> Self {
        // Bound working memory for exceptionally long user-entered durations.
        const MAX_SAMPLES: i64 = (32 << 20) / 8;
        let duration = if job.settings.audio_block > Time::ZERO {
            job.settings.audio_block
        } else {
            job.rate.frame_duration()
        };
        let rate = job.settings.audio.rate.max(1);
        Self {
            cancel: None,
            writing: None,
            mix: AudioMix::with_switches(
                job.stage,
                job.comp,
                &|a| evaluator.footage_file(a),
                Switches {
                    solo: evaluator.solo_counts(),
                    guides: evaluator.guides_count(),
                },
            ),
            times: job.times.iter().map(|&(_, t)| t).collect(),
            frame_duration: job.rate.frame_duration(),
            block_samples: time_to_sample(duration, rate).clamp(1, MAX_SAMPLES),
            first: 0,
            next_movie_frame: 0,
            pcm: Vec::new(),
            rate,
            channels: job.settings.audio.channels.clamp(1, 2),
            out: Vec::new(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.mix.is_empty()
    }

    /// Feed audio one second ahead of video so interleaved PCM movie writers
    /// can accept the next video frame (#793).
    pub(super) fn push_ahead_of(
        &mut self,
        index: usize,
        encoder: &mut dyn bae_media::Encoder,
    ) -> Result<(), RenderError> {
        if encoder.settings().codec == bae_media::VideoCodec::Installed {
            if index == 0
                && let Some(a) = encoder.settings().audio.as_ref()
            {
                self.movie_audio(
                    encoder.settings().frame_rate,
                    a.sample_rate,
                    a.channels,
                    |block| encoder.push_audio(block).map_err(media_error),
                )?;
                encoder.end_audio().map_err(media_error)?;
            }
            return Ok(());
        }
        // AVI pairs exactly one frame's audio (including all mix blocks)
        // with each DIB. Preserve the sample boundaries even across edits.
        let lead = if encoder.settings().codec == bae_media::VideoCodec::Avi {
            1
        } else {
            (1.0 / self.frame_duration.as_seconds().max(1e-6)).ceil() as usize
        };
        let end = index.saturating_add(lead.max(1)).min(self.times.len());
        if self.next_movie_frame >= end {
            return Ok(());
        }
        let (sample_rate, channels) = (self.rate, self.channels);
        while self.next_movie_frame < end {
            self.frame(self.next_movie_frame, |samples| {
                encoder
                    .push_audio(&bae_media::AudioBuffer {
                        sample_rate,
                        channels,
                        samples: samples.to_vec(),
                    })
                    .map_err(media_error)
            })?;
            self.next_movie_frame += 1;
        }
        if self.next_movie_frame == self.times.len() {
            encoder.end_audio().map_err(media_error)?;
        }
        Ok(())
    }

    // AE sends complete seconds, then the short last block, before video.
    // Ask the project mixer for the negotiated rate directly. The allocated
    // stereo buffer doubles as interleaved output, including mono in place.
    fn movie_audio(
        &mut self,
        clock: bae_model::FrameRate,
        rate: u32,
        channels: u16,
        mut emit: impl FnMut(&bae_media::AudioBuffer) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        if clock.num == 0
            || clock.den == 0
            || !(8000..=192000).contains(&rate)
            || !matches!(channels, 1 | 2)
        {
            return Err(RenderError::Other("unsupported movie audio".into()));
        }
        let writing = Writing(self.writing.as_deref());
        if let Some(flag) = writing.0 {
            flag.store(true, Ordering::Relaxed);
        }
        let mut block = bae_media::AudioBuffer {
            sample_rate: rate,
            channels,
            samples: Vec::with_capacity(rate as usize * 2),
        };
        let mut done = 0i64;
        let mut frames = 0usize;
        let mut used = 0usize;
        let mut remaining = self.times.as_slice();
        while let Some((&start, rest)) = remaining.split_first() {
            frames += 1;
            remaining = rest;
            let mut end = start + self.frame_duration;
            while let Some((&time, rest)) = remaining.split_first() {
                if time != end {
                    break;
                }
                frames += 1;
                remaining = rest;
                end += self.frame_duration;
            }
            // Include every sample whose start lies in the output interval.
            // Use one cumulative boundary even across cuts. For example,
            // 3000/23976 s at 48 kHz includes sample 6006.
            let count = (frames as u128 * u128::from(clock.den) * u128::from(rate))
                .div_ceil(u128::from(clock.num));
            let stop = i64::try_from(count)
                .map_err(|_| RenderError::Other("movie audio duration overflow".into()))?;
            let mut from = time_to_sample(start, rate);
            while done < stop {
                let n = ((stop - done) as usize).min(rate as usize - used);
                let first = used * 2;
                used += n;
                block.samples.resize(used * 2, 0.);
                let (stereo, _) = block.samples[first..].as_chunks_mut::<2>();
                // Keep the full second for the plugin but let Stop interrupt the mix.
                for part in stereo.chunks_mut(rate as usize / 8) {
                    if self
                        .cancel
                        .as_ref()
                        .is_some_and(|c| c.load(Ordering::Relaxed))
                    {
                        return Err(RenderError::Canceled);
                    }
                    self.mix.render(from, rate, part).map_err(media_error)?;
                    from += part.len() as i64;
                }
                done += n as i64;
                if used == rate as usize || (done == stop && remaining.is_empty()) {
                    if channels == 1 {
                        mix_mono(&mut block.samples);
                    }
                    emit(&block)?;
                    block.samples.clear();
                    used = 0;
                }
            }
        }
        Ok(())
    }

    pub(super) fn frame(
        &mut self,
        index: usize,
        mut write: impl FnMut(&[f32]) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        let rate = self.rate;
        let time = self.times[index];
        let mut offset = time_to_sample(time, rate);
        let end = time_to_sample(time + self.frame_duration, rate);
        while offset < end {
            if !(self.first..self.first + self.pcm.len() as i64).contains(&offset) {
                // Stop mixing at a cut or at the end of the selected work area.
                let limit = offset + self.block_samples;
                let mut until = time + self.frame_duration;
                for &next in &self.times[index + 1..] {
                    if time_to_sample(until, rate) >= limit || next != until {
                        break;
                    }
                    until += self.frame_duration;
                }
                let count = time_to_sample(until, rate).min(limit) - offset;
                self.pcm.resize(count as usize, [0.0; 2]);
                self.mix
                    .render(offset, rate, &mut self.pcm)
                    .map_err(media_error)?;
                self.first = offset;
            }
            let start = (offset - self.first) as usize;
            let count = (self.pcm.len() - start).min((end - offset) as usize);
            let block = &self.pcm[start..start + count];
            self.out.clear();
            if self.channels == 1 {
                self.out.extend(block.iter().map(|[l, r]| (l + r) * 0.5));
            } else {
                self.out.extend_from_slice(block.as_flattened());
            }
            write(&self.out)?;
            offset += count as i64;
        }
        Ok(())
    }
}

fn mix_mono(samples: &mut Vec<f32>) {
    let n = samples.len() / 2;
    for i in 0..n {
        samples[i] = (samples[2 * i] + samples[2 * i + 1]) * 0.5;
    }
    samples.truncate(n);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::FrameRate;

    const RATE: u32 = 48_000;

    #[test]
    fn movie_audio_matches_the_observed_one_second_blocks() {
        let d = FrameRate::FPS_24.frame_duration();
        let mut audio = ExportAudio {
            mix: AudioMix::default(),
            writing: Some(Arc::default()),
            cancel: Some(Arc::default()),
            times: (0..27).map(|i| Time(i * d.flicks())).collect(),
            frame_duration: d,
            block_samples: 1,
            first: 0,
            next_movie_frame: 0,
            pcm: vec![],
            out: vec![],
            rate: RATE,
            channels: 2,
        };
        for (rate, channels, last) in [(48000, 2, 6000), (48000, 1, 6000), (44100, 1, 5513)] {
            let mut counts = vec![];
            audio
                .movie_audio(FrameRate::FPS_24, rate, channels, |block| {
                    assert_eq!((block.sample_rate, block.channels), (rate, channels));
                    counts.push(block.frames());
                    Ok(())
                })
                .unwrap();
            assert_eq!(counts, [rate as usize, last]);
        }
        let writing = audio.writing.clone().unwrap();
        let cancel = audio.cancel.clone().unwrap();
        assert!(!writing.load(Ordering::Relaxed));
        let times = std::mem::take(&mut audio.times);
        let d = FrameRate::FPS_23_976.frame_duration();
        audio.frame_duration = d;
        audio.times = vec![Time::ZERO, d, d + d];
        let mut counts = Vec::new();
        audio
            .movie_audio(FrameRate::new(23_976, 1_000), RATE, 2, |block| {
                counts.push(block.frames());
                Ok(())
            })
            .unwrap();
        assert_eq!(counts, [6007]);
        audio.times = times;
        audio.frame_duration = FrameRate::FPS_24.frame_duration();
        let result = audio.movie_audio(FrameRate::FPS_24, RATE, 2, |_| {
            assert!(writing.load(Ordering::Relaxed));
            assert!(!cancel.swap(true, Ordering::Relaxed));
            Ok(())
        });
        assert!(matches!(result, Err(RenderError::Canceled)));
        assert!(!writing.load(Ordering::Relaxed));
        let mut samples = vec![0.25, -0.125, 0.5, 0.5];
        mix_mono(&mut samples);
        assert_eq!(samples, [0.0625, 0.5]);
    }

    #[test]
    fn fractional_frames_share_blocks_and_stop_at_a_cut() {
        let rate = FrameRate::from_fps(29.97);
        let d = rate.frame_duration();
        let times = vec![Time::ZERO, d, d + d, Time::ONE_SECOND];
        let mut audio = ExportAudio {
            mix: AudioMix::default(),
            writing: None,
            cancel: None,
            times,
            frame_duration: d,
            block_samples: 3000,
            first: 0,
            next_movie_frame: 0,
            pcm: Vec::new(),
            rate: RATE,
            channels: 2,
            out: Vec::new(),
        };
        let mut written = 0;
        for i in 0..4 {
            audio
                .frame(i, |samples| {
                    written += samples.len() / 2;
                    Ok(())
                })
                .unwrap();
            if i == 0 {
                assert_eq!(audio.pcm.len(), 3000);
            }
            if i == 2 {
                assert_eq!(
                    audio.first + audio.pcm.len() as i64,
                    time_to_sample(d + d + d, RATE)
                );
            }
        }
        let last = time_to_sample(Time::ONE_SECOND + d, RATE) - i64::from(RATE);
        assert_eq!(written as i64, time_to_sample(d + d + d, RATE) + last);
    }
}
