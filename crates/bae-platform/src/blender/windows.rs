//! Windows installations, including per-user and portable installs.
use super::{FILE, Path, PathBuf, Version};
use crate::registry::{keys_in, text_in};
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives,
    VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CLASSES_ROOT as CLASSES, HKEY_CURRENT_USER as USER, HKEY_LOCAL_MACHINE as MACHINE,
};

/// Use the actual file's version, never a possibly stale association name.
/// Do not execute every EXE found during the portable-install search.
pub(super) fn version(path: &Path) -> Option<Version> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path is terminated, the buffer has the size reported for
    // this file, and the query result is read before that buffer is dropped.
    unsafe {
        let len = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if len == 0 || len > 16 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; len as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, len, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut info = std::ptr::null_mut();
        let mut bytes = 0;
        if VerQueryValueW(
            data.as_ptr().cast(),
            [92u16, 0].as_ptr(),
            &mut info,
            &mut bytes,
        ) == 0
            || info.is_null()
            || (bytes as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fixed = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let major = (fixed.dwFileVersionMS >> 16) as u16;
        (major != 0).then_some((
            major,
            fixed.dwFileVersionMS as u16,
            (fixed.dwFileVersionLS >> 16) as u16,
        ))
    }
}

fn command_path(line: &str) -> Option<PathBuf> {
    let line = line.trim();
    let path = if let Some(quoted) = line.strip_prefix('"') {
        quoted.split_once('"')?.0
    } else {
        &line[..line.to_ascii_lowercase().find(".exe")? + 4]
    };
    Some(PathBuf::from(path))
}

fn association(out: &mut Vec<PathBuf>, class: &str) {
    if class.contains("..") || class.is_empty() {
        return;
    }
    let cmd = format!(r"{class}\shell\open\command");
    for line in [
        text_in(USER, &format!(r"Software\Classes\{cmd}"), ""),
        text_in(CLASSES, &cmd, ""),
    ]
    .into_iter()
    .flatten()
    {
        out.extend(command_path(&line));
    }
}

fn steam(out: &mut Vec<PathBuf>, root: &Path) {
    out.push(root.join(r"steamapps\common\Blender\blender.exe"));
    let Ok(data) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) else {
        return;
    };
    for line in data.lines() {
        let mut parts = line.split('"');
        let Some(key) = parts.nth(1) else { continue };
        if (key == "path" || key.parse::<usize>().is_ok())
            && let Some(path) = parts.nth(1)
        {
            let lib = PathBuf::from(path.replace(r"\\", r"\"));
            if lib.is_absolute() {
                out.push(lib.join(r"steamapps\common\Blender\blender.exe"));
            }
        }
    }
}

fn directories(dir: &Path) -> impl Iterator<Item = PathBuf> {
    use std::os::windows::fs::MetadataExt;
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|item| {
            let m = item.metadata().ok()?;
            // Never follow directory junctions into another disk or a share.
            (m.is_dir() && m.file_attributes() & 0x400 == 0).then(|| item.path())
        })
}

fn portable(out: &mut Vec<PathBuf>, dir: &Path, remaining: u8) {
    for sub in directories(dir) {
        if sub
            .file_name()
            .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains("blender"))
        {
            let candidate = sub.join(FILE);
            // A folder name alone is not evidence that a portable copy
            // contains a versioned Blender executable.
            if candidate.is_file() && version(&candidate).is_some() {
                out.push(candidate);
            }
        }
        if remaining > 1 {
            portable(out, &sub, remaining - 1);
        }
    }
}

pub(super) fn installations(out: &mut Vec<PathBuf>) {
    if let Some(id) = text_in(
        USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.blend\UserChoice",
        "ProgId",
    ) {
        association(out, &id);
    }
    let mut app_paths = Vec::new();
    let mut roots = Vec::new();
    for hive in [USER, MACHINE] {
        for prefix in [r"SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            let cv = format!(r"{prefix}\Microsoft\Windows\CurrentVersion");
            let list = format!(r"{cv}\Uninstall");
            for item in keys_in(hive, &list) {
                let key = format!(r"{list}\{item}");
                if (item.eq_ignore_ascii_case("Steam App 365670")
                    || item.to_ascii_lowercase().starts_with("blender")
                    || text_in(hive, &key, "DisplayName")
                        .is_some_and(|s| s.to_ascii_lowercase().contains("blender")))
                    && let Some(path) = text_in(hive, &key, "InstallLocation")
                {
                    out.push(Path::new(path.trim_matches('"')).join(FILE));
                }
            }
            for exe in [FILE, "blender-launcher.exe"] {
                if let Some(path) = text_in(hive, &format!(r"{cv}\App Paths\{exe}"), "") {
                    app_paths.extend(command_path(&path));
                }
            }
            for name in ["SteamPath", "InstallPath"] {
                roots.extend(
                    text_in(hive, &format!(r"{prefix}\Valve\Steam"), name).map(PathBuf::from),
                );
            }
        }
    }
    let programs: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    roots.extend(programs.iter().map(|p| p.join("Steam")));
    for root in roots {
        steam(out, &root);
    }
    for id in [
        text_in(USER, r"Software\Classes\.blend", ""),
        text_in(CLASSES, ".blend", ""),
        Some("Applications\\blender-launcher.exe".into()),
        Some("Applications\\blender.exe".into()),
        Some(".blend".into()),
    ]
    .into_iter()
    .flatten()
    {
        association(out, &id);
    }
    out.extend(app_paths);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    for root in programs
        .into_iter()
        .chain(local.iter().map(|dir| dir.join("Programs")))
    {
        for dir in directories(&root).filter(|p| {
            p.file_name().is_some_and(|s| {
                s.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("blender")
            })
        }) {
            out.push(dir.join(FILE));
            out.extend(directories(&dir).map(|p| p.join(FILE)));
        }
    }
    if let Some(home) = local {
        out.push(home.join(r"Microsoft\WindowsApps\blender.exe"));
    }
    // SAFETY: the bitmask has one bit per drive and each drive name is
    // NUL-terminated. Only read fixed local disks, never mapped shares.
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u8 {
        if mask & (1u32 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", char::from(b'A' + i));
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // SAFETY: the root is a terminated local drive name.
        if unsafe { GetDriveTypeW(wide.as_ptr()) } == 3 {
            portable(out, Path::new(&root), 2);
        }
    }
}
