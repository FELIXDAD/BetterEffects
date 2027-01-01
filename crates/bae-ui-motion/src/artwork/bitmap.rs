//! Windows paste. Prefer the actual PNG (straight alpha) to Windows' synthesized DIB.
use bae_platform::clipboard::Picture::{self, *};
use std::io::Write;
use std::path::PathBuf;

pub(super) enum Image {
    File(PathBuf),
    Encoded(&'static str, Vec<u8>),
    Pixels([u32; 2], Vec<u8>),
}

impl Image {
    pub(super) fn keep(self, dir: &std::path::Path) -> Result<PathBuf, String> {
        let save = |path: &std::path::Path| {
            bae_package::footage::keep(path, dir).map_err(|e| e.to_string())
        };
        let (ext, bytes) = match self {
            Self::File(path) => return save(&path),
            Self::Encoded(ext, bytes) => (ext, bytes),
            Self::Pixels(size, pixels) => (
                ".png",
                super::pictures::png(size, &pixels).map_err(|e| e.to_string())?,
            ),
        };
        let mut file = tempfile::Builder::new()
            .suffix(ext)
            .tempfile()
            .map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        save(file.path())
    }
}

pub(super) fn read(mut get: impl FnMut(Picture) -> Option<Vec<u8>>) -> Option<Image> {
    [Png, MimePng, V5, Dib, Files, Html, MimeHtml, Path]
        .into_iter()
        .find_map(|kind| {
            let bytes = get(kind)?;
            match kind {
                Png | MimePng => encoded(bytes),
                V5 | Dib => dib(&bytes),
                Files if word(&bytes, 16)? == 0 => {
                    let b = bytes.get(word(&bytes, 0)? as usize..)?;
                    file(std::str::from_utf8(b.split(|&v| v == 0).next()?).ok()?)
                }
                Files | Path => {
                    let offset = if kind == Files {
                        word(&bytes, 0)? as usize
                    } else {
                        0
                    };
                    let wide = bytes
                        .get(offset..)?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| u16::from_le_bytes(*p))
                        .take_while(|&v| v != 0)
                        .collect::<Vec<_>>();
                    file(&String::from_utf16(&wide).ok()?)
                }
                Html | MimeHtml => {
                    // Never fetch a URL or access a local path supplied by a web page.
                    let s = std::str::from_utf8(bytes.split(|&b| b == 0).next()?).ok()?;
                    let tag = s
                        .split('<')
                        .find(|tag| {
                            tag.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("img"))
                                && tag.as_bytes().get(3).is_some_and(u8::is_ascii_whitespace)
                        })?
                        .split('>')
                        .next()?;
                    let i = tag.as_bytes().windows(4).position(|w| {
                        w[0].is_ascii_whitespace() && w[1..].eq_ignore_ascii_case(b"src")
                    })?;
                    let src = tag[i + 4..]
                        .trim_start()
                        .strip_prefix('=')?
                        .trim_start()
                        .trim_start_matches(['\'', '"'])
                        .split(['\'', '"', ' ', '\r', '\n'])
                        .next()?;
                    let (mime, raw) = src.split_once(',')?;
                    if !["data:image/png;base64", "data:image/jpeg;base64"]
                        .iter()
                        .any(|m| mime.eq_ignore_ascii_case(m))
                    {
                        return None;
                    }
                    encoded(bae_model::base64_bytes::decode(raw).ok()?)
                }
            }
        })
}

fn file(s: &str) -> Option<Image> {
    let s = s.trim().trim_matches('"');
    let [drive, b':', b'\\' | b'/', ..] = s.as_bytes() else {
        return None;
    };
    if !drive.is_ascii_alphabetic() || s[2..].contains(':') {
        return None;
    }
    let ext = s.rsplit_once('.')?.1;
    ["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"]
        .iter()
        .any(|e| ext.eq_ignore_ascii_case(e))
        .then(|| Image::File(s.into()))
}

fn encoded(data: Vec<u8>) -> Option<Image> {
    let ext = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let info = png::Decoder::new(std::io::Cursor::new(&data))
            .read_info()
            .ok()?;
        let (w, h) = info.info().size();
        if w.checked_mul(h)? > 64_000_000 {
            return None;
        }
        ".png"
    } else if data.starts_with(b"\xff\xd8\xff") {
        ".jpg"
    } else {
        return None;
    };
    Some(Image::Encoded(ext, data))
}

fn word(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn dib(b: &[u8]) -> Option<Image> {
    let header = word(b, 0)? as usize;
    let w = word(b, 4)?;
    let height = word(b, 8)? as i32;
    let h = height.unsigned_abs();
    let n = match word(b, 12)? {
        0x00180001 => 3,
        0x00200001 => 4,
        _ => return None,
    };
    if !matches!(header, 40 | 52 | 56 | 108 | 124)
        || w == 0
        || h == 0
        || w.checked_mul(h)? > 64_000_000
    {
        return None;
    }
    let mut start = header;
    let mut channels = [2, 1, 0, 3];
    let alpha = match word(b, 16)? {
        0 => false,
        compression @ (3 | 6) if n == 4 => {
            let count = if header >= 56 || compression == 6 {
                4
            } else {
                3
            };
            if header == 40 {
                start += 4 * count;
            }
            for (i, c) in channels.iter_mut().enumerate().take(count) {
                *c = match word(b, 40 + i * 4)? {
                    255 => 0,
                    0xff00 => 1,
                    0xff0000 => 2,
                    0xff000000 => 3,
                    0 if i == 3 => break,
                    _ => return None,
                };
            }
            count == 4 && word(b, 52)? != 0
        }
        _ => return None,
    };
    start = start.checked_add((word(b, 32)? as usize).checked_mul(4)?)?;
    let stride = (w as usize * n).next_multiple_of(4);
    let data = b.get(start..start.checked_add(stride * h as usize)?)?;
    // Legacy BI_RGB reserves the fourth byte. Some editors store alpha
    // there without declaring a mask; an all-zero reserved plane is opaque.
    let alpha =
        alpha || (n == 4 && word(b, 16)? == 0 && data.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    let [r, g, blue, a] = channels;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let row = if height > 0 { h - 1 - y } else { y } as usize;
        for p in data[row * stride..][..w as usize * n].chunks_exact(n) {
            pixels.extend_from_slice(&[p[r], p[g], p[blue], if alpha { p[a] } else { 255 }]);
        }
    }
    Some(Image::Pixels([w, h], pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mock(data: &[(Picture, &[u8])]) -> Option<Image> {
        read(|kind| {
            data.iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, b)| b.to_vec())
        })
    }

    #[test]
    fn paste_image_png_browser_and_html() {
        let png = super::super::pictures::png([1, 1], &[44, 33, 22, 121]).unwrap();
        let html = format!(
            "Version:1.0\r\n<img SRC=\"data:image/png;base64,{}\">",
            bae_model::base64_bytes::encode(&png)
        );
        let dir = tempfile::tempdir().unwrap();
        for (kind, b) in [
            (Png, &png[..]),
            (MimePng, &png),
            (Html, html.as_bytes()),
            (MimeHtml, html.as_bytes()),
        ] {
            let path = mock(&[(kind, b)]).unwrap().keep(dir.path()).unwrap();
            assert_eq!(std::fs::read(path).unwrap(), png);
        }
        assert!(mock(&[(Html, b"<img src='https://invalid/img.png'>")]).is_none());
    }

    #[test]
    fn paste_image_snip_wechat_and_photoshop() {
        let mut b = vec![0u8; 40];
        b[0] = 40;
        b[4] = 1;
        b[8] = 2;
        b[12] = 1;
        b[14] = 24;
        b.extend([1, 2, 3, 0, 4, 5, 6, 0]);
        let Some(Image::Pixels([1, 2], p)) = mock(&[(Dib, &b)]) else {
            panic!()
        };
        assert_eq!(p, [6, 5, 4, 255, 3, 2, 1, 255]);
        b[14] = 32;
        let Some(Image::Pixels(_, p)) = mock(&[(Png, b"bad"), (Dib, &b)]) else {
            panic!()
        };
        assert_eq!(p[3], 255);
        b.resize(124, 0);
        b[0] = 124;
        b[16] = 3;
        b[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        b[40..56].copy_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255]);
        b.extend([1, 2, 3, 0, 4, 5, 6, 128]);
        let Some(Image::Pixels(_, p)) = mock(&[(V5, &b)]) else {
            panic!()
        };
        assert_eq!(p, [3, 2, 1, 0, 6, 5, 4, 128]);
        for i in 0..b.len() {
            assert!(mock(&[(V5, &b[..i])]).is_none());
        }
    }

    #[test]
    fn paste_image_explorer_or_copy_path() {
        let path = r"C:\Pictures\截图 1.png";
        let wide = path
            .encode_utf16()
            .chain([0, 0])
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let mut drop = vec![0; 20];
        drop[0] = 20;
        drop[16] = 1;
        drop.extend(&wide);
        for (k, b) in [(Files, &drop), (Path, &wide)] {
            assert!(matches!(mock(&[(k,b)]),Some(Image::File(p)) if p==std::path::Path::new(path)));
        }
        assert!(file(r"\\server\evil.png").is_none());
    }
}
