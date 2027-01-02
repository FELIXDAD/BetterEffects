//! Locate a Blender application without running file-association command lines.
//! Discovery and version reads are performed on the importing worker thread.
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod windows;

pub type Version = (u16, u16, u16);

const FILE: &str = if cfg!(windows) {
    "blender.exe"
} else {
    "blender"
};

/// A bundle or a launcher chosen by the user resolves to its sibling binary.
pub fn executable(path: &Path) -> Option<PathBuf> {
    let mut path = path.to_owned();
    if cfg!(target_os = "macos")
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    {
        path.push("Contents/MacOS/Blender");
    }
    if cfg!(windows)
        && path
            .file_name()?
            .eq_ignore_ascii_case("blender-launcher.exe")
    {
        path.set_file_name(FILE);
    }
    (path.is_absolute() && path.file_name()?.eq_ignore_ascii_case(FILE) && path.is_file())
        .then_some(path)
}

#[cfg(not(windows))]
fn version(path: &Path) -> Option<Version> {
    let result = std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&result.stdout);
    let release = text.lines().find_map(|s| s.strip_prefix("Blender "))?;
    let mut parts = release.split_whitespace().next()?.split('.');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or_default(),
    ))
}

#[cfg(windows)]
use windows::version;

#[cfg(target_os = "macos")]
fn applications(out: &mut Vec<PathBuf>) {
    let home = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Applications"));
    for dir in [Some(PathBuf::from("/Applications")), home]
        .into_iter()
        .flatten()
    {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("blender") && name.ends_with(".app") {
                out.push(entry.path());
            }
        }
    }
    if let Ok(result) = std::process::Command::new("/usr/bin/mdfind")
        .arg("kMDItemCFBundleIdentifier == 'org.blenderfoundation.blender'")
        .output()
    {
        out.extend(
            String::from_utf8_lossy(&result.stdout)
                .lines()
                .map(PathBuf::from),
        );
    }
}

fn temporary(path: &Path) -> bool {
    path.iter().any(|name| {
        ["temp", "tmp", "aitemp"]
            .iter()
            .any(|s| name.eq_ignore_ascii_case(s))
    })
}

pub fn compatible(path: &Path, minimum: Version) -> bool {
    version(path).is_none_or(|v| v >= minimum)
}

/// Prefer a compatible explicit choice, then the newest installed release.
/// Ties retain discovery order. Temporary copies are a last resort.
pub fn find(manual: Option<&Path>, minimum: Version) -> Option<PathBuf> {
    if let Some(exe) = manual.and_then(executable)
        && !temporary(&exe)
        && compatible(&exe, minimum)
    {
        return Some(exe);
    }
    let mut found = Vec::new();
    #[cfg(windows)]
    windows::installations(&mut found);
    #[cfg(target_os = "macos")]
    applications(&mut found);
    if let Some(paths) = std::env::var_os("PATH") {
        found.extend(
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(FILE)),
        );
    }
    let mut seen = std::collections::HashSet::new();
    let mut choices = Vec::new();
    for path in manual.into_iter().map(Path::to_owned).chain(found) {
        let Some(exe) = executable(&path) else {
            continue;
        };
        let mut key = exe.to_string_lossy().into_owned();
        if cfg!(windows) {
            key.make_ascii_lowercase();
        }
        if !seen.insert(key) {
            continue;
        }
        let release = version(&exe);
        if release.is_some_and(|v| v < minimum) {
            tracing::info!("Blender {release:?} predates the file ({minimum:?})");
            continue;
        }
        let explicit = manual == Some(path.as_path());
        choices.push(((!temporary(&exe), explicit, release), exe));
    }
    choices.sort_by(|a, b| b.0.cmp(&a.0));
    choices.into_iter().next().map(|(_, p)| p)
}
