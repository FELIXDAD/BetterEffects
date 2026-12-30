//! The panel in Premiere that keeps its timeline and BAE's comps together
//! (`bridges/pr/panel`), and where Adobe's programs look for it. It is signed
//! (`bridges/pr/sign.py`): Adobe's debug switch stays as it is.

use std::io::{self, BufRead as _, Read as _};
use std::path::{Path, PathBuf};

const NAME: &str = "org.bae.premiere";

/// Packed by `build.rs`, which says how.
const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/panel.deflate"));

/// The panel's files: where each goes, and what is in it.
fn files() -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut all = io::BufReader::new(flate2::read::DeflateDecoder::new(PACKED));
    let mut out = Vec::new();
    loop {
        let mut name = Vec::new();
        if all.read_until(0, &mut name)? == 0 {
            return Ok(out);
        }
        name.pop();
        let mut long = [0; 4];
        all.read_exact(&mut long)?;
        let mut bytes = vec![0; u32::from_le_bytes(long) as usize];
        all.read_exact(&mut bytes)?;
        out.push((String::from_utf8_lossy(&name).into_owned(), bytes));
    }
}

/// The user's folder of extensions, given their folder of application data
/// (`~/Library/Application Support`, `%APPDATA%`).
pub fn extensions_in(data: &Path) -> PathBuf {
    data.join("Adobe").join("CEP").join("extensions")
}

/// Whether the panel is in `extensions`, and is this one.
pub fn installed(extensions: &Path) -> Option<bool> {
    let folder = extensions.join(NAME);
    let same = |(name, bytes): &(String, Vec<u8>)| {
        std::fs::read(folder.join(name)).is_ok_and(|own| own == *bytes)
    };
    let whole = || files().is_ok_and(|all| all.iter().all(same));
    folder.is_dir().then(whole)
}

/// Puts the panel in `extensions`, in the place of an older one. Premiere has
/// it when it is started the next time.
pub fn install(extensions: &Path) -> io::Result<()> {
    let folder = extensions.join(NAME);
    let part = extensions.join(format!(".{NAME}.part"));
    if part.exists() {
        std::fs::remove_dir_all(&part)?;
    }
    for (name, bytes) in files()? {
        let file = part.join(name);
        std::fs::create_dir_all(file.parent().unwrap_or(&part))?;
        std::fs::write(file, bytes)?;
    }
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    std::fs::rename(&part, &folder)
}
