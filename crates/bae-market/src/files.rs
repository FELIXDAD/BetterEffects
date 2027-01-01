//! What the files of a package may be and may be called, and its fingerprint.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bae_model::ColdSort as _;
use bae_plugin::contents::{self, has_a_use, is_litter, is_plain};
use bae_plugin::{PluginManifest, manifest};
use bae_update::signature::{measure, to_hex};
use sha2::{Digest as _, Sha256};

use crate::Problem;

/// All files of a package together.
pub const MOST_BYTES: u64 = 256 << 20;
pub const MOST_FILES: usize = 4096;

/// The manifest of the package in `root`, if it can be read: it says what some of the files are.
pub(crate) fn manifest_of(root: &Path) -> Option<PluginManifest> {
    let text = fs::read_to_string(root.join(manifest::MANIFEST_FILE)).ok()?;
    PluginManifest::parse(&text).ok()
}

/// Everything in the folder `root` that is of the package, in order. Fails for what may not be
/// in one.
pub fn list(root: &Path) -> Result<Vec<(String, PathBuf)>, Problem> {
    let mut found = Vec::new();
    // Ordinary packages use only well-known extensions and need no extra parse.
    let manifest = std::cell::OnceCell::new();
    let named = |name: &str| {
        manifest
            .get_or_init(|| manifest_of(root))
            .as_ref()
            .is_some_and(|m| contents::names(m, name))
    };
    let mut folders = vec![(String::new(), root.to_owned())];
    while let Some((below, folder)) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                let name = entry.file_name().to_string_lossy().into_owned();
                return Err(Problem::Name(name));
            };
            if is_litter(&name) {
                continue;
            }
            let name = format!("{below}{name}");
            // (Of a link: not of what it leads to.)
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push((format!("{name}/"), entry.path()));
            } else if !kind.is_file() || !(has_a_use(&name) || named(&name)) {
                return Err(Problem::File(name));
            } else if !is_plain(&name) {
                return Err(Problem::Name(name));
            } else {
                found.push((name, entry.path()));
            }
            if found.len() > MOST_FILES {
                return Err(Problem::TooLarge);
            }
        }
    }
    found.cold_sort();
    let mut names = BTreeSet::new();
    for (name, _) in &found {
        if !names.insert(name.to_lowercase()) {
            return Err(Problem::Name(name.clone()));
        }
    }
    Ok(found)
}

/// Deletes what [`list`] passes over: nothing is installed that is not in the fingerprint. From the
/// `source` of a repository also what no plug-in has a use for: its author works on it with that.
pub fn sweep(root: &Path, source: bool) -> io::Result<()> {
    let manifest = if source { manifest_of(root) } else { None };
    sweep_in(root, "", source, manifest.as_ref())
}

fn sweep_in(
    folder: &Path,
    below: &str,
    source: bool,
    manifest: Option<&PluginManifest>,
) -> io::Result<()> {
    let useless = |name: &str| {
        let named = || manifest.is_some_and(|m| contents::names(m, &format!("{below}{name}")));
        source && !has_a_use(name) && !named()
    };
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        match entry.file_type()?.is_dir() {
            true if is_litter(&name) => fs::remove_dir_all(&path)?,
            true => {
                sweep_in(&path, &format!("{below}{name}/"), source, manifest)?;
                // (Only an empty one goes.)
                let _ = fs::remove_dir(&path);
            }
            false if is_litter(&name) || useless(&name) => fs::remove_file(&path)?,
            false => {}
        }
    }
    Ok(())
}

/// The names in a zip, before anything of it is written: whether it is a package and in which
/// folder of it that is.
pub fn inside(zip: &Path) -> Result<Option<String>, Problem> {
    let unreadable = |e: &dyn std::fmt::Display| Problem::Unreadable(e.to_string());
    let archive = bae_model::project::open_zip(fs::File::open(zip)?).map_err(|e| unreadable(&e))?;
    if archive.len() > MOST_FILES {
        return Err(Problem::TooLarge);
    }
    let mut names = Vec::new();
    for name in archive.file_names() {
        names.push(name.map_err(|e| unreadable(&e))?.replace('\\', "/"));
    }
    let manifest = manifest::MANIFEST_FILE;
    if names.iter().any(|n| n == manifest) {
        return Ok(None);
    }
    let mut folders = names.iter().filter_map(|name| {
        let (folder, file) = name.split_once('/')?;
        (file == manifest && !is_litter(folder)).then(|| folder.to_owned())
    });
    match (folders.next(), folders.next()) {
        (Some(folder), None) => Ok(Some(folder)),
        _ => Err(Problem::NotAPackage),
    }
}

/// What the files are, all of them together. Two packages with the same are the same, whether
/// they came as a folder or in whichever zip.
pub fn fingerprint(files: &[(String, PathBuf)]) -> io::Result<(String, u64)> {
    let (mut hasher, mut size) = (Sha256::new(), 0);
    for (name, path) in files {
        let (length, sha256) = measure(path)?;
        hasher.update(format!("{length} {sha256} {name}\n"));
        size += length;
    }
    Ok((to_hex(&hasher.finalize()), size))
}

/// The same license file accepted by the catalog. Only show whole UTF-8 documents.
fn license(files: &[(String, PathBuf)]) -> Option<(String, String)> {
    use std::io::Read as _;
    let (name, path) = files.iter().find(|(name, _)| contents::is_license(name))?;
    const LIMIT: u64 = 1 << 20;
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > LIMIT || text.trim().is_empty() {
        return None;
    }
    Some((name.clone(), text))
}

impl crate::Staged {
    pub fn license_file(&self) -> Option<(String, String)> {
        license(&self.files)
    }
}

impl crate::Installed {
    pub fn license_file(&self) -> Option<(String, String)> {
        if !self.path.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        license(&list(&self.path).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_text_is_complete_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("LICENSE");
        let files = [("LICENSE".to_owned(), path.clone())];
        assert_eq!(license(&files), None);
        for bytes in [vec![0xff], b" \n".to_vec(), vec![b'x'; (1 << 20) + 1]] {
            fs::write(&path, bytes).unwrap();
            assert_eq!(license(&files), None);
        }
        let text = "使用许可\nUse these terms.\n";
        fs::write(&path, text).unwrap();
        assert_eq!(
            license(&files),
            Some(("LICENSE".to_owned(), text.to_owned()))
        );
    }

    #[test]
    fn names_are_ones_every_system_has() {
        for good in [
            "a.wgsl",
            "locales/zh-CN.toml",
            "预设/柔和.baepreset",
            "comet.png",
        ] {
            assert!(is_plain(good), "{good}");
        }
        let long = format!("{}.png", "x".repeat(140));
        for bad in [
            "../a.png",
            "/a.png",
            "a\\b.png",
            "C:a.png",
            "nul.png",
            "x/COM1.txt",
            "a?.png",
            "a .",
            "a./b.png",
            "a\u{7}.png",
            &long,
        ] {
            assert!(!is_plain(bad), "{bad}");
        }
    }

    #[test]
    fn a_package_has_nothing_that_runs_by_itself() {
        for good in [
            "bae-plugin.toml",
            "LICENSE",
            "docs/README.md",
            "panel/index.html",
            "panel/style.css",
            "a/B.PNG",
            "x.baepreset",
        ] {
            assert!(has_a_use(good), "{good}");
        }
        for bad in [
            "a.exe",
            "a.dll",
            "liba.dylib",
            "a.so",
            "a.aex",
            "run.sh",
            "a.bat",
            "a.jsxbin",
            "a.png.exe",
            "program",
            "a.hta",
        ] {
            assert!(!has_a_use(bad), "{bad}");
        }
    }

    /// A font is in a package whose manifest names it, and in no other.
    #[test]
    fn a_font_is_only_where_the_manifest_names_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let manifest = "schema_version = 1\n[plugin]\nid = \"com.example.f\"\nversion = \"1.0.0\"\napi = \"1.1\"\nname = \"F\"\n[[font]]\nid = \"f\"\nname = \"F\"\nfiles = [\"fonts/a.otf\"]\n";
        fs::write(root.join(manifest::MANIFEST_FILE), manifest).unwrap();
        fs::create_dir(root.join("fonts")).unwrap();
        for name in ["a.otf", "b.otf"] {
            fs::write(root.join("fonts").join(name), name).unwrap();
        }
        assert_eq!(list(root), Err(Problem::File("fonts/b.otf".into())));
        // (Where an author works on it, more is there than belongs into the package.)
        sweep(root, true).unwrap();
        let names: Vec<_> = list(root).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, [manifest::MANIFEST_FILE, "fonts/a.otf"]);
    }
}
