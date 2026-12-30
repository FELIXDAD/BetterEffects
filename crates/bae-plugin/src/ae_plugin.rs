//! Effect plug-ins made for After Effects in a plug-in (`[[ae_plugin]]`): for each system a folder
//! with the `.aex` files or `.plugin` bundles and what they need beside them. Nobody can read what
//! such a file does.

use crate::PluginManifest;
use crate::manifest::FileDecl;

/// What would run on its own or install something. Everything else can be a part of a plug-in.
const NEVER: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "ps1", "vbs", "wsf", "scr", "reg", "lnk", "url", "sh",
    "command", "pkg", "dmg", "jsxbin", "zip", "7z", "rar",
];

impl FileDecl {
    /// The folder for the system `os` (`windows`, `macos`), as [`crate::id::PLATFORM_KEYS`] begin.
    pub fn for_system(&self, os: &str) -> Option<&str> {
        let folder = match os {
            "windows" => &self.windows,
            "macos" => &self.macos,
            _ => return None,
        };
        (!folder.is_empty()).then_some(folder.as_str())
    }

    fn folders(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let of = |os: &'static str| Some((os, self.for_system(os)?));
        ["windows", "macos"].into_iter().filter_map(of)
    }
}

/// The file `path` below the folder `folder`.
fn below<'a>(folder: &str, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(folder)?.strip_prefix('/')
}

/// Whether one of `manifest` can have the file `path`.
pub(crate) fn has(manifest: &PluginManifest, path: &str) -> bool {
    let mut folders = manifest.ae_plugins.iter().flat_map(FileDecl::folders);
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let never = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| NEVER.contains(&ext));
    !never && folders.any(|(_, folder)| below(folder, path).is_some())
}

/// The folders of `manifest` in which there is no plug-in among the files `names`.
pub(crate) fn empty<'a>(manifest: &'a PluginManifest, names: &[String]) -> Vec<&'a str> {
    let folders = manifest.ae_plugins.iter().flat_map(FileDecl::folders);
    let nothing = |os: &str, folder: &str| {
        !names.iter().any(|name| {
            let name = below(folder, name).unwrap_or_default().to_lowercase();
            match os {
                "windows" => name.ends_with(".aex"),
                _ => name.contains(".plugin/contents/") || name.contains(".bundle/contents/"),
            }
        })
    };
    let empty = folders.filter(|(os, folder)| nothing(os, folder));
    empty.map(|(_, folder)| folder).collect()
}

/// What is wrong with one of `manifest`: it says for which systems it is, and so does the plug-in.
pub(crate) fn check(manifest: &PluginManifest, one: &FileDecl) -> Option<String> {
    let folders: Vec<_> = one.folders().collect();
    if folders.is_empty() {
        return Some("needs a folder for `windows`, for `macos`, or both".into());
    }
    let missing = |key: &&String| !folders.iter().any(|(os, _)| key.starts_with(os));
    let platforms = &manifest.plugin.platforms;
    if folders.len() < 2 && (platforms.is_empty() || platforms.iter().any(|p| missing(&p))) {
        let has = crate::id::PLATFORM_KEYS.iter();
        let has = has.filter(|key| key.starts_with(folders[0].0));
        let has: Vec<String> = has.map(|key| format!("\"{key}\"")).collect();
        return Some(format!(
            "is for one system only: write `platforms` in [plugin], of {}",
            has.join(", ")
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(plugin: &str, more: &str) -> PluginManifest {
        let text = format!(
            "schema_version = 1\n[plugin]\nid = \"com.example.t\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">=0.2.14\"\nname = \"T\"\n{plugin}\n[[ae_plugin]]\nid = \"t\"\nname = \"T\"\n{more}"
        );
        PluginManifest::parse(&text).unwrap()
    }

    fn problem(plugin: &str, more: &str) -> String {
        let manifest = manifest(plugin, more);
        check(&manifest, &manifest.ae_plugins[0]).unwrap_or_default()
    }

    #[test]
    fn it_is_for_the_systems_it_has_a_folder_for() {
        assert_eq!(problem("", "windows = \"win\"\nmacos = \"mac\""), "");
        assert!(problem("", "").contains("needs a folder"));
        let windows = "windows = \"win\"";
        assert!(problem("", windows).contains("\"windows-x86_64\""));
        let both = "platforms = [\"windows-x86_64\", \"macos-aarch64\"]";
        assert!(problem(both, windows).contains("for one system only"));
        assert_eq!(problem("platforms = [\"windows-x86_64\"]", windows), "");
    }

    #[test]
    fn it_has_its_parts_and_nothing_that_installs() {
        let both = manifest("", "windows = \"win\"\nmacos = \"mac\"");
        for good in [
            "win/A.aex",
            "win/data/a.dat",
            "win/helper.dll",
            "mac/A.plugin/Contents/MacOS/A",
        ] {
            assert!(has(&both, good), "{good}");
        }
        for bad in ["A.aex", "windows/A.aex", "win/setup.exe", "mac/install.sh"] {
            assert!(!has(&both, bad), "{bad}");
        }
        let names = ["win/A.aex", "mac/readme.txt"].map(str::to_owned);
        assert_eq!(empty(&both, &names), ["mac"]);
        let names = ["win/a.AEX", "mac/A.plugin/Contents/Info.plist"].map(str::to_owned);
        assert!(empty(&both, &names).is_empty());
    }
}
