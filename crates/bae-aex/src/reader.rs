//! Movies imported by general plug-ins. Discovery publishes only descriptions.
//! A decoder holds the process, its input and its mapping for the whole clip.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bae_aex_host::ipc::{
    Depth, FILE_SOUND_BLOCK, FileInfo, FileTime, Runner, RunnerError, WORLD_SLACK,
};
use bae_aex_host::stay::FileFormat;
use bae_gpu::{GpuContext, wgpu};
use bae_media::audio::AudioReader;
use bae_media::{
    AlphaMode, AlphaOutput, AudioInfo, CpuFrame, FrameRate, FrameRequest, GpuFrame, MediaError,
    MediaFormat, MediaFormats, MediaGpu, MediaInfo, MediaKind, MediaSource, PixelAspect,
    PixelFormat, SampleType, VideoInfo,
};

use crate::gpu_frame::{FrameBuffers, FramePasses};

struct Readers {
    runner: PathBuf,
    modules: &'static [(PathBuf, FileFormat)],
    suffixes: Vec<&'static str>,
}

pub(super) fn publish(runner: &Path, mut found: Vec<(PathBuf, FileFormat)>) {
    const STILL: u32 = 8;
    const VIDEO: u32 = 16;
    found.retain(|(_, m)| m.flags[0] & (VIDEO | STILL) == VIDEO && !m.extensions.is_empty());
    if found.is_empty() {
        return;
    }
    // The borrowed extension list lives as long as the startup scan.
    static MODULES: OnceLock<Vec<(PathBuf, FileFormat)>> = OnceLock::new();
    let modules = MODULES.get_or_init(|| found);
    let mut suffixes: Vec<_> = modules
        .iter()
        .flat_map(|(_, m)| m.extensions.iter().map(String::as_str))
        .collect();
    suffixes.sort_unstable();
    suffixes.dedup();
    MediaFormats::install_readers(vec![Arc::new(Readers {
        runner: runner.into(),
        modules,
        suffixes,
    })]);
    bae_gpu::warm_up::request_redraw();
}

impl MediaFormat for Readers {
    fn id(&self) -> &str {
        "aeio"
    }

    fn extensions(&self) -> &[&str] {
        &self.suffixes
    }

    fn sniff(&self, _: &[u8]) -> bool {
        false
    }

    fn is_image(&self) -> bool {
        false
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        self.movie(path, false)?
            .map(|movie| Box::new(movie) as Box<dyn MediaSource>)
            .ok_or_else(|| MediaError::UnsupportedFormat(path.display().to_string()))
    }

    fn open_audio(&self, path: &Path) -> Result<Option<AudioReader>, MediaError> {
        Ok(self.movie(path, true)?.map(|movie| {
            Box::new(Track {
                movie,
                start: 0,
                samples: Vec::new(),
            }) as AudioReader
        }))
    }

    fn priority(&self) -> i32 {
        i32::MIN
    }
}

impl Readers {
    fn movie(&self, path: &Path, sound: bool) -> Result<Option<Movie>, MediaError> {
        const AUDIO: u32 = 32;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let mut failure = None;
        for (plugin, reader) in self.modules {
            if sound && reader.flags[0] & AUDIO == 0 {
                continue;
            }
            if !reader
                .extensions
                .iter()
                .any(|e| e.eq_ignore_ascii_case(ext))
            {
                continue;
            }
            match Movie::open(&self.runner, plugin, reader, path) {
                Ok(movie) if sound && movie.info.audio.is_empty() => continue,
                Ok(movie) => return Ok(Some(movie)),
                Err(e) => {
                    tracing::warn!("AEIO reader {}: {e}", reader.name);
                    failure.get_or_insert(e);
                }
            }
        }
        failure.map_or(Ok(None), Err)
    }
}

fn audio(input: FileInfo) -> Vec<AudioInfo> {
    let (ticks, scale) = input.duration;
    if !input.stereo_pcm || ticks <= 0 || scale == 0 {
        return vec![];
    }
    let frames = (ticks as u64 * 48_000).div_ceil(u64::from(scale));
    if frames > i32::MAX as u64 {
        return vec![];
    }
    vec![AudioInfo {
        sample_rate: 48_000,
        channels: 2,
        frame_count: Some(frames),
        codec: "pcm_s16".into(),
    }]
}

// The mixer owns its own input, so it never waits on or overwrites a
// picture being read by the GPU. Repeated reads can borrow the last window.
struct Track {
    movie: Movie,
    start: u64,
    samples: Vec<f32>,
}

impl bae_media::AudioWindow for Track {
    fn info(&self) -> &AudioInfo {
        &self.movie.info.audio[0]
    }

    fn read_window(&mut self, start: u64, count: u64) -> Result<&[f32], MediaError> {
        let total = self.info().frame_count.unwrap();
        let count = count.min(total.saturating_sub(start));
        if count == 0 {
            return Ok(&[]);
        }
        let end = start + count;
        if start >= self.start && end - self.start <= (self.samples.len() / 2) as u64 {
            return Ok(
                &self.samples[(start - self.start) as usize * 2..(end - self.start) as usize * 2]
            );
        }
        self.samples.clear();
        self.start = start;
        self.samples
            .try_reserve(count as usize * 2)
            .map_err(|e| MediaError::decode(&self.movie.info.path, e))?;
        let mut first = start;
        while first < end {
            let n = (end - first).min(u64::from(FILE_SOUND_BLOCK)) as u32;
            let pcm = self
                .movie
                .runner
                .read_file_sound(self.movie.id, first as u32, n)
                .map_err(|e| MediaError::decode(&self.movie.info.path, e))?;
            self.samples.extend(
                pcm.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| f32::from(i16::from_ne_bytes(pair)) * (1. / 32768.)),
            );
            first += u64::from(n);
        }
        Ok(&self.samples)
    }
}

fn video(input: FileInfo, name: &str) -> Option<VideoInfo> {
    input.argb_bytes()?;
    let (ticks, scale) = input.duration;
    // This path requests an 8-bit world with a straight alpha label.
    if input.depth != 32 || input.alpha?.kind != 0 || input.fps <= 0 || ticks <= 0 || scale == 0 {
        return None;
    }
    let rate = FrameRate::from_fps(f64::from(input.fps) / 65536.0);
    let count =
        (ticks as u64 * u64::from(rate.num)).div_ceil(u64::from(scale) * u64::from(rate.den));
    Some(VideoInfo {
        width: input.size[0] as u32,
        height: input.size[1] as u32,
        pixel_aspect: PixelAspect::SQUARE,
        frame_rate: Some(rate),
        frame_count: Some(count),
        bit_depth: 8,
        sample_type: SampleType::UInt,
        color: Default::default(),
        alpha: AlphaMode::Straight,
        alpha_unlabeled: false,
        matte: [0; 3],
        codec: name.into(),
    })
}

struct Movie {
    buffers: Option<Buffers>,
    runner: Runner,
    id: usize,
    input: FileInfo,
    info: MediaInfo,
}

impl Movie {
    fn open(
        exe: &Path,
        plugin: &Path,
        reader: &FileFormat,
        path: &Path,
    ) -> Result<Self, MediaError> {
        let failed = |e: RunnerError| MediaError::decode(path, e);
        let mut runner = Runner::start_for(exe, plugin).map_err(failed)?;
        runner.watch_cpu(bae_platform::process::cpu_time);
        let current = runner.file_formats(plugin).map_err(failed)?;
        if current.get(reader.index) != Some(reader) {
            return Err(MediaError::decode(path, "AEIO registration changed"));
        }
        let (id, input) = runner.open_file(reader, path).map_err(failed)?;
        let Some(video) = video(input, &reader.name) else {
            let _ = runner.close_file(id);
            return Err(MediaError::decode(
                path,
                "unsupported AEIO input description",
            ));
        };
        Ok(Self {
            buffers: None,
            runner,
            id,
            input,
            info: MediaInfo {
                path: path.into(),
                kind: MediaKind::Movie,
                format: "aeio".into(),
                video: Some(video),
                audio: audio(input),
                timecode: None,
                sequence: None,
            },
        })
    }

    fn read(&mut self, index: i64) -> Result<&[u8], MediaError> {
        let video = self.info.video.as_ref().unwrap();
        let count = video.frame_count.unwrap();
        if index < 0 || index as u64 >= count {
            return Err(MediaError::FrameOutOfRange { index, count });
        }
        let rate = video.frame_rate.unwrap();
        let time = (index as u64 * u64::from(rate.den))
            .try_into()
            .map_err(|_| MediaError::decode(&self.info.path, "AEIO time overflow"))?;
        if let Some(buffers) = &mut self.buffers {
            buffers.finish()?;
        }
        let [scale, step] = crate::effect::ae_time_base(rate);
        let at = FileTime {
            start: (time, rate.num),
            duration: (step as i32, scale),
        };
        self.runner
            .read_file_frame(self.id, self.input, at)
            .map_err(|e| MediaError::decode(&self.info.path, e))
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        if let Some(mut buffers) = self.buffers.take() {
            let _ = buffers.finish();
        }
        let _ = self.runner.close_file(self.id);
    }
}

struct Buffers {
    gpu: Arc<GpuContext>,
    frames: FrameBuffers,
    pending: Option<wgpu::SubmissionIndex>,
}

impl Buffers {
    // Only the next write or close waits for the GPU. The caller can submit
    // work using the returned texture immediately, on the same queue.
    fn finish(&mut self) -> Result<(), MediaError> {
        if let Some(index) = self.pending.take() {
            self.gpu
                .device()
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: None,
                })
                .map_err(|e| MediaError::Unsupported(e.to_string()))?;
        }
        Ok(())
    }
}

fn rgba(pixels: &[u8], width: u32) -> Vec<u8> {
    let stride = Depth::Eight.row_bytes(width);
    let mut out = Vec::<[u8; 4]>::with_capacity(pixels.len() / stride * width as usize);
    for row in pixels.chunks_exact(stride) {
        let (pixels, _) = row[..width as usize * 4].as_chunks::<4>();
        out.extend(pixels.iter().map(|&[a, r, g, b]| [r, g, b, a]));
    }
    out.into_flattened()
}

impl MediaSource for Movie {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn decode_cpu(&mut self, request: &FrameRequest) -> Result<CpuFrame, MediaError> {
        let [width, height] = self.input.size.map(|v| v as u32);
        Ok(CpuFrame {
            width,
            height,
            format: PixelFormat::Rgba8,
            data: rgba(self.read(request.index)?, width),
            alpha: AlphaMode::Straight,
            color: Default::default(),
            pixel_aspect: PixelAspect::SQUARE,
        })
    }

    fn decode_gpu(
        &mut self,
        request: &FrameRequest,
        gpu: &MediaGpu,
    ) -> Result<GpuFrame, MediaError> {
        if request.downscale > 1
            || request.alpha_output != AlphaOutput::Premultiplied
            || request
                .alpha_override
                .is_some_and(|a| a != AlphaMode::Straight)
            || request.invert_alpha
            || request.matte.is_some()
        {
            return gpu.upload(&self.decode_cpu(request)?, request);
        }
        let ctx = gpu.context();
        let [width, height] = self.input.size.map(|v| v as u32);
        let len = self.read(request.index)?.len();
        let memory = self
            .runner
            .frame_memory(len + WORLD_SLACK)
            .map_err(|e| MediaError::decode(&self.info.path, e))?;
        if self
            .buffers
            .as_ref()
            .is_none_or(|b| !Arc::ptr_eq(ctx, &b.gpu))
        {
            self.buffers = Some(Buffers {
                gpu: ctx.clone(),
                frames: FrameBuffers::new(ctx, memory).map_err(MediaError::Unsupported)?,
                pending: None,
            });
        }
        let buffers = self.buffers.as_mut().unwrap();
        let texture = gpu.create_frame_texture(width, height)?;
        let mut encoder = ctx.device().create_command_encoder(&Default::default());
        buffers
            .frames
            .fetch(ctx, &mut encoder, memory, 0..len)
            .map_err(MediaError::Unsupported)?;
        FramePasses::get(ctx).from_ae(
            ctx,
            &mut encoder,
            buffers.frames.target(),
            0,
            [width, height],
            Depth::Eight,
            &texture,
            [0, 0],
        );
        let index = ctx.queue().submit([encoder.finish()]);
        if matches!(buffers.frames, FrameBuffers::Direct(_)) {
            buffers.pending = Some(index);
        }
        Ok(GpuFrame {
            texture,
            alpha: AlphaMode::Premultiplied,
            color: Default::default(),
            pixel_aspect: PixelAspect::SQUARE,
            channels: None,
            part: None,
            ink: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_aex_host::ipc::FileAlpha;

    fn clip() -> FileInfo {
        FileInfo {
            size: [65, 33],
            depth: 32,
            fps: 24 << 16,
            duration: (3, 24),
            stereo_pcm: false,
            alpha: Some(FileAlpha {
                version: 0,
                flags: 0,
                color: [0; 3],
                kind: 0,
            }),
        }
    }

    #[test]
    fn only_a_described_movie_can_be_imported() {
        let mut input = clip();
        let info = video(input, "Reader").unwrap();
        assert_eq!(info.frame_rate, Some(FrameRate::FPS_24));
        assert_eq!(info.frame_count, Some(3));
        assert_eq!(info.alpha, AlphaMode::Straight);
        input.duration.1 = 0;
        assert!(video(input, "Reader").is_none());
        input = clip();
        input.alpha = None;
        assert!(video(input, "Reader").is_none());
        input = clip();
        input.fps = 0;
        assert!(video(input, "Reader").is_none());
    }

    #[test]
    fn pulse_track_uses_the_clip_duration_not_the_last_guard_sample() {
        let mut input = clip();
        assert!(audio(input).is_empty());
        input.stereo_pcm = true;
        assert_eq!(audio(input)[0].frame_count, Some(6000));
        input.duration = (1, 24);
        assert_eq!(audio(input)[0].frame_count, Some(2000));
        input.duration = (1, 0);
        assert!(audio(input).is_empty());
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the installed BAE_AEX_TEST_PULSE example"]
    fn pulse_reader_delivers_the_measured_samples_to_the_mixer() {
        use bae_media::{AudioSource, FileAudio};
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_PULSE").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pulse.b3a");
        std::fs::write(&path, b"BAE3............").unwrap();
        publish(&exe, vec![(plugin, module)]);
        let mut source = FileAudio::open(&path).unwrap();
        assert_eq!(source.info().frame_count, Some(6000));
        let data = source.read(0, 6000).unwrap();
        assert_eq!((data.sample_rate, data.channels), (48000, 2));
        assert_eq!(data.samples.len(), 12_000);
        for (i, &pair) in data.samples.as_chunks::<2>().0.iter().enumerate() {
            let a = (i / 2000 + 1) as f32 / 8.;
            let expected = match i % 2000 {
                0 => [a, 0.],
                1 => [0., -a],
                1998 => [-a, 0.],
                1999 => [0., a],
                _ => [0.; 2],
            };
            assert_eq!(pair, expected, "sample {i}");
        }
        assert_eq!(source.read(5999, 20).unwrap().samples, [0., 0.375]);
        assert_eq!(source.read(1999, 2).unwrap().samples, [0., 0.125, 0.25, 0.]);
        assert!(source.read(6000, 2).unwrap().samples.is_empty());
    }

    #[test]
    fn argb_conversion_skips_the_padding_after_each_row() {
        let mut pixels = vec![127; Depth::Eight.world_bytes(1, 2)];
        pixels[0..4].copy_from_slice(&[128, 255, 0, 0]);
        let row = Depth::Eight.row_bytes(1);
        pixels[row..row + 4].copy_from_slice(&[64, 0, 255, 0]);
        assert_eq!(rgba(&pixels, 1), [255, 0, 0, 128, 0, 255, 0, 64]);
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the installed BAE_AEX_TEST_READER example"]
    fn the_registered_reader_draws_into_the_media_library() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_READER").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("three.b3f");
        let mut bytes = *b"BAE3............";
        bytes[4..].copy_from_slice(&[255, 0, 0, 128, 0, 255, 0, 64, 0, 0, 255, 192]);
        std::fs::write(&path, bytes).unwrap();
        publish(&exe, vec![(plugin, module)]);
        let mut source = formats.open(&path, &Default::default()).unwrap();
        assert_eq!(source.info().video, video(clip(), "BAE Three"));
        let cpu = source.decode_cpu(&FrameRequest::new(0)).unwrap();
        assert_eq!(cpu.pixel(56, 16), &[255, 0, 0, 128]);
        let gpu = MediaGpu::new(GpuContext::new_headless(Default::default()).unwrap());
        let blue = source.decode_gpu(&FrameRequest::new(2), &gpu).unwrap();
        let green = source.decode_gpu(&FrameRequest::new(1), &gpu).unwrap();
        assert!(source.decode_cpu(&FrameRequest::new(3)).is_err());
        drop(source);
        for (frame, i, alpha) in [(blue, 2, 192.), (green, 1, 64.)] {
            let pixels = gpu.read_back(&frame).unwrap();
            let right = pixels.pixel_f32(56, 16);
            assert!((right[3] - alpha / 255.).abs() < 0.001);
            assert_eq!(right[i], right[3]);
            assert_eq!(pixels.pixel_f32(8, 16)[i], 1.);
        }
    }
}
