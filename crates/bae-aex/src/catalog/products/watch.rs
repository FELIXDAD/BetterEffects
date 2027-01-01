//! A focus probe must never list directories, parse a plist or load code.
//! Remember the bundle's relevant entries at discovery, including the parent
//! directories so additions and renames also invalidate the snapshot.

use super::{Path, PathBuf, stamp};
use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) struct Watch {
    pub(super) at: (u64, u64),
    members: Vec<PathBuf>,
}

impl Watch {
    pub(super) fn read(path: &Path) -> Self {
        let mut members = Vec::new();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("plugin") || e.eq_ignore_ascii_case("bundle"))
        {
            members.push(path.join("Contents/Info.plist"));
            for dir in ["Contents/MacOS", "Contents/Resources"] {
                let folder = path.join(dir);
                for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let file = entry.path();
                    if dir == "Contents/MacOS" || file.extension().is_some_and(|e| e == "rsrc") {
                        members.push(file);
                    }
                }
                members.push(folder);
            }
            members.sort_unstable();
        }
        let at = fingerprint(path, &members);
        Self { at, members }
    }

    pub(super) fn changed(&self, path: &Path) -> bool {
        fingerprint(path, &self.members) != self.at
    }
}

fn fingerprint(path: &Path, members: &[PathBuf]) -> (u64, u64) {
    let root = stamp(path);
    if members.is_empty() || root == (0, 0) {
        return root;
    }
    let mut bytes = root.0;
    let mut times = DefaultHasher::new();
    root.1.hash(&mut times);
    for member in members {
        let (size, modified) = stamp(member);
        bytes = bytes.saturating_add(size);
        modified.hash(&mut times);
    }
    (bytes, times.finish())
}
