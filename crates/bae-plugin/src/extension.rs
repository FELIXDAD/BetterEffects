//! Extension panels made for After Effects (CEP) in a plug-in (`[[ae_extension]]`): a folder as
//! After Effects has it, with a page and what the page needs.

use crate::diag::Diagnostic;
use crate::manifest::PluginManifest;
use crate::package::PackageSource;

/// Where such a folder says what it is.
pub const MANIFEST: &str = "CSXS/manifest.xml";

/// What a page can need, beside what every plug-in may have. A program is none of it, nor is a
/// script nobody can read.
const EXTENSIONS: &[&str] = &[
    "html",
    "htm",
    "css",
    "cjs",
    "map",
    "xml",
    "properties",
    "wasm",
    "gif",
    "ico",
    "cur",
    "bmp",
    "avif",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "mp3",
    "wav",
    "ogg",
    "m4a",
    "mp4",
    "webm",
    "csv",
    "glsl",
    "frag",
    "vert",
    "aep",
    "aepx",
];

/// Whether an extension in the folder `folder` can have the file `path`.
pub(crate) fn has(folder: &str, path: &str) -> bool {
    let below = path.strip_prefix(folder).and_then(|p| p.strip_prefix('/'));
    let Some(below) = below else {
        return false;
    };
    let name = below.rsplit('/').next().unwrap_or(below).to_lowercase();
    match name.rsplit_once('.') {
        Some((_, ext)) => EXTENSIONS.contains(&ext),
        // (Of the archives After Effects' extensions are handed out in.)
        None => below == "mimetype",
    }
}

/// What is wrong with the extensions of `manifest`.
pub(crate) fn check(manifest: &PluginManifest, source: &dyn PackageSource) -> Vec<Diagnostic> {
    let all = manifest.ae_extensions.iter().filter_map(|extension| {
        let file = format!("{}/{MANIFEST}", extension.folder);
        let what = match source.read_text(&file) {
            Ok(text) if text.contains("AEFT") => return None,
            Ok(_) => "it is not for After Effects: there is no `<Host Name=\"AEFT\"`".to_owned(),
            Err(error) => error.to_string(),
        };
        Some(Diagnostic::error(&file, what))
    });
    all.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{MemorySource, Package};

    #[test]
    fn a_page_has_what_pages_need_and_no_program() {
        for good in [
            "panel/index.html",
            "panel/css/a.css",
            "panel/a/b.WOFF2",
            "panel/mimetype",
        ] {
            assert!(has("panel", good), "{good}");
        }
        for bad in [
            "index.html",
            "panels/index.html",
            "panel/a.exe",
            "panel/a.node",
            "panel/a.jsxbin",
            "panel/a.sh",
            "panel/bin/program",
            "panel/bin/mimetype",
        ] {
            assert!(!has("panel", bad), "{bad}");
        }
    }

    #[test]
    fn an_extension_is_for_after_effects() {
        let load = |xml: Option<&str>, more: &str| {
            let manifest = format!(
                "schema_version = 1\n[plugin]\nid = \"com.example.t\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">={}\"\nname = \"T\"\n[[ae_extension]]\nid = \"t\"\nname = \"T\"\n{more}",
                bae_platform::VERSION
            );
            let mut files = MemorySource::new("t").with_file("bae-plugin.toml", manifest);
            if let Some(xml) = xml {
                files = files.with_file("panel/CSXS/manifest.xml", xml);
            }
            match Package::load(&files) {
                Ok(package) => {
                    let shelves = package.manifest.shelves();
                    assert!(matches!(shelves[..], [("ae-extension", _)]), "{shelves:?}");
                    String::new()
                }
                Err(diags) => format!("{diags:?}"),
            }
        };
        let folder = "folder = \"panel\"\n";
        assert_eq!(load(Some("<Host Name=\"AEFT\"/>"), folder), "");
        assert!(load(Some("<Host Name=\"PPRO\"/>"), folder).contains("not for After Effects"));
        assert!(load(None, folder).contains("panel/CSXS/manifest.xml"));
        assert!(load(None, "file = \"a.html\"\n").contains("needs its `folder`"));
        let above = "folder = \"../panel\"\n";
        assert!(!load(Some("AEFT"), above).is_empty());
    }
}
