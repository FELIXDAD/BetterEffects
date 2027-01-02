//! Operating-system file-type artwork. The API accepts a suffix, never a document path.
//! Call only on a background worker; a shell provider may take time to answer.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

/// Top-to-bottom, premultiplied RGBA in the display's sRGB color space.
pub struct Bitmap {
    pub side: usize,
    pub pixels: Vec<u8>,
}

/// A missing association or the system's blank page is not a useful icon.
pub fn lookup(extension: &str, side: usize) -> Option<Bitmap> {
    if !matches!(side, 16 | 32)
        || extension.is_empty()
        || extension.len() > 12
        || !extension.bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    #[cfg(target_os = "linux")]
    let bytes = linux::icon(extension, side)?;
    #[cfg(target_os = "macos")]
    let bytes = mac::icon(extension, side)?;
    #[cfg(windows)]
    let bytes = windows::icon(extension, side)?;
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let bytes = None::<Vec<u8>>?;
    if bytes.len() != side * side * 4 || !bytes.chunks_exact(4).any(|p| p[3] > 32) {
        return None;
    }
    Some(Bitmap {
        side,
        pixels: bytes,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn png(data: &[u8], side: usize) -> Option<Vec<u8>> {
    use image::{
        ImageFormat, ImageReader,
        imageops::{FilterType, resize},
    };
    let mut reader = ImageReader::with_format(std::io::Cursor::new(data), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    let mut rgba = reader.decode().ok()?.into_rgba8();
    for pixel in rgba.pixels_mut() {
        let a = u16::from(pixel[3]);
        for x in &mut pixel.0[..3] {
            *x = ((u16::from(*x) * a + 127) / 255) as u8;
        }
    }
    Some(resize(&rgba, side as u32, side as u32, FilterType::Triangle).into_raw())
}
