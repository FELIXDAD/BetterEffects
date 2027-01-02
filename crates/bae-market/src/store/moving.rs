//! Windows may let a loaded file move but not its enclosing folder. The store lock
//! covers the journal, the move, and recovery before the next scan or write.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use bae_i18n::tr;
use bae_platform::settings::write_atomic;
use serde::{Deserialize, Serialize};

pub(crate) const JOURNAL: &str = ".moving.json";

#[derive(Serialize, Deserialize)]
struct Move {
    from: PathBuf,
    to: PathBuf,
    files: Vec<PathBuf>,
}

pub(super) fn move_folder(root: &Path, from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => {
            by_file(root, from, to, &mut |a, b| fs::rename(a, b))
        }
        result => result,
    }
}

type Rename<'a> = dyn FnMut(&Path, &Path) -> io::Result<()> + 'a;

fn by_file(root: &Path, from: &Path, to: &Path, rename: &mut Rename<'_>) -> io::Result<()> {
    let relative = |p: &Path| {
        p.strip_prefix(root)
            .map(Path::to_owned)
            .map_err(io::Error::other)
    };
    let mut plan = Move {
        from: relative(from)?,
        to: relative(to)?,
        files: Vec::new(),
    };
    let mut folders = vec![from.to_owned()];
    let mut next = 0;
    while let Some(folder) = folders.get(next).cloned() {
        next += 1;
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                plan.files.push(
                    entry
                        .path()
                        .strip_prefix(from)
                        .map_err(io::Error::other)?
                        .to_owned(),
                );
            } else {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    // Never mix a new move with an existing destination or unfinished move.
    let journal = root.join(JOURNAL);
    if journal.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::create_dir(to)?;
    let mut forward = || -> io::Result<()> {
        write_atomic(&journal, &serde_json::to_vec(&plan)?)?;
        for file in &plan.files {
            transfer(&from.join(file), &to.join(file), rename)?;
        }
        // A plug-in can have written another file since the walk. Never remove it.
        for folder in folders.iter().rev() {
            fs::remove_dir(folder)?;
        }
        fs::remove_file(&journal)
    };
    if let Err(error) = forward() {
        plan.restore(root, rename)?;
        return Err(error);
    }
    Ok(())
}

fn transfer(src: &Path, dst: &Path, rename: &mut Rename<'_>) -> io::Result<()> {
    if dst.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    rename(src, dst)
}

// A journal on disk must not direct a move outside this store, even through a link.
fn checked(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        path.push(name);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => return Err(io::ErrorKind::InvalidData.into()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    if path == root {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(path)
}

impl Move {
    fn restore(&self, root: &Path, rename: &mut Rename<'_>) -> io::Result<()> {
        let from = checked(root, &self.from)?;
        let to = checked(root, &self.to)?;
        let mut left = Vec::new();
        for file in self.files.iter().rev() {
            let src = checked(&to, file)?;
            let dst = checked(&from, file)?;
            if src.try_exists()?
                && let Err(error) = transfer(&src, &dst, rename)
            {
                left.push(format!("{} ({error})", src.display()));
            }
            for dir in src.ancestors().skip(1).take_while(|dir| *dir != to) {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        let _ = fs::remove_dir(&to);
        if !left.is_empty() {
            let message = tr("Could not put these files back. They are still here: {files}");
            return Err(io::Error::other(
                message.replace("{files}", &left.join(", ")),
            ));
        }
        let journal = root.join(JOURNAL);
        if journal.try_exists()? {
            fs::remove_file(journal)?;
        }
        Ok(())
    }
}

/// Either end can be a temporary folder. The other end names the plug-in.
pub(super) fn interrupted(root: &Path) -> Option<(String, PathBuf)> {
    let plan: Move = serde_json::from_slice(&fs::read(root.join(JOURNAL)).ok()?).ok()?;
    let id = [&plan.from, &plan.to].into_iter().find_map(|path| {
        let id = path.iter().next()?.to_str()?;
        bae_plugin::id::check_plugin_id(id)
            .ok()
            .map(|()| id.to_owned())
    })?;
    Some((id, checked(root, &plan.to).ok()?))
}

pub(super) fn recover(root: &Path) -> io::Result<()> {
    let journal = root.join(JOURNAL);
    if journal.try_exists()? {
        let plan = fs::read(&journal)
            .and_then(|bytes| serde_json::from_slice::<Move>(&bytes).map_err(Into::into));
        match plan {
            Ok(plan) => plan.restore(root, &mut |a, b| fs::rename(a, b))?,
            Err(error) => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let saved = root.join(format!(".moving-bad-{stamp}.json"));
                fs::rename(journal, &saved)?;
                tracing::warn!(
                    "unreadable move journal saved as {}: {error}",
                    saved.display()
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use bae_platform::AppDirs;

    #[test]
    fn a_broken_journal_is_preserved_and_does_not_block_the_next_write() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(temp.path());
        let root = &dirs.user_plugins;
        fs::create_dir_all(root).unwrap();
        fs::write(root.join(JOURNAL), b"{unfinished").unwrap();
        let store = Store::new(&dirs);
        store.enable("com.example.other", false).unwrap();
        store.enable("com.example.other", true).unwrap();
        assert!(!root.join(JOURNAL).exists());
        let saved = fs::read_dir(root)
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().starts_with(".moving-bad-"))
            .unwrap();
        assert_eq!(fs::read(saved.path()).unwrap(), b"{unfinished");
    }

    #[test]
    fn failed_move_and_failed_return_keep_every_file_until_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under_root(temp.path());
        let root = &dirs.user_plugins;
        let (from, to) = (root.join("com.example.paint"), root.join(".old-12"));
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("a"), b"one").unwrap();
        fs::write(from.join("sub/b"), b"two").unwrap();
        let mut calls = 0;
        let error = by_file(root, &from, &to, &mut |a, b| {
            calls += 1;
            if calls == 1 {
                fs::rename(a, b)
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        })
        .unwrap_err();
        assert_eq!(calls, 3);
        assert!(
            error
                .to_string()
                .contains(&to.join("a").display().to_string())
        );
        assert_eq!(fs::read(to.join("a")).unwrap(), b"one");
        assert_eq!(fs::read(from.join("sub/b")).unwrap(), b"two");
        // Even a new file under the old name cannot be overwritten by recovery.
        fs::write(from.join("a"), b"new").unwrap();
        assert!(Store::new(&dirs).recover().is_err());
        assert_eq!(fs::read(from.join("a")).unwrap(), b"new");
        fs::rename(from.join("a"), from.join("new")).unwrap();
        Store::new(&dirs).recover().unwrap();
        assert_eq!(fs::read(from.join("a")).unwrap(), b"one");
        assert_eq!(fs::read(from.join("sub/b")).unwrap(), b"two");
        assert!(!root.join(JOURNAL).exists());
        assert!(!to.exists());
    }

    #[test]
    fn a_late_file_survives_the_cleanup_on_either_side() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let (from, to) = (root.join("old"), root.join("new"));
        fs::create_dir(&from).unwrap();
        fs::write(from.join("file"), b"original").unwrap();
        let result = by_file(root, &from, &to, &mut |a, b| {
            fs::rename(a, b)?;
            fs::write(a.with_file_name("late"), b"more")
        });
        assert!(result.is_err());
        assert_eq!(fs::read(from.join("file")).unwrap(), b"original");
        for folder in [from, to] {
            assert_eq!(fs::read(folder.join("late")).unwrap(), b"more");
        }
    }
}
