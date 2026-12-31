//! Uncompressed sample layouts the exporters write: AE's Audio Bit Depth
//! (8, 16 or 32 Bit), and 24-bit. Movies name them as `pcm_*` codecs in
//! [`crate::export::AudioEncodeSettings`].

/// One sample's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pcm {
    /// 8-bit integer: signed in movies, unsigned in WAV files.
    Int8,
    Int16,
    Int24,
    /// 32-bit float.
    Float32,
}

impl Pcm {
    /// The layout for a bit depth (8, 16, 24 or 32).
    pub fn from_bits(bits: u16) -> Option<Self> {
        match bits {
            8 => Some(Self::Int8),
            16 => Some(Self::Int16),
            24 => Some(Self::Int24),
            32 => Some(Self::Float32),
            _ => None,
        }
    }

    /// The layout a movie's `pcm_*` audio codec names.
    pub fn from_codec(codec: &str) -> Option<Self> {
        [Self::Int8, Self::Int16, Self::Int24, Self::Float32]
            .into_iter()
            .find(|p| p.codec() == codec)
    }

    /// The movie audio codec name.
    pub fn codec(self) -> &'static str {
        match self {
            Self::Int8 => "pcm_s8",
            Self::Int16 => "pcm_s16le",
            Self::Int24 => "pcm_s24le",
            Self::Float32 => "pcm_f32le",
        }
    }

    /// Fill a caller-owned interleaved buffer without allocating a second copy.
    pub fn write_into(self, samples: &[f32], out: &mut [u8]) {
        let n = usize::from(self.bytes());
        assert_eq!(samples.len() * n, out.len());
        for (&s, dst) in samples.iter().zip(out.chunks_exact_mut(n)) {
            let bytes = if self.is_float() {
                s.to_le_bytes()
            } else {
                int(s, self.bits().into()).to_le_bytes()
            };
            dst.copy_from_slice(&bytes[..n]);
        }
    }

    pub fn bits(self) -> u16 {
        match self {
            Self::Int8 => 8,
            Self::Int16 => 16,
            Self::Int24 => 24,
            Self::Float32 => 32,
        }
    }

    pub fn bytes(self) -> u16 {
        self.bits() / 8
    }

    pub fn is_float(self) -> bool {
        self == Self::Float32
    }

    /// Appends `samples` little-endian; integers are scaled by 2^(bits-1) and
    /// clipped, 8-bit ones signed.
    pub fn write(self, samples: &[f32], out: &mut Vec<u8>) {
        out.reserve(samples.len() * usize::from(self.bytes()));
        for &s in samples {
            match self {
                Self::Float32 => out.extend_from_slice(&s.to_le_bytes()),
                Self::Int8 => out.push(int(s, 8) as i8 as u8),
                Self::Int16 => out.extend_from_slice(&(int(s, 16) as i16).to_le_bytes()),
                Self::Int24 => out.extend_from_slice(&int(s, 24).to_le_bytes()[..3]),
            }
        }
    }
}

/// The writer can negotiate signed or offset-binary PCM, including 32-bit
/// integers. Keep the ordinary movie quantizer and write into shared memory.
pub fn write_integers(samples: &[f32], dst: &mut [u8], bytes: u16, unsigned: bool) {
    assert!(matches!(bytes, 1 | 2 | 4));
    let n = usize::from(bytes);
    assert_eq!(dst.len(), samples.len() * n);
    let bits = u32::from(bytes) * 8;
    let sign = if unsigned { 1u32 << (bits - 1) } else { 0 };
    for (&s, chunk) in samples.iter().zip(dst.chunks_exact_mut(n)) {
        let value = int(s, bits) as u32 ^ sign;
        chunk.copy_from_slice(&value.to_le_bytes()[..n]);
    }
}

/// `sample` as a signed `bits`-bit integer.
pub(crate) fn int(sample: f32, bits: u32) -> i32 {
    let full = (1i64 << (bits - 1)) as f64;
    (f64::from(sample) * full).round().clamp(-full, full - 1.0) as i32
}

#[cfg(test)]
mod tests {
    #[test]
    fn negotiated_integer_bytes_cover_signed_and_unsigned_extremes() {
        for n in [1u16, 2, 4] {
            let mut out = vec![0u8; usize::from(n) * 3];
            for unsigned in [true, false] {
                super::write_integers(&[-1., 0., 1.], &mut out, n, unsigned);
                let high: Vec<_> = out
                    .chunks_exact(usize::from(n))
                    .map(|s| s[s.len() - 1])
                    .collect();
                assert_eq!(
                    high,
                    if unsigned {
                        [0, 128, 255]
                    } else {
                        [128, 0, 127]
                    }
                );
            }
        }
    }

    #[test]
    fn mapped_pcm_matches_movie_bytes() {
        let samples = [-1.25, -1., -0.1234, 0., 0.875, 1., 1.4];
        for format in [
            super::Pcm::Int8,
            super::Pcm::Int16,
            super::Pcm::Int24,
            super::Pcm::Float32,
        ] {
            let mut expected = Vec::new();
            format.write(&samples, &mut expected);
            let mut dst = vec![0; expected.len()];
            format.write_into(&samples, &mut dst);
            assert_eq!(dst, expected);
        }
    }
    use super::*;

    #[test]
    fn layouts_and_codecs() {
        for bits in [8, 16, 24, 32] {
            let pcm = Pcm::from_bits(bits).unwrap();
            assert_eq!(pcm.bits(), bits);
            assert_eq!(Pcm::from_codec(pcm.codec()), Some(pcm));
        }
        assert_eq!(Pcm::from_bits(12), None);
        assert_eq!(Pcm::from_codec("aac"), None);
        let mut out = Vec::new();
        Pcm::Int16.write(&[0.25, -0.5, 1.5], &mut out);
        assert_eq!(out, [0x00, 0x20, 0x00, 0xC0, 0xFF, 0x7F]);
        out.clear();
        Pcm::Int8.write(&[-1.0, 0.5], &mut out);
        assert_eq!(out, [0x80, 0x40]);
        out.clear();
        Pcm::Float32.write(&[0.5], &mut out);
        assert_eq!(out, 0.5f32.to_le_bytes());
    }
}
