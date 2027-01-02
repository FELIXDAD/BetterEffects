//! Interpret the raw media settings once, inside the process owning the callbacks.
use super::{Formats, Movie};
use bae_aex_host::{service::Op, stay::FileFormat};
use bae_model::{FrameRate, Time, base64_bytes};
use serde_json::{Value, json};
use std::path::PathBuf;

/// The interleaved layout agreed with this output module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug)]
pub struct MovieTiming {
    /// Number of the first frame requested by the queue.
    pub first: i64,
    /// Original rational rate before fixed-point conversion.
    pub rate: bae_model::FrameRate,
}

/// Composition picture metadata carried into each output spec.
#[derive(Clone, Copy, Debug, Default)]
pub struct MoviePicture {
    /// Horizontal scale as a ratio. An absent value means square pixels.
    pub aspect: Option<[u32; 2]>,
    /// Composition poster time.
    pub poster: bae_model::Time,
    /// Drop-frame numbering.
    pub drop_frame: bool,
}

/// Plain settings shared by the separate editor and encoder processes.
#[derive(Debug)]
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
    pub picture: MoviePicture,
    /// Optional RGB output code points including full-range flag.
    pub cicp: Option<[u8; 4]>,
    /// ICC bytes for the output plug-in. Never a runner profile handle.
    pub icc: Vec<u8>,
    /// Same association for the output label and the mapped pixels.
    pub alpha: MovieAlpha,
    /// None for a silent movie.
    pub sound: Option<MovieSound>,
    /// Private flattened data.
    pub options: Vec<u8>,
}

/// One ordinary file import. The runner receives no project handles.
#[derive(Debug)]
pub struct FileImport {
    /// File selected by the user.
    pub path: PathBuf,
    /// None for a still, otherwise whether members are sorted by name.
    pub sequence: Option<bool>,
    /// Inclusive first and last file numbers, when restricted.
    pub range: Option<(i64, i64)>,
}

impl MovieSound {
    fn from_audio(a: &Value) -> Option<Self> {
        let (encoding, bytes) = match a[2].as_str()? {
            "pcm_s8" => (2, 1),
            "pcm_s16le" => (2, 2),
            "pcm_f32le" => (3, 4),
            _ => return None,
        };
        let rate = number(&a[0])?;
        let sound = Self {
            encoding,
            bytes,
            rate,
            channels: a[1].as_u64()?.try_into().ok()?,
        };
        sound.len_for(rate)?;
        Some(sound)
    }

    // Write forward: a packed sample never exceeds its four-byte input.
    // The final byte of the mapping belongs to the cancellation flag.
    pub(super) fn pack(self, count: u32, map: &mut [u8]) -> Result<(), String> {
        self.len_for(count).ok_or("invalid AEIO sample count")?;
        let n = count as usize * usize::from(self.channels);
        if map.len() <= n * 4 {
            return Err("short AEIO sound block".into());
        }
        let bytes = usize::from(self.bytes);
        let full = 1u32 << (bytes * 8 - 1);
        let sign = if self.encoding == 1 { full } else { 0 };
        let full = f64::from(full);
        for i in 0..n {
            let v = f32::from_ne_bytes(map[i * 4..][..4].try_into().unwrap());
            let raw = if self.encoding == 3 {
                v.to_le_bytes()
            } else {
                let v = (f64::from(v) * full).round().clamp(-full, full - 1.) as i32;
                (v as u32 ^ sign).to_le_bytes()
            };
            map[i * bytes..][..bytes].copy_from_slice(&raw[..bytes]);
        }
        Ok(())
    }
}

fn number(v: &Value) -> Option<u32> {
    v.as_u64()?.try_into().ok()
}

impl FileImport {
    fn parse(data: &Value) -> Option<Self> {
        let sequence = match data[2].as_str()? {
            "single" => None,
            "sequence" => Some(false),
            "alphabetical" => Some(true),
            _ => return None,
        };
        let range = match data.get(3)? {
            Value::Null => None,
            pair => Some((pair[0].as_i64()?, pair[1].as_i64()?)),
        };
        Some(Self {
            path: data[1].as_str()?.into(),
            sequence,
            range,
        })
    }
}

impl MovieSpec {
    // Field order is shared with bae_aex::writer::setup. Decode here, next
    // to the native labels so the host needs no additional schema.
    fn parse(format: FileFormat, data: &Value) -> Option<Self> {
        let pair = |v: &Value| Some([number(&v[0])?, number(&v[1])?]);
        let [num, den] = pair(&data[3])?;
        if num == 0 || den == 0 {
            return None;
        }
        let rate = FrameRate { num, den };
        let fps = (rate.as_f64() * 65536.0).round();
        if !(1.0..=f64::from(i32::MAX)).contains(&fps) {
            return None;
        }
        let alpha = match data[9].as_str()? {
            "Straight" => MovieAlpha::Straight,
            "Premultiplied" => MovieAlpha::Premultiplied,
            "Opaque" | "Ignore" => MovieAlpha::Rgb,
            _ => return None,
        };
        let byte = |v: &Value| u8::try_from(v.as_u64()?).ok();
        Some(Self {
            format,
            path: data[1].as_str()?.into(),
            size: pair(&data[2])?,
            timing: MovieTiming {
                first: data[4].as_i64()?,
                rate,
            },
            frames: match &data[5] {
                Value::Null => None,
                v => Some(v.as_u64()?),
            },
            fps: fps as i32,
            picture: MoviePicture {
                aspect: Some(pair(&data[6])?),
                poster: Time(data[7].as_i64()?),
                drop_frame: data[8].as_bool()?,
            },
            alpha,
            cicp: match &data[10] {
                Value::Null => None,
                v => Some([byte(&v[0])?, byte(&v[1])?, byte(&v[2])?, byte(&v[3])?]),
            },
            icc: base64_bytes::decode(data[11].as_str()?).ok()?,
            options: base64_bytes::decode(data[12].as_str()?).ok()?,
            sound: match data.get(13)? {
                Value::Null => None,
                v => Some(MovieSound::from_audio(v)?),
            },
        })
    }
}

impl Formats {
    /// Resolve one import or begin an output operation with the current
    /// runner's registration. No file callback or native spec leaves here.
    pub fn configure(
        &self,
        index: usize,
        signature: i32,
        active: &mut Option<Movie>,
    ) -> Result<Option<Value>, String> {
        let (data, _) = crate::general::service(Op::Read, "io/file", Value::Null)
            .map_err(|_| "missing file settings")?;
        let mode = data[0].as_str().ok_or("missing file operation")?;
        if mode == "import" {
            let request = FileImport::parse(&data).ok_or("invalid import settings")?;
            let path = self.import(index, signature, &request)?;
            return Ok(Some(Value::String(
                path.into_os_string()
                    .into_string()
                    .map_err(|_| "invalid file name")?,
            )));
        }
        let format = &self
            .modules
            .get(index)
            .filter(|m| m.format.signature == signature)
            .ok_or("no such AEIO writer")?
            .format;
        let spec = MovieSpec::parse(format.clone(), &data).ok_or("invalid AEIO movie settings")?;
        match mode {
            "options" => Ok(self
                .movie_options(spec)?
                .map(|v| Value::String(base64_bytes::encode(&v)))),
            "write" if active.is_some() => Err("movie already open".into()),
            "write" => {
                let movie = self.begin_movie(spec)?;
                let clock = movie.clock();
                let sound = movie
                    .layout()
                    .map(|a| json!([a.rate, a.channels, a.codec()]));
                *active = Some(movie);
                Ok(Some(json!([clock.num, clock.den, sound])))
            }
            _ => Err("unknown file operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_place_pcm_preserves_stop_flag_and_packs_the_negotiated_layout() {
        for bytes in [1u16, 2, 4] {
            for encoding in [1, 2, 3] {
                if encoding == 3 && bytes != 4 {
                    continue;
                }
                let sound = MovieSound {
                    encoding,
                    rate: 48000,
                    channels: 2,
                    bytes,
                };
                let mut data = [-1f32, 0., 1., 0.5]
                    .into_iter()
                    .flat_map(f32::to_ne_bytes)
                    .collect::<Vec<_>>();
                let original = data.clone();
                assert!(sound.pack(2, &mut data).is_err());
                assert_eq!(data, original);
                data.push(9);
                sound.pack(2, &mut data).unwrap();
                assert_eq!(data[16], 9);
                let n = usize::from(bytes);
                let half = 1u32 << (8 * n - 1);
                let expected = match encoding {
                    1 => [
                        0,
                        half,
                        half.wrapping_mul(2).wrapping_sub(1),
                        half + (half >> 1),
                    ],
                    2 => [half, 0, half - 1, half >> 1],
                    _ => [-1f32, 0., 1., 0.5].map(f32::to_bits),
                };
                for (i, v) in expected.iter().enumerate() {
                    assert_eq!(&data[i * n..][..n], &v.to_le_bytes()[..n]);
                }
            }
        }
    }

    #[test]
    fn import_service_keeps_wide_member_range_and_rejects_bad_orders() {
        let mut data = json!([
            "import",
            "sample.b3i",
            "sequence",
            [3_000_000_002i64, 3_000_000_003i64]
        ]);
        let parsed = FileImport::parse(&data).unwrap();
        assert_eq!(parsed.sequence, Some(false));
        assert_eq!(parsed.range, Some((3_000_000_002, 3_000_000_003)));
        data[2] = json!("reverse");
        assert!(FileImport::parse(&data).is_none());
    }
}
