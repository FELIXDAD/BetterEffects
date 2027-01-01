//! File contributions use the same readers at inspection, installation and import.

use std::{io::Read, path::Path};

pub(crate) fn check(kind: &str, path: &Path, bytes: &[u8]) -> Result<(), String> {
    use bae_media::AudioSource as _;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let valid = match kind {
        "graphic" => return crate::import::svg::check(bytes),
        "tutorial" => return tutorial(path),
        "model" => return bae_render::model::check_glb(bytes),
        "video" => bae_media::portable_movie(bytes),
        "picture" => {
            let png = ext.eq_ignore_ascii_case("png");
            let signature = if png {
                bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            } else {
                bytes.starts_with(b"\xff\xd8\xff")
            };
            signature
                && bae_import::formats()
                    .open(path, &Default::default())
                    .is_ok_and(|mut still| {
                        still
                            .info()
                            .video
                            .as_ref()
                            .is_some_and(|v| v.width.saturating_mul(v.height) <= 64_000_000)
                            && still.decode_cpu(&bae_media::FrameRequest::new(0)).is_ok()
                    })
        }
        "music" | "sound-effect" => {
            let header = if ext.eq_ignore_ascii_case("wav") {
                bytes.starts_with(b"RIFF")
                    && bytes.get(8..12) == Some(b"WAVE")
                    && u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize
                        <= bytes.len() - 8
            } else {
                bytes.starts_with(b"ID3") || matches!(bytes, [0xff, tag, ..] if tag & 0xe0 == 0xe0)
            };
            header
                && bae_media::FileAudio::open(path)
                    .and_then(|mut source| source.read(0, 512))
                    .is_ok_and(|audio| audio.frames() > 0)
        }
        _ => return Err(format!("unsupported data kind {kind}")),
    };
    valid
        .then_some(())
        .ok_or_else(|| format!("invalid {kind} file"))
}

fn tutorial(path: &Path) -> Result<(), String> {
    use bae_model::project::{OpenOptions, open_zip};
    let mut zip = open_zip(std::fs::File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if zip.len() > 4096 {
        return Err("too many exercise files".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut left = 30_000_000u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.enclosed_name().ok_or("invalid exercise path")?;
        if f.is_symlink() || !names.insert(name) || f.size() > left {
            return Err("unsafe or oversized exercise entry".into());
        }
        let size = f.size();
        if std::io::copy(&mut f.take(size + 1), &mut std::io::sink()).map_err(|e| e.to_string())?
            != size
        {
            return Err("invalid exercise entry size".into());
        }
        left -= size;
    }
    let project = bae_model::Project::open_with(
        path,
        &OpenOptions {
            load_references: false,
        },
    )
    .map_err(|e| e.to_string())?;
    let items = bae_package::collect::collect(&project.stage, &Default::default());
    if !items.external_projects.is_empty()
        || items
            .assets
            .iter()
            .filter_map(|a| a.file.as_ref())
            .any(|f| {
                !f.original.is_empty()
                    && (!f.is_embedded()
                        || !names.contains(Path::new(f.relative.as_deref().unwrap_or_default())))
            })
    {
        return Err("embed all exercise media and projects".into());
    }
    Ok(())
}
