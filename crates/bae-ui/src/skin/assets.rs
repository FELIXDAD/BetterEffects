//! Resolve assets once, relative to their skin file. Keep original bytes for
//! an exported copy. No file names or file handles reach the widget painters.
use super::{Arc, BTreeMap, Skin};
use bae_prefs::skin::{SkinIcon, parse_icon};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Resources {
    pub files: BTreeMap<String, Vec<u8>>,
    pub(super) key: String,
    pub icons: BTreeMap<String, SkinIcon>,
    pub background: Option<Arc<egui::ColorImage>>,
    pub(crate) atlas: Option<crate::pointers::Atlas>,
}

impl Resources {
    /// Actor files have already passed the stricter 1024 px validation.
    pub(crate) fn portrait(&self, name: &str) -> Option<egui::ColorImage> {
        decode("background.png", self.files.get(name)?).ok()
    }
}

impl PartialEq for Resources {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

/// Read only a regular file. Reject links in the package, including the
/// icons directory, and limit actual bytes even if a file is being replaced.
fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("expected a bounded regular skin file".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("skin file too large".into());
    }
    Ok(bytes)
}

impl Skin {
    /// Read a local or packaged skin, including every referenced resource.
    pub fn from_path(id: &str, path: &Path) -> Result<Self, String> {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Self::from_archive(id, &read(path, 17 * 1024 * 1024)?);
        }
        let bytes = read(path, 256 * 1024)?;
        let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        let mut skin = Self::from_toml(id, text).map_err(|e| e.to_string())?;
        if skin.name.is_empty() {
            skin.name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(64)
                .collect();
        }
        let root = path.parent().ok_or("missing skin folder")?;
        skin.load_resources(|name, max| {
            if let Some((folder, _)) = name.split_once('/')
                && !root
                    .join(folder)
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.is_dir())
            {
                return Err(format!("expected a regular {folder} directory"));
            }
            read(&root.join(name), max)
        })?;
        Ok(skin)
    }

    /// The caller can supply packaged files, local files or built-in bytes.
    /// Replace the previous set only after every asset has been validated.
    pub fn load_resources(
        &mut self,
        mut load: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        self.load_resources_with(&mut load)
    }

    // Share validation, decoding and the content digest across resource sources.
    #[inline(never)]
    fn load_resources_with(
        &mut self,
        load: &mut dyn FnMut(&str, usize) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let mut set = Resources::default();
        let mut digest = blake3::Hasher::new();
        if let Some(extra) = &self.extension {
            if let Some(atlas) = bae_prefs::skin::decode_actors(&extra.actors, |name| {
                let bytes = load(name, bae_prefs::skin::ACTOR_BYTES)?;
                // Bind both the slot order and tile size into the resource key.
                digest.update(name.as_bytes());
                set.files.insert(name.to_owned(), bytes.clone());
                Ok(bytes)
            })? {
                digest.update(&[atlas.tile as u8]);
                digest.update(&atlas.sizes);
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [atlas.width, atlas.height],
                    &atlas.rgba,
                );
                set.atlas = Some(crate::pointers::Atlas::new(image, atlas.tile, atlas.sizes));
            }
            for (key, path) in &extra.icons {
                let bytes = load(path, 32 * 1024)?;
                set.icons.insert(key.clone(), parse_icon(&bytes)?);
                set.files.insert(path.clone(), bytes);
            }
            if let Some(path) = &extra.background_file {
                let bytes = load(path, 8 * 1024 * 1024)?;
                let image = decode(path, &bytes).map_err(|e| e.to_string())?;
                set.background = Some(Arc::new(super::background::prepare(
                    image,
                    extra.style.background.blur,
                )));
                set.files.insert(path.clone(), bytes);
            }
        }
        if !set.files.is_empty() {
            for (name, bytes) in &set.files {
                digest.update(name.as_bytes());
                digest.update(&(bytes.len() as u64).to_le_bytes());
                digest.update(bytes);
            }
            digest.update(&[self.style().background.blur]);
            set.key = digest.finalize().to_hex().to_string();
        }
        self.resources = Arc::new(set);
        Ok(())
    }
}

/// Accept the named format only, with bounded dimensions before allocating
/// a pixel buffer. No generic sniffing, embedded profiles or animation.
fn decode(name: &str, bytes: &[u8]) -> image::ImageResult<egui::ColorImage> {
    use image::{
        DynamicImage, ImageDecoder, Limits,
        codecs::{jpeg::JpegDecoder, png::PngDecoder},
    };
    use std::io::{Cursor, Error, ErrorKind};
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(Error::new(ErrorKind::InvalidData, "background exceeds 8 MiB").into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(160 * 1024 * 1024);
    let input = Cursor::new(bytes);
    let image = match name {
        "background.png" => {
            let png = PngDecoder::with_limits(input, limits)?;
            if png.is_apng()? {
                return Err(Error::new(ErrorKind::InvalidData, "animated background").into());
            }
            DynamicImage::from_decoder(png)?
        }
        "background.jpg" => {
            let mut jpeg = JpegDecoder::new(input)?;
            jpeg.set_limits(limits)?;
            DynamicImage::from_decoder(jpeg)?
        }
        _ => return Err(Error::new(ErrorKind::InvalidData, "unknown background format").into()),
    }
    .into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        image.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    #[test]
    fn comparing_resources_uses_only_the_precomputed_content_key() {
        let a = Resources {
            key: "shared".into(),
            ..Resources::default()
        };
        let mut b = a.clone();
        b.files.insert("background.png".into(), vec![1]);
        assert_eq!(a, b);
        b.key = "different".into();
        assert_ne!(a, b);
    }

    fn png(width: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(
                &vec![95; width as usize * 3],
                width,
                1,
                ExtendedColorType::Rgb8,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn actor_archive_keeps_its_motion_only_manifest_and_tiles() {
        let text = "skin_version = 2\n[[actor]]\nwho='agent:*'\nidle={file='actors/rest.png'}";
        let mut skin = Skin::from_toml("custom-1", text).unwrap();
        assert!(skin.export_bytes().is_err());
        assert!(skin.load_resources(|_, _| Ok(vec![0])).is_err());
        skin.load_resources(|_, _| Ok(png(1))).unwrap();
        assert_eq!(skin.file_extension(), "zip");
        let archive = skin.export_bytes().unwrap();
        let back = Skin::from_archive(&skin.id, &archive).unwrap();
        assert_eq!(back, skin);
        assert!(
            bae_prefs::skin::resolve_toml(&back.to_toml())
                .unwrap()
                .motion_only
        );
        assert_eq!(Skin::from_json(&skin.id, &skin.to_json()).unwrap(), skin);
    }

    #[test]
    fn loading_a_skin_preserves_limits_order_and_the_last_complete_set() {
        let text =
            "skin_version = 2\n[icons]\nEye='icons/Eye.svg'\n[background]\nfile='background.png'";
        let mut skin = Skin::from_toml("custom-1", text).unwrap();
        let icon = b"<svg viewBox='0 0 16 16'><path d='M1 1L4 2L5 9Z'/></svg>";
        let mut calls = Vec::new();
        skin.load_resources(|name, max| {
            calls.push((name.to_owned(), max));
            Ok(if name == "icons/Eye.svg" {
                icon.to_vec()
            } else {
                png(1)
            })
        })
        .unwrap();
        assert_eq!(
            calls,
            [
                (String::from("icons/Eye.svg"), 32 * 1024),
                (String::from("background.png"), 8 * 1024 * 1024),
            ]
        );
        let back = Skin::from_archive(&skin.id, &skin.export_bytes().unwrap()).unwrap();
        assert!(!skin.resource_id().is_empty());
        assert_eq!(back.resource_id(), skin.resource_id());
        assert_eq!(back.resources.files, skin.resources.files);
        let before = skin.resources.clone();
        let err = skin
            .load_resources(|name, _| {
                if name == "background.png" {
                    return Err("unavailable background".into());
                }
                Ok(icon.to_vec())
            })
            .unwrap_err();
        assert_eq!(err, "unavailable background");
        assert!(Arc::ptr_eq(&before, &skin.resources));
    }

    #[test]
    fn images_are_bounded_and_prepared_before_activation() {
        let source = "skin_version = 2\n[background]\nfile = 'background.png'\nblur = 3";
        let mut skin = Skin::from_toml("custom-1", source).unwrap();
        let image = png(12);
        assert!(decode("background.jpg", &image).is_err());
        assert!(decode("background.png", &png(4097)).is_err());
        skin.load_resources(|_, _| Ok(image.clone())).unwrap();
        let before = skin.resources.background.as_ref().unwrap().clone();
        assert_eq!(before.size, [12, 1]);
        assert!(skin.load_resources(|_, _| Ok(vec![])).is_err());
        assert!(Arc::ptr_eq(
            &before,
            skin.resources.background.as_ref().unwrap()
        ));
    }
}
