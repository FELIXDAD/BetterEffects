//! OpenFX bundle discovery and the subset of the existing image runner protocol
//! used by an OFX helper. No platform loader, UI, GPU or foreign ABI here.
use bae_aex_host::ipc::{EffectInfo, Frame, FrameTime, OtherFrame, PreRendered};
use bae_aex_host::params::ParamValue;
use bae_ipc::shm::ShmSpec;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const CATEGORY: &str = "OpenFX";
pub const RUNNER: &str = if cfg!(windows) {
    "bae-aex-runner.exe"
} else if cfg!(target_os = "macos") {
    "bae-aex-runner"
} else {
    "bae-ofx-runner"
};
pub const ARCH: &str = if cfg!(all(windows, target_arch = "aarch64")) {
    "Win-arm64"
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    "Linux-aarch64"
} else if cfg!(windows) {
    "Win64"
} else if cfg!(target_os = "macos") {
    "MacOS"
} else {
    "Linux-x86-64"
};

pub fn roots() -> Vec<PathBuf> {
    let extra = std::env::var_os("OFX_PLUGIN_PATH").unwrap_or_default();
    // The macOS packaging spec uses semicolons. HostSupport also accepts colons.
    #[cfg(target_os = "macos")]
    let extra = {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = extra.into_vec();
        for b in &mut bytes {
            if *b == b';' {
                *b = b':';
            }
        }
        std::ffi::OsString::from_vec(bytes)
    };
    let mut roots: Vec<_> = std::env::split_paths(&extra)
        .filter(|p| p.is_absolute())
        .collect();
    if cfg!(windows) {
        if let Some(common) = std::env::var_os("CommonProgramFiles") {
            roots.push(PathBuf::from(common).join("OFX/Plugins"));
        }
        roots.push(PathBuf::from(r"C:\Program Files\Common Files\OFX\Plugins"));
    } else {
        roots.push(PathBuf::from(if cfg!(target_os = "macos") {
            "/Library/OFX/Plugins"
        } else {
            "/usr/OFX/Plugins"
        }));
    }
    roots
}

/// Follow aliases once and never descend through the resources inside a bundle.
pub fn discover(roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for root in roots {
        let mut todo = vec![root.clone()];
        while let Some(dir) = todo.pop() {
            if dir
                .file_name()
                .is_some_and(|s| s.as_encoded_bytes().starts_with(b"@"))
            {
                continue;
            }
            let Ok(key) = dir.canonicalize() else {
                continue;
            };
            if !seen.insert(key) {
                continue;
            }
            if let Some(name) = dir
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".ofx.bundle"))
            {
                let file = dir.join("Contents").join(ARCH).join(format!("{name}.ofx"));
                if file.is_file() {
                    let sub = dir
                        .parent()
                        .and_then(|p| p.strip_prefix(root).ok())
                        .unwrap_or(Path::new(""));
                    found.push((file, sub.to_string_lossy().replace('\\', "/")));
                }
                continue;
            }
            if let Ok(files) = dir.read_dir() {
                let mut dirs: Vec<_> = files
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                dirs.sort_unstable();
                todo.extend(dirs.into_iter().rev());
            }
        }
    }
    found
}

// Stable across machines, label translations, parameter reordering and insertions.
// The descriptor is rejected on a collision rather than binding to another control.
pub fn disk_id(name: &str) -> u32 {
    name.bytes()
        .fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        })
        .max(1)
}
pub fn identity(id: &str, major: u32, context: &str) -> String {
    let id = id.replace('%', "%25").replace('/', "%2F");
    format!("ofx/{id}/{major}/{context}")
}

#[derive(Deserialize)]
pub enum Request {
    DeviceFrame(bae_ipc::shm::DeviceFrame),
    Describe {
        plugin: PathBuf,
    },
    Load {
        plugin: PathBuf,
        effect: u32,
    },
    Dialog {
        plugin: PathBuf,
        effect: u32,
        dialog: Box<Edit>,
    },
    Bounds(Sample),
    Render(Sample),
    Forget {
        instance: u64,
    },
    Unmap,
}
#[derive(Deserialize)]
pub struct Edit {
    pub action: bae_aex_host::ipc::DialogAction,
    pub instance: u64,
    pub at: FrameTime,
    pub layer: bae_aex_host::ipc::LayerInfo,
    pub values: Vec<ParamValue>,
    pub controls: bae_aex_host::ipc::ParamControls,
    pub context: Context,
}

#[derive(Deserialize)]
pub struct Context {
    #[serde(default)]
    pub native_rgba: bool,
    #[serde(default)]
    pub animation: bae_aex_host::ipc::Animation,
}

#[derive(Deserialize)]
pub struct Sample {
    pub context: Context,
    pub instance: u64,
    pub at: FrameTime,
    pub values: Vec<ParamValue>,
    pub frame: Frame,
    #[serde(default)]
    pub others: Vec<OtherFrame>,
    pub shm: Option<ShmSpec>,
    #[serde(default)]
    pub cancellable: bool,
}
#[derive(Serialize)]
pub enum Reply {
    Described(Vec<Result<EffectInfo, String>>),
    Loaded(Box<EffectInfo>),
    Dialog(Box<bae_aex_host::ipc::DialogResult>),
    Bounds(PreRendered),
    Rendered,
    RenderedAsking(Vec<f64>, Vec<bae_aex_host::ipc::SoundAsk>, Vec<f64>),
    Cancelled,
    Failed(String),
    Done,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundles_have_platform_code_and_ignore_disabled_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut installed = Vec::new();
        for group in ["Colour/Tools", "@Ignore", "Disabled/@More", "Other"] {
            let code = root.join(group).join("Gain.ofx.bundle/Contents");
            let bin = code.join(if group == "Other" {
                "Unavailable"
            } else {
                ARCH
            });
            std::fs::create_dir_all(&bin).unwrap();
            let plugin = bin.join("Gain.ofx");
            std::fs::write(&plugin, b"fixture").unwrap();
            if group == "Colour/Tools" {
                installed.push((plugin, group.to_owned()));
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root, root.join("Loop")).unwrap();
        assert_eq!(discover(&[root.to_owned(), root.to_owned()]), installed);
    }

    #[test]
    fn identities_avoid_legacy_truncation_and_ambiguous_slashes() {
        let a = identity("org.test.a.very.long.plugin.identifier/alpha", 2, "Filter");
        assert_eq!(bae_model::effect::registered_name(&a), a);
        assert_ne!(
            a,
            identity(
                "org.test.a.very.long.plugin.identifier%2Falpha",
                2,
                "Filter"
            )
        );
        assert_ne!(disk_id("gain"), disk_id("Gain"));
    }
}
