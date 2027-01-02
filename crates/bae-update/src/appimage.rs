//! The mount disappears with its process. Only the original image, which the
//! user may have renamed, and its neighbours survive a restart.
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use crate::{Kind, Place, Problem};

/// The file name inside a delta, independent of the installed file name.
pub(crate) const FILE: &str = "BAE.AppImage";

pub(crate) fn mounted() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDIR")?)
        .canonicalize()
        .ok()?;
    // Subprocesses can inherit APPDIR even when they are not in the image.
    (dir.join("bae") == std::env::current_exe().ok()? && dir.join("AppRun").is_file())
        .then_some(dir)
}

pub(crate) fn running() -> Option<Place> {
    mounted()?;
    place(Path::new(&std::env::var_os("APPIMAGE")?)).ok()
}

pub(crate) fn place(path: &Path) -> Result<Place, Problem> {
    let root = path.canonicalize().map_err(|_| Problem::NotAPackage)?;
    let mut magic = [0; 11];
    if !root.is_file()
        || fs::File::open(&root)
            .and_then(|mut f| f.read_exact(&mut magic))
            .is_err()
        || !magic.starts_with(b"\x7fELF")
        || &magic[8..] != b"AI\x02"
    {
        return Err(Problem::NotAPackage);
    }
    let mut name = std::ffi::OsString::from(".");
    name.push(root.file_name().ok_or(Problem::NotAPackage)?);
    name.push(".update");
    Ok(Place {
        kind: Kind::AppImage,
        waiting: root.with_file_name(name),
        root,
    })
}

pub(crate) fn keep(place: &Place) -> io::Result<()> {
    fs::create_dir_all(place.kept())?;
    let old = place.kept().join(FILE);
    fs::copy(&place.root, &old)?;
    executable(&old)
}

pub(crate) fn executable(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

pub(crate) fn replace(place: &Place) -> io::Result<()> {
    if !crate::stage::same(&place.kept().join(FILE), &place.root)? {
        return Err(io::Error::other(
            "AppImage changed while waiting for the update",
        ));
    }
    fs::rename(place.new_root(), &place.root)
}

pub(crate) fn restore(place: &Place) -> io::Result<()> {
    // rename is atomic. If the new file is still waiting, nothing was changed.
    let old = place.kept().join(FILE);
    if !place.new_root().exists() && old.is_file() {
        fs::rename(old, &place.root)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_image_rolls_back_without_touching_its_neighbours() {
        let temp = tempfile::tempdir().unwrap();
        let image = temp.path().join("My editor");
        fs::write(&image, b"unrelated file").unwrap();
        assert!(place(&image).is_err());
        let before = b"\x7fELF\x02\x01\x01\0AI\x02before";
        fs::write(&image, before).unwrap();
        let p = place(&image).unwrap();
        let neighbour = temp.path().join("project.bae");
        fs::write(&neighbour, b"mine").unwrap();
        p.prepare().unwrap();
        fs::create_dir(p.fresh()).unwrap();
        keep(&p).unwrap();
        fs::write(p.new_root(), b"after").unwrap();
        fs::write(&image, b"another copy").unwrap();
        assert!(replace(&p).is_err());
        restore(&p).unwrap();
        assert_eq!(fs::read(&image).unwrap(), b"another copy");
        fs::write(&image, before).unwrap();
        replace(&p).unwrap();
        assert_eq!(fs::read(&image).unwrap(), b"after");
        restore(&p).unwrap();
        restore(&p).unwrap();
        assert_eq!(fs::read(&image).unwrap(), before);
        assert_eq!(fs::read(neighbour).unwrap(), b"mine");
    }
}
