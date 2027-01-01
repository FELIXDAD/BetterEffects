//! Installed data is a read-only overlay. Only a package change replaces the snapshot.
use crate::{
    Keymap, WorkspacePreset,
    dock::{Layout, Node},
    workbench::shortcuts::presets::PresetFile,
};
use bae_app::{Owner, Registry};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

pub type Payload = Arc<dyn std::any::Any + Send + Sync>;

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub category: String,
    pub path: PathBuf,
    pub payload: Payload,
}

pub const PREFIX: &str = "data:";
static INSTALLED: OnceLock<RwLock<Arc<[Entry]>>> = OnceLock::new();

pub fn installed() -> Arc<[Entry]> {
    INSTALLED
        .get()
        .map(|list| list.read().unwrap().clone())
        .unwrap_or_default()
}

pub fn json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

pub fn workspace(bytes: &[u8]) -> Result<Payload, String> {
    fn valid(node: &Node) -> bool {
        match node {
            Node::Frame(f) => {
                !f.tabs.is_empty()
                    && f.active < f.tabs.len()
                    && f.tabs.iter().all(|p| !p.0.is_empty())
            }
            Node::Split {
                children, sizes, ..
            } => {
                (2..=64).contains(&children.len())
                    && children.len() == sizes.len()
                    && sizes.iter().all(|s| s.is_finite() && *s > 0.)
                    && children.iter().all(valid)
            }
        }
    }
    let layout: Layout = json(bytes)?;
    let panels = layout.panel_ids();
    if !valid(&layout.root)
        || panels.len() > 128
        || !layout.floating.is_empty()
        || !layout.closed.is_empty()
        || panels
            .iter()
            .enumerate()
            .any(|(i, p)| panels[..i].contains(p))
    {
        return Err("invalid or duplicate dock panels".into());
    }
    Ok(Arc::new(layout))
}

pub fn keymap(bytes: &[u8]) -> Result<Payload, String> {
    let f: PresetFile = json(bytes)?;
    if f.kind != "bae-keyboard-shortcuts"
        || f.version != 1
        || f.keymap != "ae"
        || f.changes.is_empty()
        || f.changes
            .add
            .iter()
            .any(|b| b.action.trim().is_empty() || !b.params.is_null())
    {
        return Err("expected an AE keyboard preset with plain actions".into());
    }
    Ok(Arc::new(f.changes))
}

pub fn install(entries: Arc<[Entry]>, spaces: &Registry<WorkspacePreset>, maps: &Registry<Keymap>) {
    if entries.is_empty() && INSTALLED.get().is_none() {
        return;
    }
    let list = INSTALLED.get_or_init(RwLock::default);
    let old = std::mem::replace(&mut *list.write().unwrap(), entries.clone());
    let owner = Owner::plugin("bae.data");
    if old
        .iter()
        .chain(entries.iter())
        .any(|d| d.kind == "workspace")
    {
        spaces.batch(|tx| {
            tx.unregister_owner(&owner);
            for item in entries.iter() {
                if let Some(layout) = item.payload.downcast_ref::<Layout>() {
                    let preset =
                        WorkspacePreset::new(&item.name, "ae", layout.root.clone()).order(1000);
                    let _ = tx.register(owner.clone(), item.id.as_str(), preset);
                }
            }
        });
    }
    if old.iter().chain(entries.iter()).any(|d| d.kind == "keymap")
        && let Some(base) = maps.get("ae")
    {
        maps.batch(|tx| {
            tx.unregister_owner(&owner);
            for item in entries.iter() {
                if let Some(changes) = item.payload.downcast_ref::<crate::KeymapOverrides>() {
                    let mut keys = base.with_overrides(changes);
                    keys.title = item.name.clone();
                    let _ = tx.register(owner.clone(), item.id.as_str(), keys);
                }
            }
        });
    }
}
