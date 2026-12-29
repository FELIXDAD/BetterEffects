//! Windows component installation is opt-in. Verify the entire archive before
//! parsing it, stage only the four shared libraries and legal notice,
//! then publish the directory in one rename.
use super::download::{self, Progress};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

// BtbN's retained 2026-11-30 Windows x64 shared LGPL release, FFmpeg 8.1.3.
// Pin the asset itself, never the rotating "latest" build.
// (Not over GitHub's API: that answers an address 60 times an hour, and going on after a
// broken line is a request.)
const URL: &str = concat!(
    "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/",
    "autobuild-2026-11-30-12-45/ffmpeg-n8.1.3-1018-g945159fc5b-win64-lgpl-shared-8.1.zip",
);
const PACKAGE: Package = Package {
    url: URL,
    length: 81_589_449,
    digest: "ee25bbe9f737686b2184ff119cada3f3db3371e73d9a5839c63feaee84537d4e",
};
const FILES: &[&str] = &[
    "bin/avcodec-62.dll",
    "bin/avutil-60.dll",
    "bin/avformat-62.dll",
    "bin/swresample-6.dll",
    "LICENSE.txt",
];

/// An archive to download whole, and what it has to be.
pub struct Package {
    pub url: &'static str,
    pub length: u64,
    /// SHA-256.
    pub digest: &'static str,
}

fn verify(package: &Package, path: &Path) -> io::Result<()> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    if file.metadata()?.len() != package.length {
        return Err(io::Error::other("Incomplete download"));
    }
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let mut digest = String::with_capacity(64);
    for b in hasher.finalize() {
        use std::fmt::Write as _;
        write!(digest, "{b:02x}").unwrap();
    }
    if digest != package.digest {
        return Err(io::Error::other(
            "The download is not the file it should be",
        ));
    }
    Ok(())
}

/// Takes `files` out of the archive at `path`, once it is known to be `package`: the name in
/// it, with or without a folder around everything, and the one below `output`.
fn unpack(package: &Package, path: &Path, files: &[(&str, &str)], output: &Path) -> io::Result<()> {
    verify(package, path)?;
    let archive = bae_model::project::open_zip(fs::File::open(path)?);
    let mut archive = archive.map_err(io::Error::other)?;
    for &(name, to) in files {
        let is_it = |s: &str| s == name || s.split_once('/').is_some_and(|(_, tail)| tail == name);
        let entry = archive
            .file_names()
            .filter_map(Result::ok)
            .find(|s| is_it(s))
            .map(|s| s.into_owned())
            .ok_or_else(|| io::Error::other(format!("{name} is not in the download")))?;
        let mut item = archive.by_name(&entry).map_err(io::Error::other)?;
        let to = output.join(to);
        fs::create_dir_all(to.parent().unwrap_or(output))?;
        let mut out = fs::File::create_new(to)?;
        io::copy(&mut item, &mut out)?;
        out.flush()?;
    }
    Ok(())
}

/// The size of the download.
pub const DOWNLOAD: u64 = PACKAGE.length;

/// How long the line may bring nothing at all before a try ends. (There is no limit for
/// the whole: at 100 KB/s, common from China to GitHub, it takes a quarter of an hour.)
const QUIET: Duration = Duration::from_secs(30);

/// Downloads `package` and puts `files` of it into the folder `output`, which is there complete
/// or not at all. On a worker thread, after the user asked for it. What came of it before, on
/// a line that broke or until a cancel, is not fetched again. `there`: nothing is to be done
/// (any more: another BAE did it). `check` has the last word on the unpacked folder.
pub fn fetch_into(
    package: &Package,
    files: &[(&str, &str)],
    output: &Path,
    there: impl Fn() -> bool,
    check: impl FnOnce(&Path) -> io::Result<()>,
    progress: &Progress,
) -> io::Result<()> {
    if there() {
        return Ok(());
    }
    let (Some(parent), Some(name)) = (output.parent(), output.file_name()) else {
        return Err(io::Error::other("Missing component directory"));
    };
    fs::create_dir_all(parent)?;
    let part = format!("{}-{}.zip.part", name.display(), &package.digest[..12]);
    let archive = parent.join(part);
    // One download at a time writes that file: another import's, or another BAE's, waits.
    let one = fs::File::create(parent.join("download.lock"))?;
    while let Err(error) = one.try_lock() {
        match error {
            fs::TryLockError::Error(error) => return Err(error),
            fs::TryLockError::WouldBlock => progress.follow(&archive)?,
        }
    }
    if there() {
        return Ok(());
    }
    let curl = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| io::Error::other("Missing system directory"))?
        .join("System32/curl.exe");
    let source = download::Source {
        url: package.url,
        protocol: "https",
        length: package.length,
    };
    download::fetch(&curl, &source, &archive, QUIET, progress)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let staged = tmp.path().join(name);
    let unpacked = unpack(package, &archive, files, &staged).and_then(|()| check(&staged));
    // Used, or not what it should be: the next time begins anew.
    fs::remove_file(&archive)?;
    unpacked?;
    if output.is_dir() && output.read_dir()?.next().is_none() {
        fs::remove_dir(output)?
    }
    fs::rename(staged, output)
}

/// The decoder: see [`fetch_into`].
pub fn install(progress: &Progress) -> io::Result<()> {
    let output =
        super::directory().ok_or_else(|| io::Error::other("Missing component directory"))?;
    let files: Vec<_> = FILES.iter().map(|name| (*name, *name)).collect();
    fetch_into(
        &PACKAGE,
        &files,
        &output,
        super::installed,
        |_| Ok(()),
        progress,
    )?;
    if !super::installed() {
        return Err(io::Error::other(
            "Cannot load the installed decoder libraries",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_component_never_installs() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("invalid.zip");
        fs::write(&file, b"PK").unwrap();
        let output = temp.path().join("ffmpeg");
        assert!(unpack(&PACKAGE, &file, &[("LICENSE.txt", "LICENSE.txt")], &output).is_err());
        assert!(!output.exists());
    }
}
