//! Decoder component installation is opt-in. Verify the entire archive before
//! parsing it, stage only the four shared libraries and legal notice,
//! then publish the directory in one rename.
use super::download::{self, Progress};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    time::Duration,
};

// BtbN's retained 2026-11-30 x64 shared LGPL release, FFmpeg 8.1.3.
// Pin the asset itself, never the rotating "latest" build.
// (Not over GitHub's API: that answers an address 60 times an hour, and going on after a
// broken line is a request.)
#[cfg(windows)]
const URL: &str = concat!(
    "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/",
    "autobuild-2026-11-30-12-45/ffmpeg-n8.1.3-1018-g945159fc5b-win64-lgpl-shared-8.1.zip",
);
#[cfg(windows)]
pub const ARCHIVE: &str = concat!(
    "https://rimlight.studio/bae/decoders/",
    "ffmpeg-n8.1.3-1018-g945159fc5b-win64-lgpl-shared-8.1.zip",
);
#[cfg(windows)]
const LENGTH: u64 = 81_589_449;
#[cfg(windows)]
const DIGEST: &str = "ee25bbe9f737686b2184ff119cada3f3db3371e73d9a5839c63feaee84537d4e";
#[cfg(windows)]
const FILES: &[&str] = &[
    "bin/avcodec-62.dll",
    "bin/avutil-60.dll",
    "bin/avformat-62.dll",
    "bin/swresample-6.dll",
    "LICENSE.txt",
];

#[cfg(target_os = "linux")]
const URL: &str = concat!(
    "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/",
    "autobuild-2026-11-30-12-45/ffmpeg-n8.1.3-1018-g945159fc5b-linux64-lgpl-shared-8.1.tar.xz",
);
#[cfg(target_os = "linux")]
pub const ARCHIVE: &str = concat!(
    "https://rimlight.studio/bae/decoders/",
    "ffmpeg-n8.1.3-1018-g945159fc5b-linux64-lgpl-shared-8.1.tar.xz",
);
#[cfg(target_os = "linux")]
const LENGTH: u64 = 48_784_172;
#[cfg(target_os = "linux")]
const DIGEST: &str = "179ac9ed630bb93420b17fd21a4c790cf32e10e6a171ea40decff096d103f727";

fn verify(path: &Path) -> io::Result<()> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    if file.metadata()?.len() != LENGTH {
        return Err(io::Error::other("Incomplete decoder download"));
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
    if digest != DIGEST {
        return Err(io::Error::other("Decoder archive integrity check failed"));
    }
    Ok(())
}

#[cfg(windows)]
fn unpack(path: &Path, output: &Path) -> io::Result<()> {
    use std::io::Write;
    // The complete archive passed verify in download::fetch, before any parsing.
    let archive = bae_model::project::open_zip(fs::File::open(path)?);
    let mut archive = archive.map_err(io::Error::other)?;
    fs::create_dir_all(output.join("bin"))?;
    for &name in FILES {
        let entry = archive
            .file_names()
            .filter_map(Result::ok)
            .find(|s| s.split_once('/').is_some_and(|(_, tail)| tail == name))
            .map(|s| s.into_owned())
            .ok_or_else(|| io::Error::other("Missing decoder file"))?;
        let mut item = archive.by_name(&entry).map_err(io::Error::other)?;
        let mut out = fs::File::create_new(output.join(name))?;
        io::copy(&mut item, &mut out)?;
        out.flush()?;
    }
    Ok(())
}

/// The system's `tar` reads the `.tar.xz`. (`lib…so.62` is a link to the file
/// with the whole version in its name: both come along.)
#[cfg(target_os = "linux")]
fn unpack(path: &Path, output: &Path) -> io::Result<()> {
    verify(path)?;
    fs::create_dir_all(output)?;
    let status = std::process::Command::new("tar")
        .arg("-xJf")
        .arg(path)
        .arg("-C")
        .arg(output)
        .args(["--strip-components=1", "--no-same-owner", "--wildcards"])
        .args(["*/lib/libavutil.so.60*", "*/lib/libswresample.so.6*"])
        .args(["*/lib/libavcodec.so.62*", "*/lib/libavformat.so.62*"])
        .arg("*/LICENSE.txt")
        .status()?;
    match status.success() {
        true => Ok(()),
        false => Err(io::Error::other("Cannot unpack the decoder archive")),
    }
}

/// The size of the download.
pub const DOWNLOAD: u64 = LENGTH;

/// How long the line may bring nothing at all before a try ends. (There is no limit for
/// the whole: at 100 KB/s, common from China to GitHub, it takes a quarter of an hour.)
const QUIET: Duration = Duration::from_secs(30);

/// Download on a worker thread, after the user asked for it. What came of it before, on a
/// line that broke or until a cancel, is not fetched again.
pub fn install(progress: &Progress) -> io::Result<()> {
    install_with(progress, None)
}

/// Use the same signed-off archive, brought over from another machine.
#[cfg(target_os = "linux")]
pub fn install_from(progress: &Progress, file: &Path) -> io::Result<()> {
    install_with(progress, Some(file))
}

fn install_with(progress: &Progress, offline: Option<&Path>) -> io::Result<()> {
    if super::installed() {
        return Ok(());
    }
    let output =
        super::directory().ok_or_else(|| io::Error::other("Missing component directory"))?;
    let parent = output.parent().unwrap();
    fs::create_dir_all(parent)?;
    #[cfg(windows)]
    let archive = parent.join(format!("ffmpeg-{}.zip.part", &DIGEST[..12]));
    #[cfg(target_os = "linux")]
    let archive = parent.join(format!("ffmpeg-{}.tar.xz.part", &DIGEST[..12]));
    // One download at a time writes that file: another import's, or another BAE's, waits.
    let one = fs::File::create(parent.join("download.lock"))?;
    while let Err(error) = one.try_lock() {
        match error {
            fs::TryLockError::Error(error) => return Err(error),
            fs::TryLockError::WouldBlock => progress.follow(&archive)?,
        }
    }
    if super::installed() {
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = offline;
    #[cfg(target_os = "linux")]
    if let Some(file) = offline {
        // Never unpack a user path after verification, or remove the user's copy.
        let temp = tempfile::tempdir_in(parent)?;
        let local = temp.path().join("decoder.tar.xz");
        if fs::metadata(file)?.len() != LENGTH {
            return Err(io::Error::other("Incomplete decoder download"));
        }
        fs::copy(file, &local)?;
        verify(&local)?;
        return publish(parent, &output, &local);
    }
    let curl = bae_platform::curl::program();
    let source = download::Source {
        url: URL,
        backup: Some(ARCHIVE),
        verify,
        protocol: "https",
        length: LENGTH,
    };
    download::fetch(&curl, &source, &archive, QUIET, progress)?;
    publish(parent, &output, &archive)
}

fn publish(parent: &Path, output: &Path, archive: &Path) -> io::Result<()> {
    let tmp = tempfile::tempdir_in(parent)?;
    let staged = tmp.path().join("ffmpeg");
    let unpacked = unpack(archive, &staged);
    // Used, or not what it should be: the next time begins anew.
    fs::remove_file(archive)?;
    unpacked?;
    if output.is_dir() && output.read_dir()?.next().is_none() {
        fs::remove_dir(output)?
    }
    fs::rename(staged, output)?;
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
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "downloads the pinned archive in an isolated BAE_HOME"]
    fn the_component_is_downloaded_and_loads() {
        assert!(std::env::var_os("BAE_HOME").is_some());
        assert_eq!(URL.rsplit('/').next(), ARCHIVE.rsplit('/').next());
        install(&Progress::default()).unwrap();
        assert!(super::super::installed());
    }

    #[test]
    fn truncated_component_never_installs() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("invalid.zip");
        fs::write(&file, b"PK").unwrap();
        let output = temp.path().join("ffmpeg");
        assert!(verify(&file).and_then(|_| unpack(&file, &output)).is_err());
        assert!(!output.exists());
    }
}
