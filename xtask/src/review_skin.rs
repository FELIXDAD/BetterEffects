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
    match args {
        [root] => review(Path::new(root), None),
        [root, id, frame] => review(Path::new(root), Some((id, Path::new(frame)))),
        _ => {
            anyhow::bail!("usage: xtask review-skin <installed package> [<motion id> <host frame>]")
        }
    }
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

fn review(root: &Path, preview: Option<(&str, &Path)>) -> Result<()> {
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
    let market = doc.get("market");
    let field = |key: &str| {
        market
            .and_then(|m| m.get(key))
            .and_then(toml::Value::as_str)
    };
    let skin_first = field("kind").map_or_else(
        || {
            !["preset", "template", "font"]
                .iter()
                .any(|k| doc.contains_key(*k))
        },
        |kind| kind == "skin",
    );
    let motion = skin_first && field("category") == Some("motion");
    let mut matched = preview.is_none();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for declaration in skins {
        let path = declaration
            .get("file")
            .and_then(toml::Value::as_str)
            .context("missing skin file")?;
        let path = Path::new(path);
        let text = load(path, 256 << 10)?;
        let skin = bae_prefs::skin::resolve_package(std::str::from_utf8(&text)?)
            .map_err(anyhow::Error::msg)
            .with_context(|| path.display().to_string())?;
        ensure!(
            skin.issues.is_empty(),
            "{}: {}",
            path.display(),
            skin.issues.join(", ")
        );
        ensure!(
            motion == skin.motion_only,
            "use skin/motion for motion-only packs"
        );
        let parent = path.parent().context("missing skin directory")?;
        let actors = &skin.extension.actors;
        let atlas = bae_prefs::skin::decode_actors(actors, |name| {
            let asset = parent.join(name);
            let bytes =
                load(&asset, bae_prefs::skin::ACTOR_BYTES as u64).map_err(|e| e.to_string())?;
            if seen.insert(asset) {
                total += bytes.len() as u64;
                if total > TOTAL {
                    return Err("skin resources exceed 16 MiB".into());
                }
            }
            Ok(bytes)
        })
        .map_err(anyhow::Error::msg)?;
        if let Some((id, frame)) = preview
            && declaration.get("id").and_then(toml::Value::as_str) == Some(id)
        {
            ensure!(motion && !matched, "expected one motion pack");
            if let Some(atlas) = atlas {
                collage(frame, actors, atlas)?;
            }
            matched = true;
        }
        for name in skin.assets {
            let asset = parent.join(name);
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
    ensure!(matched, "missing motion pack");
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

// A still made from the same idle poses BAE displays. The frame comes from
// the review job's fixed scene, outside the installed package.
fn collage(
    frame: &Path,
    actors: &[bae_prefs::skin::Actor],
    atlas: bae_prefs::skin::ActorAtlas,
) -> Result<()> {
    use image::{Rgba, RgbaImage, imageops};
    let mut canvas = image::open(frame)?.into_rgba8();
    ensure!(canvas.dimensions() == (1280, 720), "invalid preview size");
    let tile = atlas.tile as u32;
    let sheet = RgbaImage::from_raw(atlas.width as u32, atlas.height as u32, atlas.rgba)
        .context("invalid actor atlas")?;
    let cols = sheet.width() / tile;
    let width = actors.len() as u32 * 144 + 16;
    let mut strip = RgbaImage::from_pixel(width, 152, Rgba([36, 36, 36, 255]));
    for (i, actor) in actors.iter().enumerate() {
        let slot = u32::from(actor.actions["idle"].slots[0]);
        let sprite = imageops::crop_imm(
            &sheet,
            (slot % cols) * tile,
            (slot / cols) * tile,
            tile,
            tile,
        );
        let x = 80 + i as i64 * 144 - i64::from(tile / 2);
        imageops::overlay(&mut strip, &sprite.to_image(), x, 76 - i64::from(tile / 2));
    }
    imageops::overlay(&mut canvas, &strip, i64::from((1280 - width) / 2), 284);
    let rgb = image::DynamicImage::ImageRgba8(canvas).into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(fs::File::create(frame)?, 88)
        .encode_image(&rgb)?;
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
        let stage = || review(package, None);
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
    fn motion_preview_uses_checked_atlas_and_rejects_mismatched_categories() {
        let tmp = tempfile::tempdir().unwrap();
        let package = tmp.path().join("installed");
        fs::create_dir_all(package.join("actors")).unwrap();
        let doc = package.join("bae-plugin.toml");
        let file = "[[skin]]\nid='p'\nfile='demo.toml'\n";
        fs::write(&doc, format!("[market]\ncategory='motion'\n{file}")).unwrap();
        fs::write(package.join("demo.toml"), "skin_version=2\n[[actor]]\nwho='agent:*'\nidle={file='actors/idle.png'}\nportrait='actors/large.png'\n").unwrap();
        let frame = tmp.path().join("fixed.jpg");
        image::RgbImage::new(1280, 720).save(&frame).unwrap();
        let apply = || review(&package, Some(("p", &frame)));
        let sprite = image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 255]));
        sprite.save(package.join("actors/idle.png")).unwrap();
        assert!(apply().is_err());
        fs::write(package.join("actors/large.png"), b"not an image").unwrap();
        assert!(apply().is_err());
        sprite.save(package.join("actors/large.png")).unwrap();
        apply().unwrap();
        let result = image::open(&frame).unwrap().to_rgb8();
        assert!(result.get_pixel(640, 360)[0] > 220);
        assert!(result.get_pixel(0, 0)[0] < 20);
        assert!(review(&package, Some(("absent", &frame))).is_err());
        fs::write(&doc, file).unwrap();
        assert!(apply().is_err());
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
