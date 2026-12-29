//! What is in a folder, with what each of it is: told for the whole folder at once, where the
//! system can. Asked one by one, the thousand files among a user's plug-ins cost more than all
//! the rest of looking for these.

use std::path::{Path, PathBuf};

/// A file or a folder in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// A file of Finder's that stands for another file or a folder ([`crate::alias`]).
    Alias,
    /// A link, or something that is neither a file nor a folder.
    Other,
}

impl Entry {
    /// Whether it is a folder, or a link to one.
    pub fn is_dir(&self) -> bool {
        match self.kind {
            Kind::Folder => true,
            Kind::File | Kind::Alias => false,
            Kind::Other => self.path.is_dir(),
        }
    }
}

/// What is in the folder `dir`, in no order.
pub fn of(dir: &Path) -> std::io::Result<Vec<Entry>> {
    #[cfg(target_os = "macos")]
    if let Ok(entries) = at_once(dir) {
        return Ok(entries);
    }
    one_by_one(dir)
}

fn one_by_one(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let entry = |entry: std::fs::DirEntry| {
        let (path, kind) = (entry.path(), entry.file_type().ok());
        let kind = match kind {
            Some(kind) if kind.is_dir() => Kind::Folder,
            Some(kind) if kind.is_file() && crate::alias::is_one(&path) => Kind::Alias,
            Some(kind) if kind.is_file() => Kind::File,
            _ => Kind::Other,
        };
        Entry { path, kind }
    };
    Ok(std::fs::read_dir(dir)?.flatten().map(entry).collect())
}

/// By `getattrlistbulk`, which not every disk has.
#[cfg(target_os = "macos")]
fn at_once(dir: &Path) -> std::io::Result<Vec<Entry>> {
    use std::os::fd::AsRawFd;

    let folder = std::fs::File::open(dir)?;
    let wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_FNDRINFO,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut found = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        // SAFETY: an open folder, a list that is only read, and the buffer with its length.
        let count = unsafe {
            libc::getattrlistbulk(
                folder.as_raw_fd(),
                (&raw const wanted).cast_mut().cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            )
        };
        if count < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if count == 0 {
            break;
        }
        let mut rest = &buffer[..];
        for _ in 0..count {
            let read = word(rest, 0).and_then(|length| rest.split_at_checked(length as usize));
            let (this, others) = read.ok_or(std::io::ErrorKind::InvalidData)?;
            rest = others;
            found.push(entry(dir, this).ok_or(std::io::ErrorKind::InvalidData)?);
        }
    }
    if !keeps_finders_part(&folder) {
        let beside = |path: &Path| {
            path.file_name()
                .is_some_and(|n| n.as_encoded_bytes().starts_with(b"._"))
        };
        for file in found
            .iter_mut()
            .filter(|e| e.kind == Kind::File && !beside(&e.path))
        {
            if crate::alias::is_one(&file.path) {
                file.kind = Kind::Alias;
            }
        }
    }
    Ok(found)
}

/// Whether the disk itself has what Finder keeps about files. On others it is in a file
/// beside each (`._name`), which is not told with the folder (tried: exFAT, FAT), or it
/// depends on the server.
#[cfg(target_os = "macos")]
fn keeps_finders_part(folder: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let mut disk = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: an open folder, and room for what is said about its disk; read where it was.
    let disk = unsafe {
        if libc::fstatfs(folder.as_raw_fd(), disk.as_mut_ptr()) != 0 {
            return false;
        }
        disk.assume_init()
    };
    let is = |name: &std::ffi::CStr| {
        let name = name.to_bytes_with_nul();
        (disk.f_fstypename.iter().map(|c| *c as u8))
            .take(name.len())
            .eq(name.iter().copied())
    };
    is(c"apfs") || is(c"hfs")
}

/// One of what `getattrlistbulk` wrote: its length, five words that say which of the wanted
/// there are (the first of them for these), then those, in the order of their bits.
#[cfg(target_os = "macos")]
fn entry(dir: &Path, bytes: &[u8]) -> Option<Entry> {
    use std::os::unix::ffi::OsStrExt;
    /// `VREG` and `VDIR` of `sys/vnode.h`.
    const FILE: u32 = 1;
    const FOLDER: u32 = 2;

    let there = word(bytes, 4)?;
    let mut at = 24;
    let mut next = |attribute: u32, length: usize| {
        let here = (there & attribute != 0).then_some(at)?;
        at += length;
        Some(here)
    };
    let name = next(libc::ATTR_CMN_NAME, 8)?;
    let kind = next(libc::ATTR_CMN_OBJTYPE, 4).and_then(|at| word(bytes, at));
    // (Most files have none.)
    let finder = next(libc::ATTR_CMN_FNDRINFO, 32).and_then(|at| bytes.get(at..)?.first_chunk());
    // Where it is, from here, and how long, with the NUL behind it.
    let from = name + word(bytes, name)? as usize;
    let to = from + (word(bytes, name + 4)? as usize).checked_sub(1)?;
    let name = std::ffi::OsStr::from_bytes(bytes.get(from..to)?);
    let kind = match kind {
        Some(FOLDER) => Kind::Folder,
        Some(FILE) if finder.is_some_and(crate::alias::says_so) => Kind::Alias,
        Some(FILE) => Kind::File,
        _ => Kind::Other,
    };
    let path = dir.join(name);
    Some(Entry { path, kind })
}

/// The four bytes at `at`, as the system wrote them.
#[cfg(target_os = "macos")]
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_ne_bytes(*four))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut entries: Vec<Entry>) -> Vec<Entry> {
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries
    }

    /// More than the system tells in one go, names of every length, and one by one the same.
    #[test]
    fn a_folder_is_told_at_once_as_it_is_one_by_one() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let name = |i: usize| root.join(format!("{i:04} {}x", "长 name ".repeat(i % 20)));
        for i in 0..1500 {
            match i % 50 {
                0 => std::fs::create_dir(name(i)).unwrap(),
                _ => std::fs::write(name(i), "").unwrap(),
            }
        }
        #[cfg(unix)]
        for (link, to) in [
            ("to a folder", name(0)),
            ("to a file", name(1)),
            ("to nothing", name(9999)),
        ] {
            std::os::unix::fs::symlink(to, root.join(link)).unwrap();
        }
        #[cfg(target_os = "macos")]
        crate::alias::make(&[
            (root.join("0 first 替身"), root.clone()),
            (root.join("zz last"), name(7)),
        ]);
        let all = sorted(of(&root).unwrap());
        assert_eq!(all, sorted(one_by_one(&root).unwrap()));
        #[cfg(target_os = "macos")]
        assert_eq!(all, sorted(at_once(&root).unwrap()));
        let count = |kind| all.iter().filter(|e| e.kind == kind).count();
        assert_eq!((count(Kind::Folder), count(Kind::File)), (30, 1470));
        let aliases = if cfg!(target_os = "macos") { 2 } else { 0 };
        let links = if cfg!(unix) { 3 } else { 0 };
        assert_eq!((count(Kind::Alias), count(Kind::Other)), (aliases, links));
        let folders = all.iter().filter(|e| e.is_dir()).count();
        assert_eq!(folders, 30 + usize::from(cfg!(unix)));
        let kind = |path: PathBuf| of(&path).unwrap_err().kind();
        assert_eq!(kind(root.join("none")), std::io::ErrorKind::NotFound);
        assert_eq!(kind(name(1)), std::io::ErrorKind::NotADirectory);
    }
}
