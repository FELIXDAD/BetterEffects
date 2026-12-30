//! Direct, synchronous Microsoft AVC encoding. The MP4 writer sees the final
//! parameter sets only after the first IDR. Never mutate the connected encoder.
use super::*;
use crate::AudioBuffer;
use std::mem::ManuallyDrop;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

pub(crate) struct SoftwareH264;

impl EncoderFormat for SoftwareH264 {
    fn id(&self) -> &str {
        "mf-software-h264"
    }

    fn supports(&self, s: &EncodeSettings) -> bool {
        s.codec == VideoCodec::H264
            && !s.constant_bit_rate
            && s.bit_depth == 8
            && !s.has_alpha()
            && s.path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
            && encoder_available(s.codec)
            && SOFTWARE_H264_ONLY.get() == Some(&true)
    }

    fn create(&self, s: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        match Direct::open(s) {
            Ok(encoder) => Ok(Box::new(encoder)),
            Err(error) => {
                tracing::warn!("Software H.264 unavailable ({error}), using Sink Writer");
                MfWriterFormat.create(s)
            }
        }
    }
}

enum Pending {
    Audio(AudioBuffer),
    Video(Vec<u8>),
}

struct Direct {
    mft: Option<IMFTransform>,
    sink: Option<Writer>,
    platform: Platform,
    settings: EncodeSettings,
    output_size: u32,
    pending: Vec<Pending>,
    bytes: usize,
    nv12: Vec<u8>,
    submitted: i64,
    zero: i64,
    header: Vec<u8>,
}

// SAFETY: the synchronous Microsoft encoder is used serially in the MTA,
// whose lifetime is held by Platform. No apartment-bound callbacks.
unsafe impl Send for Direct {}

fn unsupported() -> MediaError {
    MF_E_UNSUPPORTED_SERVICE.into()
}

impl Direct {
    fn open(s: &EncodeSettings) -> Result<Self, MediaError> {
        let platform = Platform::new()?;
        let input = platform.video_type(&MFVideoFormat_NV12)?;
        let output = platform.video_type(&MFVideoFormat_H264)?;
        let bitrate = u32::try_from(s.bit_rate.unwrap_or(16_000_000)).map_err(|_| unsupported())?;
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let workers = (cores / 2).min(s.threads.unwrap_or(8)).clamp(1, 8) as u32;
        // SAFETY: both types and all codec property values live through negotiation.
        let (mft, output_size) = unsafe {
            let mft: IMFTransform =
                CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let api: ICodecAPI = mft.cast()?;
            for ty in [&input, &output] {
                ty.SetUINT64(&MF_MT_FRAME_SIZE, pack(s.width, s.height))?;
                ty.SetUINT64(&MF_MT_FRAME_RATE, pack(s.frame_rate.num, s.frame_rate.den))?;
                ty.SetUINT64(
                    &MF_MT_PIXEL_ASPECT_RATIO,
                    pack(s.pixel_aspect.num, s.pixel_aspect.den),
                )?;
                ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                super::super::color::write(ty, &s.color)?;
                ty.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            }
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, s.width)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let gop = s.effective_keyframe_interval().ok_or_else(unsupported)?;
            output.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, gop)?;
            let options = [
                (CODECAPI_AVEncNumWorkerThreads, workers),
                (
                    CODECAPI_AVEncCommonRateControlMode,
                    eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32,
                ),
                (CODECAPI_AVEncCommonMeanBitRate, bitrate),
                (CODECAPI_AVEncMPVGOPSize, gop),
                (CODECAPI_AVEncMPVDefaultBPictureCount, 2),
                (CODECAPI_AVEncCommonQualityVsSpeed, 67),
            ];
            api.SetValue(&CODECAPI_AVLowLatencyMode, &false.into())?;
            api.SetValue(&CODECAPI_AVEncH264CABACEnable, &true.into())?;
            for (key, value) in options {
                api.SetValue(&key, &value.into())?;
            }
            mft.SetOutputType(0, &output, 0)?;
            mft.SetInputType(0, &input, 0)?;
            for (key, want) in options {
                let got = u32::try_from(&api.GetValue(&key)?)?;
                tracing::debug!("H.264 {key:?}: {want} -> {got}");
                if key == CODECAPI_AVEncNumWorkerThreads && !(1..=workers).contains(&got) {
                    return Err(unsupported());
                }
            }
            let info = mft.GetOutputStreamInfo(0)?;
            let size = if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0 {
                0
            } else if info.cbSize == 0 || info.cbAlignment > 15 {
                return Err(unsupported());
            } else {
                info.cbSize
            };
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            (mft, size)
        };
        Ok(Self {
            mft: Some(mft),
            sink: None,
            platform,
            settings: s.clone(),
            output_size,
            pending: Vec::new(),
            bytes: 0,
            nv12: Vec::new(),
            submitted: 0,
            zero: 0,
            header: Vec::new(),
        })
    }

    fn receive(&mut self, drain: bool) -> Result<(), MediaError> {
        let mft = self.mft.as_ref().unwrap().clone();
        // SAFETY: each output slot owns its sample and event references, taken
        // back once on every return path, including NEED_MORE_INPUT.
        unsafe {
            if drain {
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
            }
            loop {
                let mut out = MFT_OUTPUT_DATA_BUFFER::default();
                if self.output_size != 0 {
                    let (mut sample, mut buffer) = (None, None);
                    (self.platform.buffer)(self.output_size, &mut buffer).ok()?;
                    (self.platform.sample)(&mut sample).ok()?;
                    let sample = sample.unwrap();
                    sample.AddBuffer(buffer.as_ref().unwrap())?;
                    out.pSample = ManuallyDrop::new(Some(sample));
                }
                let result = mft.ProcessOutput(0, std::slice::from_mut(&mut out), &mut 0);
                let sample = ManuallyDrop::into_inner(out.pSample);
                drop(ManuallyDrop::into_inner(out.pEvents));
                if matches!(&result,Err(error) if error.code()==MF_E_TRANSFORM_NEED_MORE_INPUT) {
                    return Ok(());
                }
                result?;
                if out.dwStatus != 0 {
                    return Err(unsupported());
                }
                self.packet(&mft, &sample.ok_or_else(unsupported)?)?;
            }
        }
    }

    fn packet(&mut self, mft: &IMFTransform, sample: &IMFSample) -> Result<(), MediaError> {
        // SAFETY: samples and buffers are held until the synchronous writer
        // accepts them. The file sink receives one access unit per sample.
        unsafe {
            let pts = sample.GetSampleTime()?;
            let dts = sample.GetUINT64(&MFSampleExtension_DecodeTimestamp)? as i64;
            let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            if self.sink.is_none() {
                let ty = mft.GetOutputCurrentType(0)?;
                let mut blob =
                    vec![0; ty.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).unwrap_or(0) as usize];
                if !blob.is_empty() {
                    ty.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut blob, None)?;
                }
                self.header = parameters(&blob, &payload(sample)?)?;
                ty.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &self.header)?;
                self.zero = dts;
                self.sink = Some(self.connect(&ty)?);
            } else if key && parameters(&self.header, &payload(sample)?)? != self.header {
                return Err(unsupported());
            }
            let sink = self.sink.as_mut().unwrap();
            let index = sink.frames as i64;
            let rate = self.settings.frame_rate;
            let decode = dts.checked_sub(self.zero).ok_or_else(unsupported)?;
            let show = pts.checked_sub(self.zero).ok_or_else(unsupported)?;
            if decode.abs_diff(timestamp(index, rate)) > 2
                || show < decode
                || index >= self.submitted
            {
                return Err(unsupported());
            }
            sample.SetSampleTime(show)?;
            sample.SetUINT64(&MFSampleExtension_DecodeTimestamp, decode as u64)?;
            sample.SetSampleDuration(timestamp(index + 1, rate) - timestamp(index, rate))?;
            sample.SetUINT32(&MFSampleExtension_CleanPoint, u32::from(key || index == 0))?;
            sink.writer
                .WriteSample(sink.stream, sample)
                .map_err(|e| write_error(&self.settings.path, e))?;
            sink.frames += 1;
        }
        let sink = self.sink.as_mut().unwrap();
        for packet in self.pending.drain(..) {
            if let Pending::Audio(audio) = packet {
                sink.push_audio(&audio)?;
            }
        }
        Ok(())
    }

    fn connect(&self, ty: &IMFMediaType) -> Result<Writer, MediaError> {
        let platform = Platform::new()?;
        let settings = &self.settings;
        let attrs = platform.attributes()?;
        if let Some(dir) = settings.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| MediaError::io(dir, e))?;
        }
        // SAFETY: the same H.264 type for input and output bypasses re-encoding.
        unsafe {
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let writer: IMFSinkWriter = platform
                .open_url(&CLSID_MFSinkWriter, &settings.path, &attrs)
                .map_err(|e| write_error(&settings.path, e))?;
            let stream = writer.AddStream(ty)?;
            writer.SetInputMediaType(stream, ty, None)?;
            let audio_stream = settings
                .audio
                .as_ref()
                .map(|a| add_audio(&platform, &writer, a))
                .transpose()?;
            writer.BeginWriting()?;
            Ok(Writer {
                writer,
                stream,
                audio_stream,
                audio_frames: 0,
                settings: settings.clone(),
                video_input: VideoInput::LimitedNv12,
                nv12: Vec::new(),
                frames: 0,
                platform,
            })
        }
    }

    fn fallback(&mut self) -> Result<(), MediaError> {
        self.mft = None;
        if let Some(writer) = self.sink.take() {
            Box::new(writer).abort();
        }
        let mut writer = Writer::new(&self.settings, VideoInput::LimitedNv12)?;
        for packet in self.pending.drain(..) {
            match packet {
                Pending::Audio(a) => writer.push_audio(&a)?,
                Pending::Video(v) => writer.write_video(&v)?,
            }
        }
        self.sink = Some(writer);
        Ok(())
    }

    fn recover(&mut self, error: MediaError) -> Result<(), MediaError> {
        if matches!(error, MediaError::Write { .. } | MediaError::Io { .. }) {
            return Err(error);
        }
        if self.sink.as_ref().is_some_and(|s| s.frames > 0) {
            return Err(MediaError::RetryH264(error.to_string()));
        }
        tracing::warn!("H.264 before first packet: {error}, using Sink Writer");
        self.fallback()
    }
}

impl Encoder for Direct {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }
    fn frames_written(&self) -> u64 {
        self.submitted as u64
    }
    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some((PixelFormat::Bgra8, AlphaMode::Opaque))
    }

    fn push_audio(&mut self, a: &AudioBuffer) -> Result<(), MediaError> {
        if self.sink.is_none() {
            self.bytes += a.samples.len() * 4;
            if self.bytes <= 64 << 20 {
                self.pending.push(Pending::Audio(a.clone()));
                return Ok(());
            }
            self.fallback()?;
        }
        self.sink.as_mut().unwrap().push_audio(a)
    }

    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        if (frame.width, frame.height) != (self.settings.width, self.settings.height)
            || frame.data.len() != frame.expected_len()
        {
            return Err(MediaError::Unsupported(
                "invalid video input frame dimensions or length".into(),
            ));
        }
        let rgb = convert_frame_cow(frame, PixelFormat::Bgra8, AlphaMode::Opaque);
        nv12(&rgb, &self.settings, &mut self.nv12);
        if self.sink.is_none() {
            self.bytes += self.nv12.len();
            if self.bytes > 64 << 20 || self.submitted >= 16 {
                self.fallback()?;
            } else {
                self.pending.push(Pending::Video(self.nv12.clone()));
            }
        }
        let n = self.submitted;
        self.submitted += 1;
        let Some(mft) = self.mft.as_ref() else {
            return self.sink.as_mut().unwrap().write_video(&self.nv12);
        };
        let rate = self.settings.frame_rate;
        let pts = timestamp(n, rate);
        let sample = input_sample(
            &self.platform,
            &self.nv12,
            pts,
            timestamp(n + 1, rate) - pts,
        )?;
        // SAFETY: sample owns the NV12 bytes, the MFT retains it if needed.
        let result = unsafe { mft.ProcessInput(0, &sample, 0) }
            .map_err(MediaError::from)
            .and_then(|()| self.receive(false));
        result.or_else(|e| self.recover(e))
    }

    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        if self.mft.is_some() {
            if let Err(e) = self.receive(true) {
                self.recover(e)?;
            }
            if self.sink.is_none() {
                self.fallback()?;
            }
            if self.sink.as_ref().unwrap().frames != self.submitted as u64 {
                return Err(MediaError::RetryH264("incomplete H.264 stream".into()));
            }
        }
        Box::new(self.sink.take().unwrap())
            .finish()
            .map_err(|e| match e {
                MediaError::Platform { .. } if self.mft.is_some() => {
                    MediaError::RetryH264(e.to_string())
                }
                _ => e,
            })
    }

    fn abort(mut self: Box<Self>) {
        if let Some(writer) = self.sink.take() {
            Box::new(writer).abort();
        }
    }
}

fn payload(sample: &IMFSample) -> Result<Vec<u8>, MediaError> {
    // SAFETY: copy exactly the current length before unlocking the buffer.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut size) = (ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut size))?;
        let bytes = if size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(data, size as usize).to_vec()
        };
        buffer.Unlock()?;
        Ok(bytes)
    }
}

fn nal(data: &[u8], kind: u8) -> Option<&[u8]> {
    let start = data
        .windows(4)
        .position(|w| w[..3] == [0, 0, 1] && w[3] & 31 == kind)?
        + 3;
    let rest = &data[start..];
    let mut end = rest
        .windows(3)
        .position(|w| w == [0, 0, 1])
        .unwrap_or(rest.len());
    while end > 0 && rest[end - 1] == 0 {
        end -= 1;
    }
    Some(&rest[..end])
}

fn parameters(header: &[u8], idr: &[u8]) -> Result<Vec<u8>, MediaError> {
    nal(idr, 5).ok_or_else(unsupported)?;
    let mut out = Vec::new();
    for kind in [7, 8] {
        let saved = nal(header, kind);
        let actual = nal(idr, kind);
        let bytes = saved.or(actual).ok_or_else(unsupported)?;
        // Microsoft's SPS and PPS IDs are both zero. The first three
        // PPS bits then mean ue(0), ue(0), entropy_coding_mode_flag.
        if (actual.is_some() && saved.is_some() && saved != actual)
            || (kind == 8 && bytes.get(1).is_none_or(|b| b & 0xe0 != 0xe0))
        {
            return Err(unsupported());
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

#[test]
fn the_first_idr_must_agree_with_the_mp4_header() {
    let header = [0, 0, 1, 103, 100, 1, 0, 0, 0, 1, 104, 224];
    let mut packet = header.to_vec();
    packet.extend([0, 0, 1, 101, 42]);
    let agreed = parameters(&header, &packet).unwrap();
    assert_eq!(parameters(&[], &packet).unwrap(), agreed);
    assert_eq!(
        parameters(&header, &packet[header.len()..]).unwrap(),
        agreed
    );
    packet[11] = 192;
    assert!(parameters(&header, &packet).is_err());
    assert!(parameters(&[], &packet).is_err());
    assert!(parameters(&header, &header).is_err());
}
