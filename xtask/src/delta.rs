//! `cargo xtask sign --from`: beside each package small ones, for those who have an earlier
//! version ([`bae_delta`]). None is left there that does not make the new version to the byte.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};

use crate::sign::named;

/// The small packages that make `package` of the earlier ones in `earlier` (packages, or folders
/// with some), written beside it.
pub fn make(package: &Path, earlier: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let (product, version, rest) = parts(package)?;
    let mut old = Vec::new();
    for place in earlier {
        match place.is_dir() {
            true => old.extend(fs::read_dir(place)?.flatten().map(|e| e.path())),
            false => old.push(place.clone()),
        }
    }
    let number = |v: &str| -> Vec<u32> { v.split('.').flat_map(str::parse).collect() };
    let mut old: Vec<(String, PathBuf)> = old
        .into_iter()
        .filter_map(|path| {
            let (of, from, other) = parts(&path).ok()?;
            (of == product && other == rest && number(&from) < number(&version))
                .then_some((from, path))
        })
        .collect();
    old.sort_by_key(|(from, _)| std::cmp::Reverse(number(from)));
    old.dedup_by(|a, b| a.0 == b.0);
    if old.is_empty() {
        return Ok(Vec::new());
    }
    let work = tempfile::tempdir()?;
    let new = unpack(package, &work.path().join("new"))?;
    let mut made = Vec::new();
    for (from, path) in old {
        let folder = work.path().join(&from);
        let before = unpack(&path, &folder.join("old"))?;
        let name = if let Some(name) = rest.strip_suffix(".tar.gz") {
            name.to_owned()
        } else if let Some(name) = rest.strip_suffix(".AppImage") {
            format!("{name}-AppImage")
        } else {
            rest.rsplit_once('.')
                .map_or(&*rest, |(name, _)| name)
                .to_owned()
        };
        let to = package.with_file_name(format!("{product}-{version}-from-{from}{name}.zip"));
        bae_delta::make((&from, &before), (&version, &new), &to)?;
        prove(&to, (&from, &before), (&version, &new), &folder.join("out"))
            .with_context(|| format!("{} does not make {version}", to.display()))?;
        let size = |path: &Path| fs::metadata(path).map(|m| m.len() as f64 / 1e6);
        println!(
            "{version} from {from}: {:.2} MB instead of {:.2}",
            size(&to)?,
            size(package)?
        );
        made.push(to);
    }
    Ok(made)
}

/// `BAE`, `0.2.7` and `-x86_64-windows.zip`.
fn parts(package: &Path) -> Result<(String, String, String)> {
    let file = package.file_name().and_then(|n| n.to_str());
    let file = file.context("a package without a name")?;
    let parts = named(file).map(|(product, version)| {
        let rest = file[product.len() + 1 + version.len()..].to_owned();
        (product, version, rest)
    });
    match parts {
        Some(parts) if !parts.2.starts_with("-from-") && !file.ends_with(".sig") => Ok(parts),
        _ => bail!("{file} is no package"),
    }
}

/// As BAE does it, compared with what the package has.
fn prove(
    delta: &Path,
    (from, old): (&str, &Path),
    (to, new): (&str, &Path),
    out: &Path,
) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(delta)?)?;
    let mut open = |name: &str, take: &mut dyn FnMut(&mut dyn io::Read) -> io::Result<()>| {
        take(&mut zip.by_name(name).map_err(io::Error::other)?)
    };
    fs::create_dir_all(out)?;
    let list = bae_delta::build(&mut open, (from, to), old, out, &|| Ok(()))?;
    for file in &list.files {
        let read = |root: &Path| fs::read(root.join(&file.path));
        ensure!(read(out)? == read(new)?, "{} is another one", file.path);
    }
    if out.join("Contents/_CodeSignature").exists() {
        verify(out)?;
    }
    Ok(())
}

fn verify(app: &Path) -> Result<()> {
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app))
}

fn run(command: &mut Command) -> Result<()> {
    let done = command.output().context("not on this computer")?;
    let said = String::from_utf8_lossy(&done.stderr);
    ensure!(done.status.success(), "{command:?}: {}", said.trim());
    Ok(())
}

/// The installation in `package`, unpacked into `to`: its folder, or the bundle.
pub(crate) fn unpack(package: &Path, to: &Path) -> Result<PathBuf> {
    fs::create_dir_all(to)?;
    if package.extension().is_some_and(|e| e == "gz") {
        run(Command::new("tar")
            .arg("-xzf")
            .arg(package)
            .arg("-C")
            .arg(to)
            .arg("--strip-components=1"))?;
        return Ok(to.to_owned());
    }
    if package.extension().is_some_and(|e| e == "AppImage") {
        // Patch the signed image itself, including the runtime and SquashFS metadata.
        let image = to.join("BAE.AppImage");
        fs::copy(package, &image)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&image, fs::Permissions::from_mode(0o755))?;
        }
        return Ok(to.to_owned());
    }
    if package.extension().is_some_and(|e| e == "dmg") {
        let image = tempfile::tempdir()?;
        run(Command::new("hdiutil")
            .args([
                "attach",
                "-quiet",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(image.path())
            .arg(package))?;
        let app = fs::read_dir(image.path())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .context("no program in the disk image");
        let copied = app.and_then(|app| {
            let to = to.join(app.file_name().unwrap_or_default());
            run(Command::new("ditto").arg(&app).arg(&to)).map(|()| to)
        });
        run(Command::new("hdiutil")
            .args(["detach", "-quiet"])
            .arg(image.path()))?;
        let copied = copied?;
        // Check the source image of a delta too. Its name alone cannot tell
        // whether it was built for the same Mac as the new one.
        let (product, version, suffix) = parts(package)?;
        if product == "BAE" {
            let bin = copied.join("Contents/MacOS");
            let arch = |program: &str| {
                crate::util::capture(Command::new("lipo").arg("-archs").arg(bin.join(program)))
            };
            check_mac_arch(
                &suffix,
                arch(crate::util::APP_BIN)?.trim(),
                arch(mac_runner(&bin)?)?.trim(),
            )
            .with_context(|| format!("BAE {version}: {}", package.display()))?;
        }
        return Ok(copied);
    }
    zip::ZipArchive::new(fs::File::open(package)?)?.extract(to)?;
    // (BAE-CLI's are in a folder of their own.)
    let inside: Vec<_> = fs::read_dir(to)?.flatten().map(|e| e.path()).collect();
    Ok(match &inside[..] {
        [one] if one.is_dir() => one.clone(),
        _ => to.to_owned(),
    })
}

/// The source of a delta can still use the flat layout through 0.2.17.
/// Require exactly one runner and verify its architecture in either case.
fn mac_runner(bin: &Path) -> Result<&'static str> {
    const AGENT: &str = "bae-aex-runner.app/Contents/MacOS/bae-aex-runner";
    let bare = crate::util::AEX_RUNNER_BIN;
    match (bin.join(bare).is_file(), bin.join(AGENT).is_file()) {
        (true, false) if !bin.join("bae-aex-runner.app").exists() => Ok(bare),
        (false, true) => Ok(AGENT),
        _ => bail!("expected a single AE plug-in host in {}", bin.display()),
    }
}

/// The two programs are shipped as single-architecture executables.
fn check_mac_arch(suffix: &str, app: &str, runner: &str) -> Result<()> {
    let expected = match suffix {
        "-aarch64-macos.dmg" => "arm64",
        "-x86_64-macos.dmg" => "x86_64",
        _ => bail!("unknown Mac package suffix: {suffix}"),
    };
    ensure!(
        app == expected && runner == expected,
        "expected {expected}, found bae ({app}) and bae-aex-runner ({runner})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn package(at: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let path = at.join(name);
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (name, text) in files {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(*name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn mac_delta_source_may_have_a_bare_or_bundled_runner() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path();
        let bare = bin.join("bae-aex-runner");
        let nested = bin.join("bae-aex-runner.app/Contents/MacOS/bae-aex-runner");
        assert!(mac_runner(bin).is_err());
        fs::write(&bare, b"old").unwrap();
        assert_eq!(bin.join(mac_runner(bin).unwrap()), bare);
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        fs::write(&nested, b"new").unwrap();
        assert!(mac_runner(bin).is_err());
        fs::remove_file(bare).unwrap();
        assert_eq!(bin.join(mac_runner(bin).unwrap()), nested);
    }

    #[test]
    fn intel_mac_and_apple_silicon_require_two_matching_programs_and_separate_deltas() {
        for (ours, other, cpu, wrong) in [
            ("aarch64", "x86_64", "arm64", "x86_64"),
            ("x86_64", "aarch64", "x86_64", "arm64"),
        ] {
            let suffix = format!("-{ours}-macos.dmg");
            assert!(check_mac_arch(&suffix, cpu, cpu).is_ok());
            for (app, runner) in [
                (wrong, wrong),
                (wrong, cpu),
                (cpu, wrong),
                ("x86_64 arm64", cpu),
            ] {
                assert!(check_mac_arch(&suffix, app, runner).is_err());
            }
            // No earlier image of this architecture: do not even try to open one.
            let new = PathBuf::from(format!("BAE-0.2.18{suffix}"));
            let old = PathBuf::from(format!("BAE-0.2.17-{other}-macos.dmg"));
            assert!(make(&new, &[old]).unwrap().is_empty());
        }
        assert!(check_mac_arch("-arm64-macos.dmg", "arm64", "arm64").is_err());
    }

    #[test]
    fn two_images_are_patched_as_files_with_a_distinct_package_name() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("old");
        fs::create_dir(&old).unwrap();
        let image = temp.path().join("BAE-0.2.19-x86_64-linux.AppImage");
        fs::write(old.join("BAE-0.2.18-x86_64-linux.AppImage"), b"image 1").unwrap();
        fs::write(old.join("BAE-0.2.18-x86_64-linux.tar.gz"), b"ignored").unwrap();
        fs::write(&image, b"image 2").unwrap();
        let made = make(&image, &[old]).unwrap();
        assert_eq!(
            made,
            [temp
                .path()
                .join("BAE-0.2.19-from-0.2.18-x86_64-linux-AppImage.zip")]
        );
    }

    #[test]
    fn small_packages_are_made_from_the_earlier_ones_of_the_same_kind() {
        let folder = tempfile::tempdir().unwrap();
        let (at, old) = (folder.path(), folder.path().join("old"));
        fs::create_dir(&old).unwrap();
        let program =
            |change: &str| format!("{}{change}{}", "abcdefg ".repeat(2000), "xyz ".repeat(2000));
        let files = |change: &str| [("bae.exe", program(change)), ("LICENSE", "licence".into())];
        let as_files =
            |files: &[(&'static str, String); 2]| -> Vec<(&'static str, String)> { files.to_vec() };
        let put = |to: &Path, name: &str, change: &str| {
            let files = as_files(&files(change));
            let files: Vec<_> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
            package(to, name, &files)
        };
        put(&old, "BAE-0.2.6-x86_64-windows.zip", "six");
        put(&old, "BAE-0.2.9-x86_64-windows.zip", "nine");
        put(&old, "BAE-0.2.10-x86_64-windows.zip", "ten");
        put(&old, "BAE-0.2.9-aarch64-windows.zip", "another system");
        put(&old, "BAE-CLI-0.2.9-x86_64-windows.zip", "another product");
        fs::write(old.join("BAE-0.2.9-x86_64-windows.zip.sig"), "").unwrap();
        fs::write(old.join("notes.txt"), "").unwrap();
        let new = put(at, "BAE-0.2.10-x86_64-windows.zip", "ten");
        let made = make(&new, std::slice::from_ref(&old)).unwrap();
        let names: Vec<_> = made
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "BAE-0.2.10-from-0.2.9-x86_64-windows.zip",
                "BAE-0.2.10-from-0.2.6-x86_64-windows.zip"
            ]
        );
        assert!(made.iter().all(|p| p.is_file()));
        // What was made is no package to make one of.
        assert!(make(&made[0], &[old]).is_err());
    }
}
