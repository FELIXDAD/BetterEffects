//! What a plug-in could do, in the user's words, and their approval of it.

use bae_i18n::tr;
use bae_plugin::PluginManifest;
use bae_plugin::manifest::{EffectImplementation, ProjectAccess};
use bae_update::signature::to_hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::Repository;

/// How much a plug-in can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Effects the graphics card computes, presets, templates: nothing of it is a program.
    Content,
    /// A script: it does what BAE lets it do.
    Script,
    /// A program, or a script made for After Effects: it can do everything the user can.
    Native,
}

/// The key of what a script made for After Effects can do ([`Grant::key`]).
pub(crate) const AE_SCRIPT: &str = "ae_script";

/// The key of what an extension panel made for After Effects can do.
pub(crate) const AE_EXTENSION: &str = "ae_extension";

/// The key of what an effect plug-in made for After Effects can do.
pub(crate) const AE_PLUGIN: &str = "ae_plugin";

/// What of all that can do everything this BAE installs.
pub(crate) const INSTALLED: [&str; 3] = [AE_PLUGIN, AE_SCRIPT, AE_EXTENSION];

/// Whether there is a library in it, which BAE would load.
pub(crate) fn has_library(m: &PluginManifest) -> bool {
    let native = |i: &str| i == "native";
    m.native.is_some()
        || (m.effects.iter()).any(|e| e.implementation == EffectImplementation::Native)
        || (m.commands.iter()).any(|c| native(&c.implementation))
}

impl Level {
    pub fn of(manifest: &PluginManifest) -> Self {
        let m = manifest;
        if has_library(m) || MADE_FOR_AE.iter().any(|(_, _, has)| has(m)) {
            return Level::Native;
        }
        match m.script.is_some() || !m.commands.is_empty() || !m.automations.is_empty() {
            true => Level::Script,
            false => Level::Content,
        }
    }
}

/// One thing it could do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    /// As in the manifest: `project:write`, `network:https://api.example.com`.
    pub key: String,
    text: &'static str,
    what: String,
    /// Shown as such: it could do harm outside the project.
    pub serious: bool,
}

impl Grant {
    fn new(key: impl Into<String>, text: &'static str) -> Self {
        Self {
            key: key.into(),
            text,
            what: String::new(),
            serious: false,
        }
    }

    /// What `keys` stand for: those a catalog has of a version ([`Grant::key`]).
    pub fn of_keys(keys: &[String]) -> Vec<Self> {
        let mut asked = bae_plugin::manifest::Permissions {
            project: Some(ProjectAccess::None),
            ..Default::default()
        };
        let mut made_for_ae = Vec::new();
        for key in keys {
            made_for_ae.extend(MADE_FOR_AE.iter().filter(|(of, ..)| of == key));
            match key.split_once(':').unwrap_or((key, "")) {
                ("project", "write") => asked.project = Some(ProjectAccess::Write),
                ("project", "read") => asked.project = Some(ProjectAccess::Read),
                ("filesystem", scope) => asked.filesystem.push(scope.to_owned()),
                ("network", site) => asked.network.push(site.to_owned()),
                ("clipboard", how) => asked.clipboard = Some(how.to_owned()),
                ("render", _) => asked.render = true,
                ("process", _) => asked.process = true,
                ("gpu_native", _) => asked.gpu_native = true,
                _ => {}
            }
        }
        grants(&asked, &made_for_ae)
    }

    pub fn sentence(&self) -> String {
        tr(self.text).replace("{what}", &self.what)
    }
}

/// What has to be approved before it is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub level: Level,
    pub grants: Vec<Grant>,
    /// The approval: of this version with these files and these permissions, of nothing else.
    /// One that nobody looked at is approved from one repository.
    pub approval: String,
}

impl Ask {
    /// `None`: it carries no code, nobody has to be asked.
    pub fn of(
        manifest: &PluginManifest,
        fingerprint: &str,
        from: Option<&Repository>,
    ) -> Option<Self> {
        let level = Level::of(manifest);
        if level == Level::Content {
            return None;
        }
        let made_for_ae: Vec<_> = MADE_FOR_AE
            .iter()
            .filter(|(.., has)| has(manifest))
            .collect();
        let grants = grants(&manifest.permissions, &made_for_ae);
        let mut hasher = Sha256::new();
        let (id, version) = (&manifest.plugin.id, &manifest.plugin.version);
        hasher.update(format!("{id}\n{version}\n{fingerprint}\n"));
        for grant in &grants {
            hasher.update(format!("{}\n", grant.key));
        }
        if let Some(repository) = from {
            hasher.update(format!("{}\n", repository.key()));
        }
        let hash = to_hex(&hasher.finalize());
        Some(Self {
            level,
            grants,
            approval: format!("ap1-{}", &hash[..24]),
        })
    }
}

/// What of After Effects' has no list of what it needs: the key, what is said of it, and whether a
/// plug-in has it. Nobody can hold it to one.
type MadeForAe = (&'static str, &'static str, fn(&PluginManifest) -> bool);
const MADE_FOR_AE: [MadeForAe; 3] = [
    (
        AE_PLUGIN,
        "Run a program that nobody but its author can look into. It can do everything you can on this computer",
        |m| !m.ae_plugins.is_empty(),
    ),
    (
        AE_SCRIPT,
        "Read the files on this computer; if Preferences let scripts write files and use the network, also do that and start other programs",
        |m| !m.ae_scripts.is_empty(),
    ),
    (
        AE_EXTENSION,
        "Show a web page in a panel, which can connect to the internet and read the files on this computer; if Preferences let scripts write files, also do that and start other programs",
        |m| !m.ae_extensions.is_empty(),
    ),
];

/// Everything a manifest asks for. (That a script runs is said by [`Level`].)
fn grants(p: &bae_plugin::manifest::Permissions, made_for_ae: &[&MadeForAe]) -> Vec<Grant> {
    let mut all = Vec::new();
    let project = p.project.unwrap_or(ProjectAccess::Read);
    let project = match made_for_ae {
        [] => project,
        _ => ProjectAccess::Write,
    };
    all.push(match project {
        ProjectAccess::None => Grant::new("project:none", "See nothing of your project"),
        ProjectAccess::Read => Grant::new("project:read", "Read the open project"),
        ProjectAccess::Write => Grant::new(
            "project:write",
            "Read and change the open project (Undo takes it back)",
        ),
    });
    for (key, text, _) in made_for_ae {
        let mut grant = Grant::new(*key, text);
        grant.serious = true;
        all.push(grant);
    }
    for scope in &p.filesystem {
        let (how, place) = scope.split_once(':').unwrap_or(("read", scope));
        let reads = how == "read";
        let mut grant = Grant::new(
            format!("filesystem:{scope}"),
            match (place, reads) {
                ("project", true) => "Read the files in the project's folder",
                ("project", false) => "Write files into the project's folder",
                ("assets", _) => "Read the footage of the project",
                ("user-picked", true) => "Read files you choose for it",
                ("user-picked", false) => "Write files where you choose",
                // (Its own folder: nobody has to know.)
                ("plugin-data" | "plugin-cache", _) => continue,
                (_, true) => "Read every file on this computer",
                (_, false) => "Write and delete files anywhere on this computer",
            },
        );
        grant.serious = !["project", "assets", "user-picked"].contains(&place);
        all.push(grant);
    }
    for site in &p.network {
        let mut grant = Grant::new(
            format!("network:{site}"),
            "Connect to {what} and send data there",
        );
        grant.what = site.trim_start_matches("https://").to_owned();
        grant.serious = true;
        all.push(grant);
    }
    match p.clipboard.as_deref() {
        None | Some("none") => {}
        Some(how) => all.push(Grant::new(
            format!("clipboard:{how}"),
            match how {
                "read" => "Read the clipboard",
                "write" => "Put something on the clipboard",
                _ => "Read and change the clipboard",
            },
        )),
    }
    if p.render {
        all.push(Grant::new("render", "Render frames of the project"));
    }
    for (asked, key, text) in [
        (
            p.process,
            "process",
            "Start other programs on this computer: they can do everything you can",
        ),
        (
            p.gpu_native,
            "gpu_native",
            "Use the graphics card directly, past BAE",
        ),
    ] {
        if asked {
            let mut grant = Grant::new(key, text);
            grant.serious = true;
            all.push(grant);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(more: &str) -> PluginManifest {
        let text = format!(
            "schema_version = 1\n[plugin]\nid = \"org.test.ask\"\nversion = \"1.0.0\"\napi = \"1.0\"\nname = \"Ask\"\n{more}"
        );
        PluginManifest::parse(&text).unwrap()
    }

    #[test]
    fn only_code_is_asked_for() {
        let preset = manifest("[[preset]]\nid = \"a\"\nname = \"A\"\nfile = \"a.baepreset\"");
        assert_eq!(Level::of(&preset), Level::Content);
        assert_eq!(Ask::of(&preset, "f", None), None);
        let native = manifest("[native.libraries]\nmacos-aarch64 = \"a.dylib\"");
        assert_eq!(Ask::of(&native, "f", None).unwrap().level, Level::Native);
        assert!(has_library(&native));

        // What After Effects runs asks for all of it, whatever its author says.
        let script = manifest("[[ae_script]]\nid = \"a\"\nname = \"A\"\nfile = \"a.jsx\"");
        let ask = Ask::of(&script, "f", None).unwrap();
        assert!(ask.level == Level::Native && !has_library(&script));
        let keys: Vec<String> = ask.grants.iter().map(|g| g.key.clone()).collect();
        assert_eq!(keys, ["project:write", AE_SCRIPT]);
        assert_eq!(Grant::of_keys(&keys), ask.grants);
        let panel = manifest("[[ae_extension]]\nid = \"a\"\nname = \"A\"\nfolder = \"panel\"");
        let ask = Ask::of(&panel, "f", None).unwrap();
        assert!(ask.level == Level::Native && !has_library(&panel));
        let keys: Vec<String> = ask.grants.iter().map(|g| g.key.clone()).collect();
        assert_eq!(keys, ["project:write", AE_EXTENSION]);
        let plugin = "[[ae_plugin]]\nid = \"a\"\nname = \"A\"\nwindows = \"win\"";
        let ask = Ask::of(&manifest(plugin), "f", None).unwrap();
        let keys: Vec<String> = ask.grants.iter().map(|g| g.key.clone()).collect();
        assert_eq!(keys, ["project:write", AE_PLUGIN]);
        assert!(ask.level == Level::Native && ask.grants[1].serious);
    }

    #[test]
    fn an_approval_is_for_these_files_and_permissions() {
        const SCRIPT: &str = "[script]\nentry = \"main.js\"\n";
        let ask = |more: &str, files: &str| {
            Ask::of(&manifest(&format!("{SCRIPT}{more}")), files, None).unwrap()
        };
        let from = |repository: &str| {
            let repository = Repository::parse(repository);
            Ask::of(&manifest(SCRIPT), "f", repository.as_ref()).unwrap()
        };
        assert_ne!(from("a/b").approval, ask("", "f").approval);
        assert_ne!(from("a/b").approval, from("c/b").approval);
        assert_eq!(from("a/b").approval, from("A/B").approval);
        let reads = ask("", "f");
        assert_eq!(reads.grants[0].key, "project:read");
        assert_eq!(reads.approval, ask("", "f").approval);
        assert_ne!(reads.approval, ask("", "g").approval);
        let more = ask(
            "[permissions]\nproject = \"write\"\nfilesystem = [\"write:plugin-data\", \"write:any\"]\nnetwork = [\"https://api.example.com\"]\nprocess = true",
            "f",
        );
        assert_ne!(reads.approval, more.approval);
        let keys: Vec<_> = more.grants.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "project:write",
                "filesystem:write:any",
                "network:https://api.example.com",
                "process"
            ]
        );
        assert!(more.grants[2].sentence().contains("api.example.com"));
        assert!(more.grants[1..].iter().all(|g| g.serious) && !more.grants[0].serious);
        // The catalog has only the keys.
        let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
        assert_eq!(Grant::of_keys(&keys), more.grants);
    }
}
