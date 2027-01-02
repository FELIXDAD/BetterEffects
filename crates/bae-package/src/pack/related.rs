//! References inside a file. Interpret paths from the document containing
//! them, not from the main project or the process working directory.
use super::links::{banned, extension, find, rewrite, tokens};
use super::*;
use bae_model::asset::join_relative;

impl Plan {
    pub(super) fn inspect(
        &mut self,
        index: usize,
        source: &PackSource<'_>,
    ) -> Result<(), PackageError> {
        let file = &self.files[index];
        let name = file.name.clone();
        let kind = extension(&name);
        let text = matches!(
            kind.as_str(),
            "jsx" | "js" | "json" | "jsxinc" | "csv" | "tsv" | "aepx" | "xml" | "svg"
        );
        if !text
            && !matches!(
                kind.as_str(),
                "aep" | "prproj" | "ai" | "psd" | "psb" | "ffx"
            )
        {
            return Ok(());
        }
        let owner = self
            .owners
            .get(&index)
            .cloned()
            .unwrap_or_else(PrimPath::root);
        if file.size > 512 * 1024 * 1024 {
            self.issues
                .push((owner, format!("{name} — too large to inspect")));
            return Ok(());
        }
        let archive = self
            .archives
            .get(&index)
            .map(PathBuf::as_path)
            .or(source.location)
            .map(Path::to_owned);
        let (base, package, data) = match &file.source {
            FileSource::Disk(path) => (
                path.parent().unwrap_or(Path::new("")).to_owned(),
                None,
                fs::read(path).map_err(io_err(path))?,
            ),
            FileSource::Packaged(key) => {
                let pkg = PackageReader::open(
                    archive
                        .as_deref()
                        .ok_or_else(|| PackageError::NoSuchEntry(key.clone()))?,
                )?;
                let data = pkg.read_entry(key)?;
                (
                    Path::new(key).parent().unwrap_or(Path::new("")).to_owned(),
                    Some(pkg),
                    data,
                )
            }
        };
        let mut paths = HashMap::new();
        let mut place = |value: &str, required: bool| -> Option<String> {
            if banned(value) || value.is_empty() || value.contains(['\n', '\0']) {
                return None;
            }
            let key = to_slash(&join_relative(&base, value));
            let src = if let Some(pkg) = &package {
                pkg.contains(&key).then_some(FileSource::Packaged(key))
            } else {
                find(&self.locator, value, Some(&base))
            };
            let Some(src) = src else {
                if required {
                    self.issues
                        .push((owner.clone(), format!("{owner} — {name} → {value}")));
                }
                return None;
            };
            let n = self.files.len();
            self.names.archive = archive.as_deref().map(to_slash).unwrap_or_default();
            let entry = self.extra(src, &owner);
            if n < self.files.len()
                && package.is_some()
                && let Some(path) = &archive
            {
                self.archives.insert(n, path.clone());
            }
            let relative =
                if let Some(leaf) = entry.strip_prefix(&format!("{}/", name.rsplit_once('/')?.0)) {
                    leaf.to_owned()
                } else {
                    format!("{}{entry}", BESIDE.repeat(name.matches('/').count()))
                };
            paths.insert(value.to_owned(), relative.clone());
            Some(relative)
        };
        let result = if text {
            if let Ok(s) = std::str::from_utf8(&data) {
                tokens(s, |_, s| {
                    if s.contains(['.', '/', '\\']) {
                        place(&s, false);
                    }
                });
                Ok(rewrite(s, &paths, "").map(String::into_bytes))
            } else {
                Err("Unsupported text encoding".into())
            }
        } else if matches!(kind.as_str(), "psd" | "psb" | "ffx") {
            let preset = kind == "ffx";
            if preset || data.windows(4).any(|s| s == b"lnkE") {
                for path in binary_paths(&data) {
                    place(&path, true);
                }
                if paths.is_empty() {
                    Err("Cannot verify external links".into())
                } else {
                    Ok(None)
                }
            } else {
                Ok(None)
            }
        } else if let Some(reader) = crate::effect_files::installed() {
            reader.linked_files(&name, &data, &mut place)
        } else {
            Err("No reader for linked files".into())
        };
        match result {
            Ok(Some(copy)) => {
                self.rewrites.insert(index, copy);
            }
            Ok(None) => {
                for (path, target) in paths {
                    if path != target {
                        self.issues.push((
                            owner.clone(),
                            format!("{owner} — {name} / {target} → {path}"),
                        ));
                    }
                }
            }
            Err(err) => self.issues.push((owner, format!("{name} — {err}"))),
        }
        Ok(())
    }
}

/// Photoshop file URLs and preset strings, including UTF-16 descriptors.
/// Only recognise complete absolute paths terminated by the descriptor.
fn binary_paths(bytes: &[u8]) -> Vec<String> {
    let mut paths = Vec::new();
    let mut inspect = |value: &str| {
        let value = value
            .rfind("file://")
            .map_or(value, |i| &value[i + 7..])
            .replace("%20", " ");
        if is_absolute(&value)
            && value.len() < 4096
            && Path::new(&value).extension().is_some()
            && !paths.contains(&value)
        {
            paths.push(value);
        }
    };
    for s in bytes.split(|b| *b < 32 || *b == b'"') {
        if let Ok(text) = std::str::from_utf8(s) {
            inspect(text);
        }
    }
    for skip in [0, 1] {
        let mut value = Vec::new();
        for pair in bytes.get(skip..).unwrap_or_default().chunks_exact(2) {
            let ch = u16::from_be_bytes([pair[0], pair[1]]);
            if ch < 32 || value.len() > 4096 {
                if value.len() > 4 {
                    inspect(&String::from_utf16_lossy(&value));
                }
                value.clear();
            } else {
                value.push(ch);
            }
        }
    }
    paths
}
