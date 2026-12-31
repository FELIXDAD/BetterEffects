//! A local, ordinary project folder with an independent log. Only bindings
//! in our state directory can reconnect. Opening a downloaded project must
//! never let its contents pick a server to receive a user's edits.

use crate::document::Document;
use bae_sync::ClientId;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(serde::Serialize, serde::Deserialize)]
struct Binding {
    address: String,
    id: String,
    name: String,
    writable: bool,
    publish: bool,
}

impl Binding {
    fn path(&self, state: &Path) -> PathBuf {
        let hash = Sha256::digest(format!("{}\0{}", self.address, self.id));
        let name: String = self
            .name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let device = name.trim().to_ascii_uppercase();
        let name = if matches!(device.as_str(), "CON" | "NUL" | "AUX" | "PRN" | "")
            || (device.len() == 4 && (device.starts_with("COM") || device.starts_with("LPT")))
        {
            format!("_{name}")
        } else {
            name
        };
        state
            .join("servers")
            .join(format!("{hash:x}"))
            .join(format!("{name}.bae"))
    }
}

pub fn prepare(
    state: &Path,
    selected: bae_ui_collab::HubChoice,
    doc: &mut Document,
) -> anyhow::Result<PathBuf> {
    let binding = Binding {
        address: selected.address,
        id: selected.id,
        name: selected.name,
        writable: selected.writable,
        publish: selected.created,
    };
    let path = binding.path(state);
    let note = path.with_file_name("server.json");
    if selected.created {
        anyhow::ensure!(!path.try_exists()?, "A local copy already exists.");
    }
    if selected.upload {
        anyhow::ensure!(selected.created && binding.writable, "Read-only server");
    }
    let mut binding = binding;
    if path.try_exists()? {
        let saved: Binding = serde_json::from_slice(&std::fs::read(&note)?)?;
        anyhow::ensure!(saved.path(state) == path, "Invalid local copy");
        binding.publish = saved.publish;
    }
    bae_platform::settings::write_atomic(&note, &serde_json::to_vec(&binding)?)?;
    if selected.upload {
        doc.upload_copy(&path)?;
    } else if !path.try_exists()? {
        Document::new(None).save_as_folder(&path)?;
    }
    Ok(path)
}

pub fn reconnect(
    state: &Path,
    doc: &mut Document,
    client: &ClientId,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> anyhow::Result<bool> {
    let Some(path) = doc.location() else {
        return Ok(false);
    };
    if doc.sharing().is_some()
        || !path
            .strip_prefix(state)
            .is_ok_and(|p| p.starts_with("servers"))
    {
        return Ok(false);
    }
    let b: Binding = serde_json::from_slice(&std::fs::read(path.with_file_name("server.json"))?)?;
    anyhow::ensure!(b.path(state) == path, "Invalid local copy");
    doc.link_server(
        &b.address,
        &b.id,
        None,
        client.clone(),
        wake.clone(),
        Some(b.writable),
    );
    doc.mirror_hub(b.writable, !b.publish);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_ui_collab::HubChoice;

    #[test]
    fn only_a_private_copy_reconnects_and_read_only_survives_offline() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = Document::new(None);
        let selected = HubChoice {
            address: "127.0.0.1:1".into(),
            id: "film".into(),
            name: "../../电影".into(),
            writable: false,
            created: false,
            upload: false,
        };
        let path = prepare(root.path(), selected, &mut doc).unwrap();
        assert_eq!(
            path.strip_prefix(root.path()).unwrap().components().count(),
            3
        );
        doc.open(&path).unwrap();
        let client = ClientId::new("editor").unwrap();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        assert!(!reconnect(&root.path().join("elsewhere"), &mut doc, &client, &wake).unwrap());
        assert!(reconnect(root.path(), &mut doc, &client, &wake).unwrap());
        assert!(doc.read_only());
        doc.work_offline();
        assert!(doc.read_only());
        doc.stop_sharing();
    }

    #[test]
    fn clearing_caches_and_removing_a_recent_project_keep_its_local_log() {
        use crate::ui::clear_cache::{Purge, clear};
        let root = tempfile::tempdir().unwrap();
        let dirs = bae_platform::AppDirs::under_root(root.path());
        dirs.create_all().unwrap();
        let mut doc = Document::new(None);
        let path = prepare(
            &dirs.state,
            HubChoice {
                address: "127.0.0.1:1".into(),
                id: "local".into(),
                name: "Local".into(),
                writable: true,
                created: true,
                upload: true,
            },
            &mut doc,
        )
        .unwrap();
        let log = path.join("updates").join("local.log");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(&log, b"still here").unwrap();
        crate::recent::note(&dirs, &path);
        assert!(crate::recent::paths(&dirs).contains(&path));
        crate::recent::remove(&dirs, std::slice::from_ref(&path)).unwrap();
        assert!(!crate::recent::paths(&dirs).contains(&path));
        clear(
            Purge::All,
            &bae_app::Resources::new(),
            &Default::default(),
            Some(&dirs.cache),
        );
        assert_eq!(std::fs::read(log).unwrap(), b"still here");
        assert!(path.join("project.json").is_file());
    }

    #[test]
    fn upload_keeps_relative_media_online_without_publishing_its_original_folder() {
        use bae_model::{AuthorId, CommandRegistry, Project};
        let root = tempfile::tempdir().unwrap();
        bae_model::asset::keep_in(&root.path().join("footage-places"));
        let original = root.path().join("Source.bae");
        let mut source = Project::new();
        let mut commands = CommandRegistry::with_builtins();
        commands
            .register(bae_package::commands::SetAssetFiles)
            .unwrap();
        for (command, params) in [
            (
                "prim.create",
                serde_json::json!({"path":"/Card","prim_type":"Asset"}),
            ),
            (
                "asset.set_files",
                serde_json::json!({"assets":[{"path":"/Card","file":{
                    "relative":"card.png", "original":"/old-volume/private-folder/card.png","size":4
                }}]}),
            ),
        ] {
            commands
                .execute(&mut source.stage, &AuthorId::system(), command, params)
                .unwrap();
        }
        source.save_as_folder(&original).unwrap();
        let media = original.join("card.png");
        std::fs::write(&media, b"card").unwrap();
        let mut doc = Document::new(None);
        doc.open(&original).unwrap();
        let path = prepare(
            &root.path().join("state"),
            HubChoice {
                address: "127.0.0.1:1".into(),
                id: "film".into(),
                name: "Film".into(),
                writable: true,
                created: true,
                upload: true,
            },
            &mut doc,
        )
        .unwrap();
        // Reopening the project after a restart must recover the local link.
        bae_model::asset::keep_in(&root.path().join("footage-places"));
        let loaded = Document::load(&path).unwrap();
        let asset = loaded
            .project
            .stage
            .prim(&"/Card".parse().unwrap())
            .unwrap();
        let file = bae_model::AssetFile::from_prim(&asset).unwrap();
        let found = loaded.assets.locate_recorded(&file);
        assert_eq!(
            found.path().and_then(|p| p.canonicalize().ok()),
            Some(media.canonicalize().unwrap())
        );
        assert!(!path.join("card.png").exists());
        let recorded = asset
            .value(bae_model::asset::attrs::ORIGINAL)
            .unwrap()
            .as_str()
            .unwrap();
        assert!(!recorded.contains("private-folder"));
        assert!(!recorded.contains("Source.bae"));
        assert!(recorded.starts_with("local:"));
        assert!(file.relative.is_none());
        assert!(!file.on_uploader());
        bae_model::asset::keep_in(&root.path().join("other-places"));
        bae_model::asset::project_is_at(Some(bae_model::asset::Place::server()));
        let other = bae_model::AssetFile::from_prim(&asset).unwrap();
        assert!(other.on_uploader());
        assert_eq!(bae_model::asset::shown(&other.original), "card.png");
        bae_model::asset::project_is_at(None);
    }

    #[test]
    fn uploading_switches_to_a_copy_and_never_overwrites_the_source() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = Document::new(None);
        let original = root.path().join("original.bae");
        doc.save_as_folder(&original).unwrap();
        let before = std::fs::read(original.join("project.json")).unwrap();
        let selection = || HubChoice {
            address: "127.0.0.1:1".into(),
            id: "other".into(),
            name: "Film".into(),
            writable: true,
            created: true,
            upload: true,
        };
        let path = prepare(root.path(), selection(), &mut doc).unwrap();
        assert_ne!(original, path);
        assert_eq!(doc.location(), Some(path.as_path()));
        assert!(prepare(root.path(), selection(), &mut doc).is_err());
        assert_eq!(
            before,
            std::fs::read(original.join("project.json")).unwrap()
        );
    }
}
