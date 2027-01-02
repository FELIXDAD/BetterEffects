//! Content-addressed copies of files owned by removable extensions.

use crate::{PackageError, error::io_err};
use bae_model::{AssetFile, asset::hash_file, durable};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const DIR: &str = "BAE Footage";
const LIMIT: u64 = 30_000_000;

pub(crate) fn beside(relative: &str) -> bool {
    let path = Path::new(relative);
    path.parent() == Some(Path::new("../BAE Footage")) && path.file_name().is_some()
}

fn regular(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// Keep one immutable copy beside the project, or in the application's data
/// directory while untitled. Other documents and undo may still use that copy.
pub fn keep(source: &Path, parent: &Path) -> Result<PathBuf, PackageError> {
    regular(source).map_err(io_err(source))?;
    let hash = hash_file(source).map_err(io_err(source))?;
    let mut ext = source.extension().unwrap_or_default().to_ascii_lowercase();
    if ext == "jpeg" {
        ext = "jpg".into();
    }
    let dest = parent.join(DIR).join(&hash).with_extension(ext);
    publish(source, &dest, &hash).map_err(io_err(&dest))?;
    Ok(dest)
}

fn publish(source: &Path, dest: &Path, hash: &str) -> io::Result<()> {
    let dir = dest.parent().unwrap();
    fs::create_dir_all(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let verify = |file: &Path| {
        regular(file)?;
        if hash_file(file)? != hash {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    };
    if dest.try_exists()? {
        return verify(dest);
    }
    // A competing import can win, including from another host on the share.
    // Publish only complete, verified files and never replace the winner.
    regular(source)?;
    let mut input = File::open(source)?.take(LIMIT + 1);
    let mut i = 0u64;
    let (tmp, mut output) = loop {
        let path = dir.join(format!(".{}-{i}.part", std::process::id()));
        match File::create_new(&path) {
            Ok(f) => break (path, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && i < 128 => i += 1,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        io::copy(&mut input, &mut output)?;
        durable::sync_file(&output)?;
        drop(output);
        verify(&tmp)?;
        durable::publish_new(&tmp, dest)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(tmp);
        if e.kind() == io::ErrorKind::AlreadyExists {
            return verify(dest);
        }
        return Err(e);
    }
    Ok(())
}

/// Only a managed basename in the reserved directory opts into relocation.
/// Verify the digest before publishing, even for a project from another host.
pub(crate) fn relocate(file: &mut AssetFile, parent: &Path) -> Result<(), PackageError> {
    if !file.is_embedded()
        && let Some(dest) = copy_beside(Path::new(&file.original), parent)?
    {
        let copy = AssetFile::from_path(&dest, None, false).map_err(io_err(&dest))?;
        file.original = copy.original;
        file.mtime_ms = copy.mtime_ms;
        file.size = copy.size;
    }
    Ok(())
}

/// Carry a managed file along with a native project or an interchange export.
/// Ordinary footage keeps its original location.
pub fn copy_beside(source: &Path, parent: &Path) -> Result<Option<PathBuf>, PackageError> {
    let Some(dir) = source.parent().filter(|d| d.ends_with(DIR)) else {
        return Ok(None);
    };
    let Some(hash) = source.file_stem().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    if hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || dir.parent() == Some(parent)
        || !matches!(
            source.extension().and_then(|e| e.to_str()),
            Some("png" | "jpg" | "mov" | "mp4" | "wav" | "mp3" | "glb")
        )
    {
        return Ok(None);
    }
    let dest = parent.join(DIR).join(source.file_name().unwrap());
    publish(source, &dest, hash).map_err(io_err(&dest))?;
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn market_footage_identical_files_share_one_copy_and_collisions_are_safe() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("alpha.JPEG");
        let b = home.path().join("beta.jpg");
        fs::write(&a, b"same").unwrap();
        fs::write(&b, b"same").unwrap();
        let kept = keep(&a, home.path()).unwrap();
        assert_eq!(keep(&b, home.path()).unwrap(), kept);
        fs::write(&a, b"changed").unwrap();
        assert_ne!(keep(&a, home.path()).unwrap(), kept);
        assert_eq!(fs::read(&kept).unwrap(), b"same");
        fs::write(&kept, b"other").unwrap();
        assert!(keep(&b, home.path()).is_err());
        assert_eq!(fs::read(&kept).unwrap(), b"other");
        assert_eq!(fs::read_dir(home.path().join(DIR)).unwrap().count(), 2);
    }
}
