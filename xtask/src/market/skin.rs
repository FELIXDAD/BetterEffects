//! Use only previews made by the review job, or the ones already published for this package.

use super::{Path, Result, Value, ensure, fs, here, measure};
use anyhow::Context as _;

pub(super) fn replace(entry: &mut Value, last: Option<&Value>, to: &Path) -> Result<()> {
    let skins = |e: &Value| {
        e["kind"] == "skin"
            || e["shelves"].as_array().is_some_and(|shelves| {
                shelves.iter().any(|s| {
                    s.as_str()
                        .is_some_and(|s| s == "skin" || s.starts_with("skin/"))
                })
            })
    };
    if !skins(entry) {
        ensure!(!last.is_some_and(skins), "a skin cannot switch kinds");
        return Ok(());
    }
    let version = &entry["versions"][0];
    ensure!(
        version["level"] == "content",
        "a skin must be a content package"
    );
    let versions = entry["versions"]
        .as_array()
        .context("missing skin releases")?;
    let parse = |v: &Value| -> Result<_> {
        Ok(semver::Version::parse(
            v["version"].as_str().context("missing version")?,
        )?)
    };
    for pair in versions.windows(2) {
        ensure!(
            parse(&pair[0])? > parse(&pair[1])?,
            "list skin versions newest first"
        );
    }
    if let Some(old) = last.filter(|old| skins(old) && old["versions"][0] == *version) {
        for key in ["cover", "screenshots"] {
            if let Some(value) = old.get(key) {
                entry[key] = value.clone();
            } else {
                entry.as_object_mut().unwrap().remove(key);
            }
        }
        return Ok(());
    }
    let path = std::env::var_os("BAE_SKIN_PREVIEWS").context(
        "set BAE_SKIN_PREVIEWS to the skins folder downloaded from the trusted market job",
    )?;
    use_receipt(entry, Path::new(&path), to)
}

fn digest(value: &Value) -> Result<&str> {
    let s = value.as_str().context("missing skin digest")?;
    ensure!(
        s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid skin digest"
    );
    Ok(s)
}

fn use_receipt(entry: &mut Value, from: &Path, to: &Path) -> Result<()> {
    let version = &entry["versions"][0];
    let fp = digest(&version["fingerprint"])?;
    let receipt: Value = serde_json::from_slice(&fs::read(from.join(format!("{fp}.json")))?)?;
    ensure!(
        entry["id"] == receipt["id"]
            && version["version"] == receipt["version"]
            && receipt["fingerprint"] == fp,
        "skin preview is for another package"
    );
    let images = receipt["images"]
        .as_array()
        .context("missing skin previews")?;
    let cover = images.first().context("empty skin preview")?;
    let folder = to.join("pictures");
    fs::create_dir_all(&folder)?;
    for image in images {
        let hash = digest(&image["sha256"])?;
        let name = format!("{hash}.jpg");
        ensure!(
            image["url"] == format!("pictures/{name}"),
            "invalid preview path"
        );
        let file = from.join(&name);
        let (size, actual) = measure(&file)?;
        ensure!(
            actual == hash && size > 0 && size <= 400_000 && image["size"] == size,
            "skin preview changed after review"
        );
        let dest = folder.join(name);
        if !dest.exists() {
            let mut out = fs::File::create_new(&dest)?;
            std::io::copy(&mut fs::File::open(&file)?, &mut out)?;
        }
        here(to, image)?;
    }
    entry["cover"] = cover.clone();
    entry["screenshots"] = images.clone().into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_reviewers_screenshots_get_published() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path();
        let out = from.join("out");
        let fp = "f".repeat(64);
        let mut skin = json!({"kind":"skin","id":"org.test.night","cover":{"url":"authors.png"},
            "versions":[{"version":"1.0.0","level":"content","fingerprint":fp}]});
        assert!(use_receipt(&mut skin, from, &out).is_err());
        let img = from.join("preview");
        fs::write(&img, b"reviewed").unwrap();
        let (size, hash) = measure(&img).unwrap();
        fs::rename(&img, from.join(format!("{hash}.jpg"))).unwrap();
        let cover = json!({"url":format!("pictures/{hash}.jpg"),"size":size,"sha256":hash});
        let receipt = json!({"id":skin["id"],"version":"1.0.0","fingerprint":fp,"images":[cover]});
        fs::write(from.join(format!("{fp}.json")), receipt.to_string()).unwrap();
        use_receipt(&mut skin, from, &out).unwrap();
        assert_eq!(skin["cover"], cover);
        let mut changed = skin.clone();
        changed["cover"] = json!("other.jpg");
        changed["screenshots"] = json!([]);
        replace(&mut changed, Some(&skin), &out).unwrap();
        assert_eq!(skin, changed);
        changed["id"] = json!("another");
        assert!(use_receipt(&mut changed, from, &out).is_err());
        fs::write(from.join(format!("{hash}.jpg")), b"changed").unwrap();
        assert!(use_receipt(&mut skin, from, &out).is_err());
    }
}
