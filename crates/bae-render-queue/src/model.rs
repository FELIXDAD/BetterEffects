//! Render queue data model: queue items, output modules and their options.
//! No egui, shell or panel types live here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use bae_model::{FrameRate, PrimPath, Time};
use bae_motion::query::CompInfo;
use bae_render::{ExportFormat, LayerSwitchUse, ProxyUse, RenderError, SwitchUse};
use serde::{Deserialize, Serialize};

use crate::logging::LogMode;
use crate::naming::Naming;
use crate::worker::Translate;

#[doc(hidden)]
pub const RS_TEMPLATES: [(&str, Option<QueueResolution>, ProxyUse, SwitchUse); 5] = [
    (
        "Best Settings",
        Some(QueueResolution::Full),
        ProxyUse::None,
        SwitchUse::Checked,
    ),
    ("DV Settings", None, ProxyUse::None, SwitchUse::Checked),
    (
        "Multi-Machine Settings",
        None,
        ProxyUse::None,
        SwitchUse::Checked,
    ),
    (
        "Current Settings",
        Some(QueueResolution::Current),
        ProxyUse::Current,
        SwitchUse::Current,
    ),
    (
        "Draft Settings",
        Some(QueueResolution::Half),
        ProxyUse::Current,
        SwitchUse::Off,
    ),
];

/// What BAE writes for an Output Module template: format, channels, video
/// bit rate.
pub type OmSettings = (ExportFormat, Channels, f64);

/// AE 26's Output Module templates in its menu order and what BAE writes for
/// them (`None`: greyed, a format BAE does not write).
#[doc(hidden)]
pub const OM_TEMPLATES: [(&str, Option<OmSettings>); 12] = [
    ("Multi-Machine Sequence", None),
    (
        "TIFF Sequence with Alpha",
        Some((
            ExportFormat::Tiff,
            Channels::RgbAlpha,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
    ("AIFF 48kHz", None),
    (
        "H.264 - Match Render Settings - 40 Mbps",
        Some((ExportFormat::H264, Channels::Rgb, 40.0)),
    ),
    (
        "H.264 - Match Render Settings - 15 Mbps",
        Some((ExportFormat::H264, Channels::Rgb, 15.0)),
    ),
    (
        "H.264 - Match Render Settings - 5 Mbps",
        Some((ExportFormat::H264, Channels::Rgb, 5.0)),
    ),
    ("Photoshop", None),
    (
        "High Quality with Alpha",
        Some((
            ExportFormat::ProRes4444,
            Channels::RgbAlpha,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
    // AE 26: QuickTime Animation ('rle '), every frame a key frame.
    (
        "Lossless with Alpha",
        Some((
            ExportFormat::QuickTimeAnimation,
            Channels::RgbAlpha,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
    // AE 26: QuickTime Animation, the alpha channel as grey, no sound.
    (
        "Alpha Only",
        Some((
            ExportFormat::QuickTimeAnimation,
            Channels::Alpha,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
    (
        "Lossless",
        Some((
            ExportFormat::QuickTimeAnimation,
            Channels::Rgb,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
    // AE 26: Apple ProRes 422 ('apcn').
    (
        "High Quality",
        Some((
            ExportFormat::ProRes422,
            Channels::Rgb,
            DEFAULT_BIT_RATE_MBPS,
        )),
    ),
];

/// AE's Pre-Render Default output module (Edit ▸ Templates ▸ Output
/// Module), what Composition ▸ Pre-render… queues: Lossless in AE 26.2.1
/// (its preferences' "Pre-render OM Index" names 无损, and a Pre-render
/// item gets that output module).
const PRE_RENDER_TEMPLATE: &str = "Lossless";

/// What the Pre-Render Default output module writes.
pub(crate) fn pre_render_settings() -> OmSettings {
    OM_TEMPLATES
        .iter()
        .find(|(name, _)| *name == PRE_RENDER_TEMPLATE)
        .and_then(|(_, settings)| *settings)
        .expect("Lossless is a built-in template")
}

/// AE's Time Span: the work area, the whole comp, or from one time to
/// another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[doc(hidden)]
pub enum Span {
    WorkArea,
    Composition,
    Custom(Time, Time),
}

impl Span {
    /// The frames `start..=end` of `rate`.
    pub fn frames(rate: FrameRate, (start, end): (i64, i64)) -> Self {
        Self::Custom(rate.frame_to_time(start), rate.frame_to_time(end + 1))
    }

    /// Its first and last frame in `comp`; a custom one may leave it.
    pub fn range(&self, comp: &CompInfo) -> (i64, i64) {
        let rate = comp.frame_rate;
        let last = (comp.frame_count() - 1).max(0);
        let (first, end) = match self {
            Self::WorkArea => (
                rate.time_to_frame(comp.work_area.start),
                rate.time_to_frame(comp.work_area.end) - 1,
            ),
            Self::Composition => (0, last),
            // As many frames as its length, rounded up, from the one its start
            // is in (AE).
            Self::Custom(start, end) => {
                let first = rate.time_to_frame(*start);
                return (
                    first,
                    first + rate.time_to_frame(*end - *start - Time(1)).max(0),
                );
            }
        };
        let first = first.clamp(0, last);
        (first, end.clamp(first, last))
    }
}

/// What a new render item is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[doc(hidden)]
pub enum Purpose {
    /// Composition ▸ Add to Render Queue.
    Movie,
    /// Composition ▸ Save Frame As ▸ File.
    Frame,
    /// Composition ▸ Save Current Preview: its output module only.
    Preview,
    PreRender,
    MovieProxy,
    StillProxy,
}

impl Purpose {
    /// The Render Settings template new items begin with where nobody chose one
    /// (AE 26.2.1).
    pub const fn render_settings(self) -> &'static str {
        match self {
            Self::Movie | Self::Preview | Self::PreRender | Self::StillProxy => "Best Settings",
            Self::Frame => "Current Settings",
            Self::MovieProxy => "Draft Settings",
        }
    }
}

/// The output's channels (AE output module "Channels").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    /// Color over the comp background (or unmatted), no alpha.
    Rgb,
    /// The alpha channel as a grey image.
    Alpha,
    /// Color and alpha (premultiplied or straight, see
    /// [`QueueOutput::straight`]).
    RgbAlpha,
}

/// Bits per channel a new output module of `format` writes: 8 (Millions of
/// Colors), EXR half float (its 32-bit float option off, as in AE).
pub fn default_bits(format: ExportFormat) -> u8 {
    if format == ExportFormat::Exr { 16 } else { 8 }
}

/// The depths AE offers for `format` (bits per channel; EXR's Floating
/// Point is 16 or 32 per its options): Millions of Colors (8), Trillions of
/// Colors (16), Floating Point (32). HEVC's 10 is its Main 10 profile,
/// picked in its Format Options (the Depth menu shows Millions of Colors).
pub fn depths(format: ExportFormat) -> &'static [u8] {
    match format {
        ExportFormat::Png => &[8, 16],
        ExportFormat::Tiff => &[8, 16, 32],
        ExportFormat::Exr => &[16, 32],
        ExportFormat::Hevc | ExportFormat::QuickTimeHevc => &[8, 10],
        ExportFormat::Wav => &[],
        _ => &[8],
    }
}

/// The Color a format fixes when it writes alpha: PNG stores straight
/// alpha, OpenEXR premultiplied (AE greys the menu).
pub fn fixed_straight(format: ExportFormat, channels: Channels) -> Option<bool> {
    match (format, channels) {
        (ExportFormat::Png, Channels::RgbAlpha) => Some(true),
        (ExportFormat::Exr, Channels::RgbAlpha) => Some(false),
        _ => None,
    }
}

/// After Effects takes the movie for one with straight colour (nothing in it says which), so
/// that soft edges come out dark there: ProRes 4444 as its own template writes it.
pub fn read_as_straight(format: ExportFormat, channels: Channels, straight: bool) -> bool {
    matches!(
        format,
        ExportFormat::ProRes4444 | ExportFormat::ProRes4444Xq
    ) && channels == Channels::RgbAlpha
        && !straight
}

/// AE's OpenEXR compressions: (name in its menu, `bae render` name); Piz is
/// the default.
pub const EXR_COMPRESSIONS: [(&str, &str); 10] = [
    ("None", "none"),
    ("RLE", "rle"),
    ("Zip", "zips"),
    ("Zip16", "zip"),
    ("Piz", "piz"),
    ("PXR24", "pxr24"),
    ("B44", "b44"),
    ("B44A", "b44a"),
    ("DWAA", "dwaa"),
    ("DWAB", "dwab"),
];

/// A new JPEG output module's quality.
pub const DEFAULT_JPEG_QUALITY: f64 = 9.0;

/// The JPEG Options quality, 0 to 10 as AE's, an output module's
/// `compression` holds (`q7`); `None` for another format's compression.
pub fn jpeg_quality(compression: Option<&str>) -> Option<u8> {
    let quality = compression?.strip_prefix('q')?.parse().ok()?;
    (quality <= 10).then_some(quality)
}

/// A new OpenEXR output module's compression (AE: Piz).
pub const DEFAULT_EXR_COMPRESSION: &str = "piz";

/// Whether `format` can carry an alpha channel.
pub fn supports_alpha(format: ExportFormat) -> bool {
    format.carries_alpha()
}

/// The channels a new output module of `format` starts with: RGB, as AE's
/// output module (transparent areas flattened over the comp background,
/// black by default, #225); ProRes 4444 RGB + Alpha, as AE's "High Quality
/// with Alpha" template.
pub fn default_channels(format: ExportFormat) -> Channels {
    match format {
        ExportFormat::ProRes4444 | ExportFormat::ProRes4444Xq => Channels::RgbAlpha,
        _ => Channels::Rgb,
    }
}

/// A new output module's format: AE's Movie Default, "H.264 - Match Render
/// Settings - 15 Mbps" (systems without an H.264 encoder: PNG Sequence).
pub const DEFAULT_FORMAT: ExportFormat = if cfg!(any(target_os = "macos", windows)) {
    ExportFormat::H264
} else {
    ExportFormat::Png
};

/// Target bit rate of a new H.264 / HEVC output module, in Mbps (AE 26's
/// Movie Default "H.264 - Match Render Settings - 15 Mbps").
pub const DEFAULT_BIT_RATE_MBPS: f64 = 15.0;

/// Formats offered in the panel and by `bae render --format`, in AE's menu
/// order (WAV last). The panel still owns its menu labels and live probing.
pub const FORMATS: &[ExportFormat] = &[
    ExportFormat::Png,
    ExportFormat::Tiff,
    ExportFormat::Jpeg,
    ExportFormat::Targa,
    ExportFormat::Exr,
    ExportFormat::H264,
    ExportFormat::Hevc,
    #[cfg(any(windows, target_os = "macos"))]
    ExportFormat::QuickTimeH264,
    #[cfg(any(windows, target_os = "macos"))]
    ExportFormat::QuickTimeHevc,
    ExportFormat::ProRes422,
    ExportFormat::ProRes,
    ExportFormat::ProResLt,
    ExportFormat::ProResProxy,
    ExportFormat::ProRes4444,
    ExportFormat::ProRes4444Xq,
    ExportFormat::QuickTimeAnimation,
    ExportFormat::Wav,
];

/// The Output Module template `item` matches, if any.
pub fn om_template(item: &QueueOutput) -> Option<&'static str> {
    if !item.plain() {
        return None;
    }
    OM_TEMPLATES.iter().find_map(|(name, t)| {
        let (f, c, rate) = (*t)?;
        let rate_matches = !has_bit_rate(f) || (item.bit_rate_mbps - rate).abs() < 1e-6;
        (item.format == f && item.channels == c && rate_matches).then_some(*name)
    })
}

/// Whether `format` has the Bitrate Encoding option, CBR or VBR, 1 pass
/// (AE's H.264 Options; its QuickTime Options have none).
pub fn has_bitrate_encoding(format: ExportFormat) -> bool {
    matches!(format, ExportFormat::H264 | ExportFormat::Hevc)
}

/// Whether `format` has a target bit rate option.
pub fn has_bit_rate(format: ExportFormat) -> bool {
    matches!(
        format,
        ExportFormat::H264
            | ExportFormat::Hevc
            | ExportFormat::QuickTimeH264
            | ExportFormat::QuickTimeHevc
    )
}

/// The resolution selected in Render Settings or a render template.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum QueueResolution {
    Current,
    #[default]
    Full,
    Half,
    Third,
    Quarter,
}

impl QueueResolution {
    pub const ALL: [Self; 5] = [
        Self::Current,
        Self::Full,
        Self::Half,
        Self::Third,
        Self::Quarter,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Current => "Current Settings",
            Self::Full => "Full",
            Self::Half => "Half",
            Self::Third => "Third",
            Self::Quarter => "Quarter",
        }
    }

    pub fn resolve(self, current: u32) -> bae_render::Resolution {
        use bae_render::Resolution;
        match self {
            Self::Current => Resolution::Custom(current),
            Self::Full => Resolution::Full,
            Self::Half => Resolution::Half,
            Self::Third => Resolution::Third,
            Self::Quarter => Resolution::Quarter,
        }
    }
}

/// State of a queued item.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemStatus {
    /// Waiting for Render.
    Queued,
    /// Being rendered: frames handed to the encoder so far.
    Rendering {
        /// Frames done.
        done: usize,
        /// Frames in the range.
        total: usize,
    },
    /// Finished.
    Done {
        /// Files written.
        files: usize,
        /// The first file (shown in Finder / Explorer).
        first: PathBuf,
        /// Wall time.
        seconds: f64,
        /// What some frames lack: effects left out of them, footage drawn
        /// as colour bars because it could not be read; and a movie that
        /// is VBR where CBR was asked for (shown under the item, "Done
        /// (with Warnings)").
        warnings: Vec<String>,
    },
    /// Failed with this message.
    Failed(String),
    /// Stopped by the user; the frames rendered before are kept (AE).
    Stopped {
        /// Frames written.
        done: usize,
        /// Frames in the range.
        total: usize,
        /// The first file written, if any.
        first: Option<PathBuf>,
    },
}

/// AE's Post-Render Action: what happens to the rendered file once the
/// item is Done. Nothing happens after a failed or stopped render (AE
/// 26.2.1). It acts on the first output module's file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PostRender {
    #[default]
    None,
    /// The output becomes a footage item.
    Import,
    /// The output becomes a footage item and the layers using this project
    /// item (the rendered comp by default) show it instead.
    ImportReplace(PrimPath),
    /// The output becomes this project item's proxy.
    SetProxy(PrimPath),
}

/// One comp in the queue.
#[derive(Clone, Debug)]
pub struct QueueItem {
    /// Unique within the queue.
    pub id: u64,
    /// The comp.
    pub comp: PrimPath,
    /// Its name when queued.
    pub comp_name: String,
    /// Its frame rate.
    pub rate: FrameRate,
    /// Render Settings ▸ Frame Rate ▸ Use this frame rate; `None`: the comp's.
    pub frame_rate: Option<FrameRate>,
    /// Its value while it is off (AE's Best Settings have 30 there).
    pub other_rate: FrameRate,
    /// Frames left out after each one rendered, which lasts as long as all of
    /// them (scripts: `skipFrames`).
    pub skip: u32,
    /// Render Settings ▸ Skip existing files ([`claims`]).
    pub skip_existing: bool,
    /// All destinations, in the order shown under this render item.
    pub outputs: Vec<QueueOutput>,
    pub log: LogMode,
    pub log_file: Option<PathBuf>,
    pub render_template: Option<String>,
    /// First and last frame (comp frames, inclusive).
    pub start: i64,
    /// Last frame (inclusive).
    pub end: i64,
    /// Render Settings ▸ Time Span and the frames it was when last looked at
    /// ([`QueueItem::follow`]).
    pub(crate) span: (Span, (i64, i64)),
    /// The rendered size, independent of the output module.
    pub resolution: QueueResolution,
    /// Render Settings ▸ Proxy Use (Best Settings: none).
    pub proxy_use: ProxyUse,
    /// Render Settings ▸ Motion Blur (Best Settings: On for Checked Layers).
    pub motion_blur: SwitchUse,
    /// Render Settings ▸ Frame Blending, the same.
    pub frame_blending: SwitchUse,
    /// Render Settings ▸ Quality, Effects, Solo Switches, Guide Layers.
    pub layers: LayerSwitchUse,
    /// Output Module ▸ Post-Render Action, run once the item is Done (File
    /// ▸ Create Proxy: Set Proxy; Composition ▸ Pre-render…: Import &
    /// Replace Usage).
    pub post_render: PostRender,
    /// Current state.
    pub status: ItemStatus,
    /// The Render column's check box: unchecked items stay in the queue but
    /// are not rendered (AE: Unqueued).
    pub render: bool,
    pub comment: String,
    pub notify: bool,
    pub label: usize,
    /// When its render started (AE's Started column).
    pub started: Option<std::time::SystemTime>,
    /// Where that render wrote its outputs, one for each: the panel shows these, whatever the
    /// disk has become since.
    #[doc(hidden)]
    pub written: Vec<PathBuf>,
    pub(crate) cancel: Arc<AtomicBool>,
}

impl QueueItem {
    /// Render Settings ▸ Time Span. Frames set by themselves are a custom one.
    pub fn time_span(&self) -> Span {
        let (span, frames) = &self.span;
        if *frames == (self.start, self.end) {
            return span.clone();
        }
        Span::frames(self.rate, (self.start, self.end))
    }

    pub fn set_time_span(&mut self, span: Span, comp: &CompInfo) {
        self.rate = comp.frame_rate;
        (self.start, self.end) = span.range(comp);
        self.span = (span, (self.start, self.end));
    }

    /// Takes the comp as it is now: until it renders, an item on the work
    /// area or the whole comp renders what that is by then, not what it was
    /// when the comp was queued, and a custom time span keeps its times at
    /// another frame rate (AE 26.2.1).
    pub fn follow(&mut self, comp: &CompInfo) {
        if self.status != ItemStatus::Queued {
            return;
        }
        let span = self.time_span();
        self.set_time_span(span, comp);
        self.comp_name.clone_from(&comp.name);
    }

    /// Frames rendered of the range.
    pub fn frame_count(&self) -> usize {
        if self.end < self.start {
            return 0;
        }
        self.frames((self.start, self.end)).count as usize
    }

    /// The frames rendered of the comp frames `range`.
    pub fn frames(&self, range: (i64, i64)) -> Frames {
        Frames::of(self.rate, self.frame_rate, range).skipping(self.skip)
    }

    /// The paths written by the latest render of this item, for the panel.
    pub fn written(&self) -> &[PathBuf] {
        &self.written
    }
}

/// The frames a render item writes of a range of comp frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frames {
    pub rate: FrameRate,
    /// The time of the first one.
    pub from: Time,
    /// Its number.
    pub first: i64,
    pub count: i64,
    /// At the comp's own frame rate.
    pub own: bool,
}

impl Frames {
    /// Comp frames `start..=end` at `comp` frames per second written at
    /// `other` (the comp's when `None`). As AE 26.2.1 (measured): from the
    /// range's start in steps of that rate, the number of frames rounded up,
    /// numbered from the frame the start has at that rate, rounded down.
    pub fn of(comp: FrameRate, other: Option<FrameRate>, (start, end): (i64, i64)) -> Self {
        let from = comp.frame_to_time(start);
        match other.filter(|rate| *rate != comp) {
            None => Self {
                rate: comp,
                from,
                first: start,
                count: end - start + 1,
                own: true,
            },
            Some(rate) => Self {
                rate,
                from,
                first: rate.time_to_frame(from),
                count: rate.time_to_frame(comp.frame_to_time(end + 1) - from - Time(1)) + 1,
                own: false,
            },
        }
    }

    /// One of every `skip + 1`, which lasts as long as these did, numbered on
    /// from the first (AE).
    pub fn skipping(self, skip: u32) -> Self {
        let every = skip.saturating_add(1);
        if every == 1 {
            return self;
        }
        Self {
            rate: FrameRate::new(self.rate.num, self.rate.den.saturating_mul(every)),
            count: (self.count.max(0) + i64::from(skip)) / i64::from(every),
            own: false,
            ..self
        }
    }

    /// Number and comp time of each.
    pub fn times(&self) -> Vec<(Option<i64>, Time)> {
        (0..self.count)
            .map(|i| {
                let time = if self.own {
                    self.rate.frame_to_time(self.first + i)
                } else {
                    self.from + self.rate.frame_to_time(i)
                };
                (Some(self.first + i), time)
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct QueueOutput {
    pub naming: Naming,
    pub template: Option<String>,
    /// Output format.
    pub format: ExportFormat,
    /// Output file; for sequences a pattern (`name_[####].png`).
    pub output: String,
    /// Channels written.
    pub channels: Channels,
    /// H.264 / HEVC target bit rate in Mbps.
    pub bit_rate_mbps: f64,
    /// Bitrate Encoding ▸ CBR instead of VBR, 1 pass (the formats of
    /// [`has_bitrate_encoding`]).
    pub constant_bit_rate: bool,
    /// QuickTime PCM audio, or AAC when unchecked.
    pub pcm_audio: bool,
    /// Bits per channel (see [`depths`]).
    pub bits: u8,
    /// Color: Straight (Unmatted) instead of Premultiplied (Matted); some
    /// formats fix it ([`fixed_straight`]).
    pub straight: bool,
    /// TIFF `lzw`, Targa `rle`, an OpenEXR compression ([`EXR_COMPRESSIONS`]); `None`:
    /// the format's default (TIFF and Targa uncompressed, EXR Piz).
    pub compression: Option<String>,
    /// Starting # of an image sequence; `None`: Use Comp Frame Number.
    pub start_number: Option<i64>,
    /// Output Color Space, in a project OCIO manages the colors of
    /// ([`bae_render::export::ExportSettings::color_space`]); empty: the working space.
    pub color_space: String,
    /// Resize and Crop.
    pub geometry: OutputGeometry,
    /// Output Audio, sample rate, bit depth and channels.
    pub audio: QueueAudio,
    /// The `output` the system's save dialog asked about replacing: Render
    /// does not ask again.
    pub(crate) replace_agreed: Option<String>,
}

/// AE's Output Audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OutputAudio {
    /// Always (a silent track when the comp has no audio).
    On,
    /// When the comp has audio.
    Auto,
    Off,
}

/// An output module's sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueueAudio {
    pub output: OutputAudio,
    /// Samples per second ([`audio_rates`]).
    pub rate: u32,
    /// [`AUDIO_BITS`].
    pub bits: u16,
    /// 1 (Mono) or 2 (Stereo).
    pub channels: u16,
}

impl QueueAudio {
    /// AE's: 48 kHz, 16 Bit, Stereo; Output On for a sound file, else Auto.
    pub fn for_format(format: ExportFormat) -> Self {
        Self {
            output: if format == ExportFormat::Wav {
                OutputAudio::On
            } else {
                OutputAudio::Auto
            },
            rate: 48_000,
            bits: 16,
            channels: 2,
        }
    }

    pub(crate) fn export(self) -> bae_render::export::ExportAudioFormat {
        use bae_render::export::AudioOutput;
        bae_render::export::ExportAudioFormat {
            output: match self.output {
                OutputAudio::On => AudioOutput::On,
                OutputAudio::Auto => AudioOutput::Auto,
                OutputAudio::Off => AudioOutput::Off,
            },
            rate: self.rate,
            bits: self.bits,
            channels: self.channels,
        }
    }
}

/// AE's Audio Bit Depth choices (32 Bit is float).
pub const AUDIO_BITS: [u16; 3] = [8, 16, 32];

/// The sample rates AE offers for `format`'s sound: AAC (H.264, QuickTime
/// without PCM) takes fewer (Windows' encoder only 44.1 and 48 kHz).
pub fn audio_rates(format: ExportFormat, pcm_audio: bool) -> &'static [u32] {
    let aac = matches!(format, ExportFormat::H264 | ExportFormat::Hevc)
        || (format.is_quicktime() && !format.only_pcm() && !pcm_audio);
    if aac && cfg!(windows) {
        &[44_100, 48_000]
    } else if aac {
        &[16_000, 22_050, 24_000, 32_000, 44_100, 48_000]
    } else {
        &[
            8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000,
        ]
    }
}

/// An output module's Resize and Crop (AE keeps their values while they are
/// off).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OutputGeometry {
    /// Resize on.
    pub resize: bool,
    /// Resize to, pixels; `None`: the rendered size.
    pub size: Option<[u32; 2]>,
    /// The Composition Settings preset picked in Resize to (`None`: Custom).
    pub preset: Option<usize>,
    pub lock_aspect: bool,
    /// Resize Quality High (else Low).
    pub high_quality: bool,
    /// Crop on.
    pub crop: bool,
    /// Use Region of Interest (the edges come from the viewer's).
    pub roi: bool,
    /// Pixels taken off the top, left, bottom and right; negative ones add.
    pub edges: [i32; 4],
}

impl Default for OutputGeometry {
    fn default() -> Self {
        Self {
            resize: false,
            size: None,
            preset: None,
            lock_aspect: true,
            high_quality: true,
            crop: false,
            roi: false,
            edges: [0; 4],
        }
    }
}

impl QueueOutput {
    /// A new output module of `format` writing `output`.
    pub fn new(format: ExportFormat, output: String, naming: Naming) -> Self {
        Self {
            naming,
            template: None,
            format,
            output,
            channels: default_channels(format),
            bit_rate_mbps: DEFAULT_BIT_RATE_MBPS,
            constant_bit_rate: false,
            pcm_audio: true,
            bits: default_bits(format),
            straight: false,
            compression: None,
            start_number: None,
            color_space: String::new(),
            geometry: OutputGeometry::default(),
            audio: QueueAudio::for_format(format),
            replace_agreed: None,
        }
    }

    /// Writes `path`, picked in the system's save dialog (it asks before a
    /// file is replaced).
    pub fn set_picked(&mut self, path: &Path) {
        self.output = path.to_string_lossy().into_owned();
        self.replace_agreed = Some(self.output.clone());
    }

    /// A script changed the destination directly: ask before replacing again.
    pub fn clear_replace_agreement(&mut self) {
        self.replace_agreed = None;
    }

    /// The Color written: the format's when it fixes one.
    pub fn is_straight(&self) -> bool {
        fixed_straight(self.format, self.channels).unwrap_or(self.straight)
    }

    /// Depth, Color, compression and numbering are AE's defaults (what its
    /// built-in templates keep).
    pub fn plain(&self) -> bool {
        self.bits == default_bits(self.format)
            && !self.straight
            && self.compression.is_none()
            && self.start_number.is_none()
            && self.color_space.is_empty()
            && !self.geometry.resize
            && !self.geometry.crop
            && (self.format.is_image() || self.audio == QueueAudio::for_format(self.format))
            && !self.holds_bit_rate()
    }

    /// The movie is written at a constant bit rate (CBR).
    pub fn holds_bit_rate(&self) -> bool {
        self.constant_bit_rate && has_bitrate_encoding(self.format)
    }

    /// Switches the format, the output's extension and its frame numbering
    /// with it (a movie is one file, a sequence numbers its files), and the
    /// channels to the format's default.
    pub fn set_format(&mut self, format: ExportFormat) {
        let from = self.format;
        self.format = format;
        self.channels = default_channels(format);
        self.bits = default_bits(format);
        self.compression = None;
        // A sound file always writes sound; leaving one, back to Auto.
        if format == ExportFormat::Wav {
            self.audio.output = OutputAudio::On;
        } else if from == ExportFormat::Wav {
            self.audio.output = OutputAudio::Auto;
        }
        if !audio_rates(format, self.pcm_audio).contains(&self.audio.rate) {
            self.audio.rate = 48_000;
        }
        let path = Path::new(&self.output);
        if !path.extension().is_some_and(|e| {
            ExportFormat::parse(&e.to_string_lossy().to_ascii_lowercase()).is_some()
        }) {
            return;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = match (from.is_image(), format.is_image()) {
            (true, false) => without_frame_run(&stem),
            (false, true) if !stem.contains('#') => format!("{stem}_[####]"),
            _ => stem,
        };
        self.output = path
            .with_file_name(format!("{stem}.{}", format.extension()))
            .to_string_lossy()
            .into_owned();
    }
}

/// Where new items write: the user's Movies (macOS) / Videos (Windows)
/// folder, else the home folder, else the current directory.
pub fn default_output_dir() -> PathBuf {
    output_dir_from(
        bae_platform::dirs::videos_dir(),
        bae_platform::dirs::home_dir(),
    )
}

/// The user's videos folder (Windows: the Videos known folder, even when the
/// user moved it, #216; macOS: ~/Movies), else the home folder.
pub(crate) fn output_dir_from(videos: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    videos.or(home).unwrap_or_else(|| PathBuf::from("."))
}

/// Keep a sequence's trailing frame token when assigning a unique destination.
pub(crate) fn output_key(path: &Path) -> String {
    let name = path.to_string_lossy();
    if cfg!(windows) {
        name.replace('/', "\\").to_lowercase()
    } else {
        name.into_owned()
    }
}

pub(crate) fn unique_name(output: &str, used: &std::collections::HashSet<String>) -> String {
    if output.is_empty() {
        return String::new();
    }
    let path = Path::new(output);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let before_number = stem.find('#').map_or(stem.as_ref(), |start| {
        stem[..start]
            .trim_end_matches('[')
            .trim_end_matches(['_', '-', ' ', '.'])
    });
    let (prefix, suffix) = stem.split_at(before_number.len());
    for i in 1.. {
        let mut name = format!("{prefix}_{i}{suffix}");
        if let Some(ext) = path.extension() {
            name.push('.');
            name.push_str(&ext.to_string_lossy());
        }
        let candidate = path.with_file_name(name).to_string_lossy().into_owned();
        if !used.contains(&output_key(Path::new(&candidate))) && !Path::new(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// A file-name-safe version of a comp name.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        "comp".into()
    } else {
        cleaned
    }
}

/// A movie's file name stem from a sequence pattern's: the frame number run
/// (`_[####]`, `####`) goes.
pub fn without_frame_run(stem: &str) -> String {
    let Some(start) = stem.find('#') else {
        return stem.to_owned();
    };
    let end = start + stem[start..].chars().take_while(|&c| c == '#').count();
    let (mut prefix, mut suffix) = (&stem[..start], &stem[end..]);
    if prefix.ends_with('[') && suffix.starts_with(']') {
        prefix = &prefix[..prefix.len() - 1];
        suffix = &suffix[1..];
    }
    let prefix = if suffix.is_empty() {
        prefix.trim_end_matches(['_', '-', ' ', '.'])
    } else {
        prefix
    };
    let joined = format!("{prefix}{suffix}");
    if joined.is_empty() {
        "output".into()
    } else {
        joined
    }
}

/// The file an output folder gets: `name_[####].png` for a sequence,
/// `name.mp4` for a movie.
pub fn default_file_name(comp: &str, format: ExportFormat) -> String {
    let name = sanitize(comp);
    if format.is_image() {
        format!("{name}_[####].{}", format.extension())
    } else {
        format!("{name}.{}", format.extension())
    }
}

/// The part of `start..=end` a comp of `frames` frames renders: AE limits the
/// range to the comp. `None` when nothing of it is inside.
pub fn limited_range(start: i64, end: i64, frames: i64) -> Option<(i64, i64)> {
    let (start, end) = (start.max(0), end.min(frames - 1));
    (start <= end).then_some((start, end))
}

/// The output file to write (AE rules):
/// - an empty one is refused (it would land in the process's working
///   directory, `/` for an app started from Finder);
/// - a folder (ending in a separator, or an existing directory) gets
///   `<comp>_[####].<ext>` inside it;
/// - one that is not a whole path is in the folder outputs begin in, not in the program's;
/// - the format decides the extension: a missing one is added, another image
///   or movie extension is replaced (the panel says so,
///   [`extension_follows_format`]).
pub fn output_path_for(
    output: &Path,
    format: ExportFormat,
    comp: &str,
    tr: Translate,
) -> Result<PathBuf, RenderError> {
    output_path_if_for(output, format, comp, Path::is_dir, tr)
}

/// [`output_path_for`] with what the disk says of a path: whether it is a folder.
pub fn output_path_if_for(
    output: &Path,
    format: ExportFormat,
    comp: &str,
    is_folder_there: impl Fn(&Path) -> bool,
    tr: Translate,
) -> Result<PathBuf, RenderError> {
    let text = output.as_os_str().to_string_lossy();
    if text.trim().is_empty() {
        return Err(RenderError::Other(
            tr("Choose where to render: Output To is empty.").to_owned(),
        ));
    }
    let is_folder = text.ends_with(['/', '\\']);
    let whole;
    let output = if output.is_absolute() || output.has_root() {
        output
    } else {
        whole = default_output_dir().join(output);
        &whole
    };
    if is_folder || output.file_name().is_none() || is_folder_there(output) {
        return Ok(output.join(default_file_name(comp, format)));
    }
    let known = output
        .extension()
        .and_then(|e| ExportFormat::parse(&e.to_string_lossy().to_ascii_lowercase()));
    Ok(match known {
        Some(f) if f == format => output.to_owned(),
        Some(_) => output.with_extension(format.extension()),
        None => {
            let mut name = output.file_name().unwrap_or_default().to_os_string();
            name.push(".");
            name.push(format.extension());
            output.with_file_name(name)
        }
    })
}
