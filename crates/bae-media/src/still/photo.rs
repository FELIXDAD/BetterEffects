//! HEIF and AVIF share their box layout with movies. Read the primary image
//! as one still even if the container has auxiliary images or a timeline.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Photo {
    Avif,
    Heif,
}

impl MediaFormat for Photo {
    fn id(&self) -> &str {
        match self {
            Self::Avif => "avif",
            Self::Heif => "heif",
        }
    }

    fn extensions(&self) -> &[&str] {
        match self {
            Self::Avif => &["avif"],
            Self::Heif => &["heic", "heif"],
        }
    }

    fn sniff(&self, header: &[u8]) -> bool {
        if header.len() < 16 || &header[4..8] != b"ftyp" {
            return false;
        }
        let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        if size < 16 {
            return false;
        }
        let major = &header[8..12];
        let compatible = &header[16..size.min(header.len())];
        let avif = matches!(major, b"avif" | b"avis")
            || (matches!(major, b"mif1" | b"msf1")
                && compatible
                    .chunks_exact(4)
                    .any(|brand| matches!(brand, b"avif" | b"avis")));
        match self {
            Self::Avif => avif,
            Self::Heif => {
                !avif
                    && matches!(
                        major,
                        b"heic"
                            | b"heix"
                            | b"heim"
                            | b"heis"
                            | b"hevc"
                            | b"hevx"
                            | b"mif1"
                            | b"msf1"
                    )
            }
        }
    }

    fn is_image(&self) -> bool {
        true
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        let frame = self.read(path)?;
        let bits = if frame.format == PixelFormat::Rgba16 {
            16
        } else {
            8
        };
        let mut video = still_video(frame.width, frame.height, bits, SampleType::UInt, self.id());
        video.color = frame.color.clone();
        video.alpha = frame.alpha;
        let info = MediaInfo {
            path: path.to_owned(),
            kind: MediaKind::Still,
            format: self.id().into(),
            video: Some(video),
            audio: Vec::new(),
            timecode: None,
            sequence: None,
        };
        Ok(Box::new(Source {
            info,
            codec: *self,
            first: Some(frame),
        }))
    }
}

impl Photo {
    fn read(self, path: &Path) -> Result<CpuFrame, MediaError> {
        if let Some(crate::small::Small {
            size: [width, height],
            rgba,
        }) = crate::small::photo(path)
        {
            let alpha = if rgba.chunks_exact(4).any(|p| p[3] < 255) {
                AlphaMode::Premultiplied
            } else {
                AlphaMode::Opaque
            };
            return Ok(CpuFrame {
                width,
                height,
                format: PixelFormat::Rgba8,
                data: rgba,
                alpha,
                color: ColorInfo::srgb(),
                pixel_aspect: PixelAspect::SQUARE,
            });
        }
        // Keep the existing AV1 decoder usable without exposing movie timing.
        if matches!(self, Self::Avif) && crate::component::installed() {
            return crate::component::Movies
                .open(path)?
                .decode_cpu(&FrameRequest::new(0));
        }
        let message = match self {
            Self::Avif if cfg!(windows) => {
                "Cannot read AVIF. Check the file and install HEIF Image Extensions and AV1 Video Extension from Microsoft Store."
            }
            Self::Heif if cfg!(windows) => {
                "Cannot read HEIC or HEIF. Check the file and install HEIF Image Extensions and HEVC Video Extensions from Microsoft Store."
            }
            Self::Avif => "Cannot read AVIF. Check the file or convert the image to PNG.",
            Self::Heif => "Cannot read HEIC or HEIF. Check the file or convert the image to PNG.",
        };
        Err(MediaError::Photo(message))
    }
}

struct Source {
    info: MediaInfo,
    codec: Photo,
    // Move the decoded pixels into the library's cache on the first request.
    first: Option<CpuFrame>,
}

impl MediaSource for Source {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn decode_cpu(&mut self, _: &FrameRequest) -> Result<CpuFrame, MediaError> {
        self.first
            .take()
            .map_or_else(|| self.codec.read(&self.info.path), Ok)
    }
    fn decode_picture(&mut self, _: bool) -> Option<Result<CpuFrame, MediaError>> {
        Some(self.decode_cpu(&FrameRequest::new(0)))
    }
}
