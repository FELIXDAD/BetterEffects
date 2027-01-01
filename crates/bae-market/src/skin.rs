//! Validate skin resources once, on the unpacked and enumerated package. No per-frame I/O.
use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::PathBuf;

use bae_i18n::tr;
use bae_plugin::{Diagnostic, Package};
use image::ImageDecoder;

use crate::{Level, Problem};

const ICON: u64 = 32 << 10;
const BACKGROUND: u64 = 8 << 20;
const TOTAL: u64 = 16 << 20;

fn invalid(file: &str, message: &str) -> Problem {
    Problem::Invalid(vec![Diagnostic::error(file, message)])
}

pub(crate) fn review(package: &Package, files: &[(String, PathBuf)]) -> Result<(), Problem> {
    let m = &package.manifest;
    let p = &m.permissions;
    if Level::of(m) != Level::Content
        || !m.effects.is_empty()
        || !m.exports.wgsl.is_empty()
        || !m.exports.js.is_empty()
        || !m.dependencies.is_empty()
        || p.project.is_some()
        || !p.filesystem.is_empty()
        || !p.network.is_empty()
        || p.clipboard.is_some()
        || p.render
        || p.process
        || p.gpu_native
    {
        return Err(invalid(
            "bae-plugin.toml",
            tr("A skin cannot include code or request permissions."),
        ));
    }
    let mut assets = BTreeSet::new();
    for (decl, checked) in m.skins.iter().zip(&package.skin_files) {
        if !checked.issues.is_empty() {
            return Err(invalid(
                &decl.file,
                &format!(
                    "{} {}",
                    tr("The skin is hard to read."),
                    checked.issues.join(", ")
                ),
            ));
        }
        assets.extend(checked.assets.iter().map(String::as_str));
    }
    let mut total = 0;
    for (file, path) in files {
        let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let declared = assets.remove(file.as_str());
        if matches!(
            ext.as_str(),
            "js" | "mjs" | "wgsl" | "jsx" | "jsxinc" | "html" | "css"
        ) || (ext == "svg" && !declared)
        {
            return Err(Problem::File(file.clone()));
        }
        if !declared {
            continue;
        }
        let icon = ext == "svg";
        let size = std::fs::symlink_metadata(path)?;
        total += size.len();
        let limit = if icon { ICON } else { BACKGROUND };
        if !size.is_file() || size.len() > limit || total > TOTAL {
            return Err(invalid(
                file,
                tr("The skin resource is too large or is not a regular file."),
            ));
        }
        let bytes = std::fs::read(path)?;
        if icon {
            bae_prefs::skin::parse_icon(&bytes)
                .map_err(|why| invalid(file, &format!("{} {why}", tr("Invalid skin icon."))))?;
        } else if !image(&ext, &bytes) {
            return Err(invalid(
                file,
                tr("Use a still PNG or JPEG up to 4096 pixels per side."),
            ));
        }
    }
    if let Some(missing) = assets.first() {
        return Err(invalid(missing, tr("A skin resource is missing.")));
    }
    Ok(())
}

fn image(ext: &str, bytes: &[u8]) -> bool {
    let input = Cursor::new(bytes);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 << 20);
    match ext {
        "png" => {
            let Ok(decoder) = image::codecs::png::PngDecoder::with_limits(input, limits) else {
                return false;
            };
            matches!(decoder.is_apng(), Ok(false)) && pixels(decoder)
        }
        "jpg" => {
            // Reject multi-picture containers and concatenated images before decoding.
            if !bytes.ends_with(&[0xff, 0xd9])
                || bytes
                    .windows(4)
                    .any(|s| s == b"MPF\0" || s == b"\xff\xd9\xff\xd8")
            {
                return false;
            }
            let Ok(mut decoder) = image::codecs::jpeg::JpegDecoder::new(input) else {
                return false;
            };
            decoder.set_limits(limits).is_ok() && pixels(decoder)
        }
        _ => false,
    }
}

fn pixels(decoder: impl ImageDecoder) -> bool {
    let (w, h) = decoder.dimensions();
    let n = decoder.total_bytes() as usize;
    (1..=4096).contains(&w)
        && (1..=4096).contains(&h)
        && decoder.read_image(&mut vec![0; n]).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use bae_platform::AppDirs;
    use std::fs;

    #[test]
    fn market_skin_checks_its_own_icons_before_install() {
        let tmp = tempfile::tempdir().unwrap();
        let package = tmp.path().join("package");
        let store = Store::new(&AppDirs::under_root(tmp.path()));
        let folder = package.join("blue/icons");
        let icon = folder.join("Selection.svg");
        fs::create_dir_all(&folder).unwrap();
        let plugin = format!(
            "schema_version=1\n[plugin]\nid='org.test.blue'\nversion='1.0.0'\napi='1.1'\nhost='>={}'\nname='Blue'\n[[skin]]\nid='s'\nname='Sky'\nfile='blue/sky.toml'\n",
            bae_platform::VERSION
        );
        let desc = package.join("bae-plugin.toml");
        fs::write(&desc, &plugin).unwrap();
        let file = package.join("blue/sky.toml");
        let text = "skin_version=2\nbase='nord'\n[icons]\nSelection='icons/Selection.svg'\n";
        fs::write(&file, text).unwrap();
        assert!(store.stage(&package).is_err());
        let valid = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M1 1L12 12L2 12Z" fill="#ffffff"/></svg>"##;
        fs::write(&icon, valid).unwrap();
        let stage = || store.stage(&package);
        stage().unwrap_or_else(|e| panic!("{}", e.sentence()));
        for invalid in [
            valid.replace("</svg>", "<script/></svg>"),
            valid.replace("#ffffff", "url(https://example.org)"),
            " ".repeat(32769),
        ] {
            fs::write(&icon, invalid).unwrap();
            assert!(stage().is_err());
        }
        fs::write(&icon, valid).unwrap();
        fs::write(&desc, format!("{plugin}\n[permissions]\nprocess=true\n")).unwrap();
        assert!(stage().is_err());
        fs::write(&desc, plugin).unwrap();
        fs::write(
            &file,
            format!("{text}\n[colors]\ntext='#2e3440'\npanel='#2e3440'\n"),
        )
        .unwrap();
        assert!(stage().is_err());
    }

    #[test]
    fn market_skin_only_accepts_a_still_background() {
        let image_data = image::RgbImage::new(4, 4);
        for (ext, fmt) in [
            ("png", image::ImageFormat::Png),
            ("jpg", image::ImageFormat::Jpeg),
        ] {
            let mut buf = Cursor::new(Vec::new());
            image_data.write_to(&mut buf, fmt).unwrap();
            assert!(image(ext, buf.get_ref()));
            assert!(!image(ext, &buf.get_ref()[..16]));
            let mut large = Cursor::new(Vec::new());
            image::RgbImage::new(4097, 1)
                .write_to(&mut large, fmt)
                .unwrap();
            assert!(!image(ext, large.get_ref()));
        }
        assert!(!image("png", b"GIF89a"));
        assert!(!image("jpg", b"video"));
    }
}
