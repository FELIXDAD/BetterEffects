//! Opt-in component installation. Verify the archive before parsing it,
//! stage only the four shared libraries and notices, then publish the directory in one rename.
use super::download::{self, Progress};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

struct Package<'a> {
    url: &'a str,
    length: u64,
    digest: &'a str,
}

// Set this one pin only when the arm64 zip and matching source are published.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PACKAGE: Option<Package<'static>> = None;

#[cfg(not(any(
    all(windows, target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
const PACKAGE: Option<Package<'static>> = None;

// BtbN's retained 2026-11-30 Windows x64 shared LGPL release, FFmpeg 8.1.3.
// Pin the asset itself, never the rotating "latest" build.
// (Not over GitHub's API: that answers an address 60 times an hour, and going on after a
// broken line is a request.)
#[cfg(all(windows, target_arch = "x86_64"))]
const PACKAGE: Option<Package<'static>> = Some(Package {
    url: concat!(
        "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/",
        "autobuild-2026-11-30-12-45/ffmpeg-n8.1.3-1018-g945159fc5b-win64-lgpl-shared-8.1.zip",
    ),
    length: 81_589_449,
    digest: "ee25bbe9f737686b2184ff119cada3f3db3371e73d9a5839c63feaee84537d4e",
});

#[cfg(windows)]
const FILES: &[&str] = &[
    "bin/avcodec-62.dll",
    "bin/avutil-60.dll",
    "bin/avformat-62.dll",
    "bin/swresample-6.dll",
    "LICENSE.txt",
];

#[cfg(not(windows))]
const FILES: &[&str] = &[
    "lib/libavcodec.62.dylib",
    "lib/libavutil.60.dylib",
    "lib/libavformat.62.dylib",
    "lib/libswresample.6.dylib",
    "LICENSE.txt",
    "LICENSE.dav1d.txt",
];

fn verify(path: &Path, package: &Package<'_>) -> io::Result<fs::File> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    if file.metadata()?.len() != package.length {
        return Err(io::Error::other("Incomplete decoder download"));
    }
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if hex_digest(hasher) != package.digest {
        return Err(io::Error::other("Decoder archive integrity check failed"));
    }
    Ok(file)
}

fn hex_digest(hasher: Sha256) -> String {
    let mut digest = String::with_capacity(64);
    for b in hasher.finalize() {
        use std::fmt::Write as _;
        write!(digest, "{b:02x}").unwrap();
    }
    digest
}

fn unpack(path: &Path, output: &Path, package: &Package<'_>) -> io::Result<()> {
    let file = verify(path, package)?;
    let mut archive = bae_model::project::open_zip(file).map_err(io::Error::other)?;
    let mut left = if cfg!(windows) { 256 } else { 32 } * 1024 * 1024_u64;
    for &name in FILES {
        let entry = archive
            .file_names()
            .filter_map(Result::ok)
            .find(|s| {
                s.split_once('/')
                    .is_some_and(|(root, tail)| (cfg!(windows) || root == "ffmpeg") && tail == name)
            })
            .map(|s| s.into_owned())
            .ok_or_else(|| io::Error::other("Missing decoder file"))?;
        let mut item = archive.by_name(&entry).map_err(io::Error::other)?;
        if item.is_symlink() || item.size() == 0 || item.size() > left {
            return Err(io::Error::other("Invalid decoder file"));
        }
        let dest = output.join(name);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut out = fs::File::create_new(dest)?;
        let written = io::copy(&mut item.by_ref().take(left + 1), &mut out)?;
        if written != item.size() {
            return Err(io::Error::other("Incorrect decoder file size"));
        }
        left -= written;
        out.flush()?;
    }
    Ok(())
}

/// Bytes offered for download. Zero means offline installation only.
pub const DOWNLOAD: u64 = match PACKAGE {
    Some(package) => package.length,
    None => 0,
};

/// How long the line may bring nothing at all before a try ends. (There is no limit for
/// the whole: at 100 KB/s, common from China to GitHub, it takes a quarter of an hour.)
const QUIET: Duration = Duration::from_secs(30);

/// Download on a worker thread, after the user asked for it. What came of it before, on a
/// line that broke or until a cancel, is not fetched again.
pub fn install(progress: &Progress) -> io::Result<()> {
    if super::installed() {
        return Ok(());
    }
    let package = PACKAGE.ok_or(io::ErrorKind::Unsupported)?;
    if !package.url.starts_with("https://")
        || package.digest.len() != 64
        || !package.digest.bytes().all(|b| b.is_ascii_hexdigit())
        || package.length == 0
    {
        return Err(io::Error::other("Invalid decoder package configuration"));
    }
    let output =
        super::directory().ok_or_else(|| io::Error::other("Missing component directory"))?;
    let parent = output.parent().unwrap();
    fs::create_dir_all(parent)?;
    let archive = parent.join(format!("ffmpeg-{}.zip.part", &package.digest[..12]));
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
    let curl = bae_platform::curl::program();
    let source = download::Source {
        url: package.url,
        protocol: "https",
        length: package.length,
    };
    download::fetch(&curl, &source, &archive, QUIET, progress)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let staged = tmp.path().join("ffmpeg");
    let unpacked = unpack(&archive, &staged, &package);
    // Used, or not what it should be: the next time begins anew.
    fs::remove_file(&archive)?;
    unpacked?;
    if output.is_dir() && output.read_dir()?.next().is_none() {
        fs::remove_dir(&output)?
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
    #[test]
    fn truncated_component_never_installs() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("invalid.zip");
        fs::write(&file, b"PK").unwrap();
        let output = temp.path().join("ffmpeg");
        let package = Package {
            url: "",
            length: 3,
            digest: "",
        };
        assert!(unpack(&file, &output, &package).is_err());
        assert!(!output.exists());
    }
    #[test]
    fn only_pinned_libraries_and_notices_are_staged() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("decoder.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        for name in FILES.iter().copied().chain(["extra.txt"]) {
            zip.start_file(
                format!("ffmpeg/{name}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let bytes = fs::read(&file).unwrap();
        let digest = hex_digest(Sha256::new().chain_update(&bytes));
        let output = temp.path().join("ffmpeg");
        let mut package = Package {
            url: "",
            length: bytes.len() as u64,
            digest: "",
        };
        assert!(unpack(&file, &output, &package).is_err());
        assert!(!output.exists());
        package.digest = &digest;
        unpack(&file, &output, &package).unwrap();
        assert!(!output.join("extra.txt").exists());
        for name in FILES {
            assert_eq!(fs::read(output.join(name)).unwrap(), name.as_bytes());
        }
        #[cfg(not(windows))]
        {
            assert!(output.join("lib/libavcodec.62.dylib").is_file());
            assert!(output.join("LICENSE.dav1d.txt").is_file());
        }
    }
}
