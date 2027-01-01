//! Publication checks for an installed skin in a fresh, isolated BAE home.
//! The released host already checked the manifest, package fingerprint and file names.

use anyhow::{Context as _, Result, ensure};
use image::ImageDecoder;
use std::collections::BTreeSet;
use std::fs;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};

const ICON: u64 = 32 << 10;
const BACKGROUND: u64 = 8 << 20;
const TOTAL: u64 = 16 << 20;

pub fn run(args: &[String]) -> Result<()> {
    let [root] = args else {
        anyhow::bail!("usage: xtask review-skin <installed package>")
    };
    review(Path::new(root))
}

// Build an allowlist before reading any referenced file. In particular a link
// in a parent folder must not let the reviewer read outside the package.
fn files(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "expected a regular folder"
        );
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() {
                dirs.push(entry.path());
            } else {
                ensure!(ty.is_file(), "not a regular file");
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                ensure!(
                    !matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "js" | "mjs" | "jsx" | "jsxinc" | "wgsl" | "css" | "html"
                    ),
                    "unexpected code in {}",
                    path.display()
                );
                files.insert(path.strip_prefix(root)?.to_owned());
            }
        }
    }
    Ok(files)
}

fn review(root: &Path) -> Result<()> {
    let files = files(root)?;
    let load = |path: &Path, max: u64| -> Result<Vec<u8>> {
        ensure!(
            path.components().all(|c| matches!(c, Component::Normal(_))) && files.contains(path),
            "missing or unsafe resource {}",
            path.display()
        );
        let file = root.join(path);
        ensure!(
            file.symlink_metadata()?.len() <= max,
            "{} is too large",
            path.display()
        );
        Ok(fs::read(file)?)
    };
    let manifest = load(Path::new("bae-plugin.toml"), 1 << 20)?;
    let doc: toml::Table = std::str::from_utf8(&manifest)?.parse()?;
    for (key, value) in &doc {
        match key.as_str() {
            "schema_version" | "plugin" | "market" | "skin" | "x" | "font" | "preset"
            | "template" => {}
            "permissions" | "dependencies" | "exports"
                if value.as_table().is_some_and(toml::Table::is_empty) => {}
            _ => anyhow::bail!("unexpected code, dependency or permission in {key}"),
        }
    }
    let skins = doc
        .get("skin")
        .and_then(toml::Value::as_array)
        .context("missing skin declarations")?;
    ensure!(!skins.is_empty(), "no skin declared");
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for skin in skins {
        let path = skin
            .get("file")
            .and_then(toml::Value::as_str)
            .context("missing skin file")?;
        let path = Path::new(path);
        let text = load(path, 256 << 10)?;
        let skin = bae_prefs::skin::resolve_toml(std::str::from_utf8(&text)?)
            .map_err(anyhow::Error::msg)
            .with_context(|| path.display().to_string())?;
        ensure!(
            skin.issues.is_empty(),
            "{}: {}",
            path.display(),
            skin.issues.join(", ")
        );
        for name in skin.assets {
            let asset = path.parent().context("missing skin directory")?.join(name);
            if !seen.insert(asset.clone()) {
                continue;
            }
            let ext = asset
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let limit = if ext == "svg" { ICON } else { BACKGROUND };
            let bytes = load(&asset, limit.min(TOTAL - total))?;
            total += bytes.len() as u64;
            if ext == "svg" {
                bae_prefs::skin::parse_icon(&bytes)
                    .map_err(anyhow::Error::msg)
                    .with_context(|| asset.display().to_string())?;
            } else {
                ensure!(
                    image(ext, &bytes),
                    "invalid static background {}",
                    asset.display()
                );
            }
        }
    }
    for path in files {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        {
            ensure!(seen.contains(&path), "undeclared icon {}", path.display());
        }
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

    #[test]
    fn reviewer_checks_the_installed_folder_without_starting_the_ui() {
        let tmp = tempfile::tempdir().unwrap();
        let package = tmp.path();
        let folder = package.join("blue/icons");
        let icon = folder.join("Selection.svg");
        fs::create_dir_all(&folder).unwrap();
        let plugin = "[[skin]]\nid='s'\nname='Sky'\nfile='blue/sky.toml'\n";
        let desc = package.join("bae-plugin.toml");
        fs::write(&desc, plugin).unwrap();
        let file = package.join("blue/sky.toml");
        let text = "skin_version=2\nbase='nord'\n[icons]\nSelection='icons/Selection.svg'\n";
        fs::write(&file, text).unwrap();
        let stage = || review(package);
        assert!(stage().is_err());
        let valid = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M1 1L12 12L2 12Z" fill="#ffffff"/></svg>"##;
        fs::write(&icon, valid).unwrap();
        stage().unwrap();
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
        fs::write(&desc, "[[skin]]\nfile='../bad.toml'").unwrap();
        assert!(stage().is_err());
    }

    #[test]
    fn review_tool_only_accepts_a_still_background() {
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
