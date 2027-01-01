//! Finding the extensions After Effects would load: every bundle folder in
//! CEP's system and user extension folders whose manifest lists AE (`AEFT`)
//! at the host's version, and is signed or allowed by `PlayerDebugMode`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::manifest::{self, Bundle};
use crate::signature::SIGNATURES;

/// CEP's extension folders, system first, the user's last (a bundle there
/// replaces the system one with the same id). `home` is the user's home
/// folder, `app_data` Windows' `%APPDATA%`.
pub fn folders(home: &Path, app_data: Option<&Path>) -> Vec<PathBuf> {
    if cfg!(windows) {
        let mut out = vec![
            PathBuf::from(r"C:\Program Files (x86)\Common Files\Adobe\CEP\extensions"),
            PathBuf::from(r"C:\Program Files\Common Files\Adobe\CEP\extensions"),
        ];
        out.extend(app_data.map(|d| d.join(r"Adobe\CEP\extensions")));
        out
    } else if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Library/Application Support/Adobe/CEP/extensions"),
            home.join("Library/Application Support/Adobe/CEP/extensions"),
        ]
    } else {
        Vec::new()
    }
}

/// What decides whether a bundle loads.
#[derive(Clone, Debug)]
pub struct Rules<'a> {
    /// The host version extensions are matched against (`26.2`).
    pub host_version: &'a str,
    /// `PlayerDebugMode` is on: unsigned extensions load too.
    pub debug_mode: bool,
    /// Locale for menu names (`zh_CN`).
    pub locale: &'a str,
}

/// A bundle folder that does not load, and why (CEP writes the same to its
/// log).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub folder: PathBuf,
    pub reason: String,
    /// A readable manifest still identifies an incompatible or unsigned product.
    pub identity: Option<(String, String)>,
}

/// The result of [`scan`].
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub bundles: Vec<Bundle>,
    pub skipped: Vec<Skipped>,
}

impl Skipped {
    fn new(dir: &Path, reason: String, bundle: Option<Bundle>) -> Self {
        Self {
            folder: dir.to_owned(),
            reason,
            identity: bundle.map(|b| (b.id, b.version)),
        }
    }
}

/// The bundle in `dir`, or why it is not for this host.
fn load(dir: &Path, rules: &Rules<'_>) -> Result<Bundle, Skipped> {
    let bundle = manifest::read(dir, rules.locale)
        .map_err(|e| Skipped::new(dir, format!("manifest.xml: {e}"), None))?;
    let host = bundle.hosts.iter().find(|(name, _)| name == crate::HOST);
    let reason = match host {
        None => "not an After Effects extension".into(),
        Some((_, range)) if !range.contains(rules.host_version) => {
            format!("for After Effects {range:?}, not {}", rules.host_version)
        }
        Some(_) => return Ok(bundle),
    };
    Err(Skipped::new(dir, reason, Some(bundle)))
}

impl Found {
    /// Adds the bundles in `dirs`, which are for this host only and need no signature. Where one
    /// is in a folder of CEP too, the higher version counts. The ids of those that are used.
    pub fn add_newer(&mut self, dirs: &[PathBuf], rules: &Rules<'_>) -> HashSet<String> {
        let mut used = HashSet::new();
        for dir in dirs {
            let bundle = match load(dir, rules) {
                Ok(bundle) => bundle,
                Err(skipped) => {
                    self.skipped.push(skipped);
                    continue;
                }
            };
            let other = self.bundles.iter().position(|b| b.id == bundle.id);
            if let Some(at) = other {
                let other = &self.bundles[at];
                if crate::version::compare(&other.version, &bundle.version).is_gt() {
                    let (version, folder) = (&other.version, other.folder.display());
                    self.skipped.push(Skipped::new(
                        dir,
                        format!("{folder} has a newer one, {version}"),
                        Some(bundle),
                    ));
                    continue;
                }
                self.bundles.remove(at);
            }
            used.insert(bundle.id.clone());
            self.bundles.push(bundle);
        }
        used
    }
}

/// The bundles in `folders` that After Effects would load under `rules`.
pub fn scan(folders: &[PathBuf], rules: &Rules<'_>) -> Found {
    scan_if(folders, rules, |_| true)
}

/// Exclude removed bundles before reading their manifests or signatures.
pub fn scan_if(
    folders: &[PathBuf],
    rules: &Rules<'_>,
    mut enabled: impl FnMut(&Path) -> bool,
) -> Found {
    let mut found = Found::default();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| enabled(p) && p.join(manifest::MANIFEST).is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            let bundle = match load(&dir, rules) {
                Ok(bundle) => bundle,
                Err(skipped) => {
                    found.skipped.push(skipped);
                    continue;
                }
            };
            // Whether the files match the signature is checked later, off
            // the UI thread (`signature::check`).
            if !rules.debug_mode && !dir.join(SIGNATURES).is_file() {
                found.skipped.push(Skipped::new(
                    &dir,
                    "unsigned, and PlayerDebugMode is off".into(),
                    Some(bundle),
                ));
                continue;
            }
            // Folder names sort 2.16 before 2.7. Within the same root use
            // the highest manifest version. User installs still win over system ones.
            if found.bundles.iter().any(|b| {
                b.id == bundle.id
                    && b.folder.parent() == bundle.folder.parent()
                    && crate::version::compare(&b.version, &bundle.version).is_gt()
            }) {
                continue;
            }
            found.bundles.retain(|b| b.id != bundle.id);
            found.bundles.push(bundle);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_bundle(root: &Path, name: &str, id: &str, host: &str, signed: bool) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("CSXS")).unwrap();
        std::fs::write(
            dir.join("CSXS/manifest.xml"),
            format!(
                r#"<ExtensionManifest ExtensionBundleId="{id}" ExtensionBundleVersion="1.0">
  <ExtensionList><Extension Id="{id}.panel"/></ExtensionList>
  <ExecutionEnvironment><HostList><Host Name="{host}" Version="[20.0,99.9]"/></HostList></ExecutionEnvironment>
  <DispatchInfoList><Extension Id="{id}.panel"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>{name}</Menu></UI>
  </DispatchInfo></Extension></DispatchInfoList>
</ExtensionManifest>"#
            ),
        )
        .unwrap();
        if signed {
            crate::signature::sign(&dir).unwrap();
        }
        dir
    }

    #[test]
    fn newer_version_wins_in_one_folder_but_a_user_copy_still_overrides_it() {
        let tmp = tempfile::tempdir().unwrap();
        let system = tmp.path().join("system");
        let user = tmp.path().join("user");
        let rules = Rules {
            host_version: "26.0",
            locale: "en_US",
            debug_mode: true,
        };
        for version in ["2.7", "2.16"] {
            let dir = write_bundle(&system, version, "sample", "AEFT", false);
            let file = dir.join(manifest::MANIFEST);
            let xml = std::fs::read_to_string(&file).unwrap();
            std::fs::write(file, xml.replace("1.0", version)).unwrap();
        }
        let found = scan(std::slice::from_ref(&system), &rules);
        assert_eq!(found.bundles.len(), 1);
        assert_eq!(found.bundles[0].version, "2.16");
        let local = write_bundle(&user, "sample", "sample", "AEFT", false);
        let found = scan(&[system, user], &rules);
        assert_eq!(found.bundles[0].folder, local);
    }

    /// What comes in a plug-in needs no signature, and is for this host only. The higher version
    /// of two counts, wherever it is.
    #[test]
    fn of_a_bundle_in_a_plug_in_and_in_a_folder_the_newer_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let (user, market) = (tmp.path().join("user"), tmp.path().join("market"));
        let bundle = |root: &Path, name: &str, id: &str, version: &str, signed: bool| {
            let dir = write_bundle(root, name, id, "AEFT", signed);
            let file = dir.join(manifest::MANIFEST);
            let xml = std::fs::read_to_string(&file).unwrap();
            std::fs::write(file, xml.replace("1.0", version)).unwrap();
            dir
        };
        let rules = Rules {
            host_version: "26.2",
            debug_mode: false,
            locale: "en_US",
        };
        bundle(&user, "A", "com.a", "2.0", true);
        let newer = bundle(&user, "B", "com.b", "3.1", true);
        let plugged = [
            bundle(&market, "A", "com.a", "2.1", false),
            bundle(&market, "B", "com.b", "3.0", false),
            bundle(&market, "C", "com.c", "1.0", false),
            write_bundle(&market, "D", "com.d", "PPRO", false),
        ];
        let mut found = scan(std::slice::from_ref(&user), &rules);
        let used = found.add_newer(&plugged, &rules);
        assert_eq!(used, ["com.a", "com.c"].map(str::to_owned).into());
        let folder = |id: &str| {
            let of: Vec<_> = found.bundles.iter().filter(|b| b.id == id).collect();
            assert_eq!(of.len(), 1, "{id}");
            of[0].folder.clone()
        };
        assert_eq!(folder("com.a"), plugged[0]);
        assert_eq!(folder("com.b"), newer);
        assert_eq!(found.skipped.len(), 2, "{:?}", found.skipped);
    }

    #[test]
    fn ae_rules_decide_what_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let (system, user) = (tmp.path().join("system"), tmp.path().join("user"));
        write_bundle(&system, "Signed", "com.a", "AEFT", true);
        write_bundle(&system, "Unsigned", "com.b", "AEFT", false);
        write_bundle(&system, "Premiere", "com.c", "PPRO", true);
        write_bundle(&user, "Mine", "com.a", "AEFT", false);
        std::fs::create_dir_all(user.join("Broken/CSXS")).unwrap();
        std::fs::write(user.join("Broken/CSXS/manifest.xml"), "<oops").unwrap();
        let folders = [system.clone(), user.clone(), tmp.path().join("missing")];
        let rules = |debug_mode| Rules {
            host_version: "26.2",
            debug_mode,
            locale: "en_US",
        };
        let off = scan(&folders, &rules(false));
        let ids: Vec<_> = off.bundles.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["com.a"]);
        assert_eq!(off.bundles[0].folder, system.join("Signed"));
        let reasons: Vec<_> = off.skipped.iter().map(|s| s.reason.as_str()).collect();
        assert!(
            reasons.contains(&"unsigned, and PlayerDebugMode is off"),
            "{reasons:?}"
        );
        assert!(
            reasons.contains(&"not an After Effects extension"),
            "{reasons:?}"
        );
        assert!(
            reasons.iter().any(|r| r.starts_with("manifest.xml:")),
            "{reasons:?}"
        );
        // Debug mode: unsigned ones too; the user's copy of com.a wins.
        let on = scan(&folders, &rules(true));
        let mut ids: Vec<_> = on.bundles.iter().map(|b| b.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["com.a", "com.b"]);
        let a = on.bundles.iter().find(|b| b.id == "com.a").unwrap();
        assert_eq!(a.folder, user.join("Mine"));
        let old = Rules {
            host_version: "19.0",
            ..rules(true)
        };
        assert!(scan(&folders, &old).bundles.is_empty());
    }
}
