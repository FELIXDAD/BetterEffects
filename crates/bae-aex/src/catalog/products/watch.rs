//! A focus probe must never list directories, parse a plist or load code.
//! Remember the bundle's relevant entries at discovery, including the parent
//! directories so additions and renames also invalidate the snapshot.

use super::{Path, PathBuf, stamp};
use bae_aex_host::binary::Probe;

pub(super) struct Watch {
    pub(super) root: (u64, u64),
    pub(super) at: (u64, u64),
    members: Vec<PathBuf>,
}

impl Watch {
    #[cfg(test)]
    pub(super) fn read(path: &Path) -> Self {
        Self::observe(&Probe::new(path))
    }

    pub(super) fn observe(probe: &Probe<'_>) -> Self {
        let path = probe.path();
        let mut members = Vec::new();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("plugin") || e.eq_ignore_ascii_case("bundle"))
        {
            members.push(path.join("Contents/Info.plist"));
            let code = path.join("Contents/MacOS");
            for entry in std::fs::read_dir(&code).into_iter().flatten().flatten() {
                members.push(entry.path());
            }
            members.push(code);
            members.push(path.join("Contents/Resources"));
            members.extend(probe.resources().iter().flatten().cloned());
            members.sort_unstable();
        }
        let root = stamp(path);
        let at = fingerprint(root, &members);
        Self { root, at, members }
    }

    pub(super) fn changed(&self, path: &Path) -> bool {
        fingerprint(stamp(path), &self.members) != self.at
    }
}

fn fingerprint(root: (u64, u64), members: &[PathBuf]) -> (u64, u64) {
    if members.is_empty() || root == (0, 0) {
        return root;
    }
    // Fixed FNV-1a on little-endian pairs. The high bit distinguishes this
    // persistent stamp from a legacy directory length, even for empty bundles.
    let mut mark = 0xcbf29ce484222325_u64;
    let mut bytes = 0_u64;
    for (size, modified) in std::iter::once(root).chain(members.iter().map(|p| stamp(p))) {
        bytes = bytes.saturating_add(size);
        for byte in size.to_le_bytes().into_iter().chain(modified.to_le_bytes()) {
            mark = (mark ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    (bytes | (1 << 63), mark)
}
