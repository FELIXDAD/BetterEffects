//! Resolve a joined project's local requirements without writing commands,
//! copying footage, or publishing local file locations to collaborators.
use crate::document::Document;
use bae_app::Resources;
use bae_model::{
    PrimType, Stage,
    asset::{self, AssetResolver},
};
use bae_platform::{AppDirs, connections::Place};
use bae_ui_collab::{
    HubLogin,
    setup::{Installation, Missing, Report, Setup},
};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering};

pub fn for_join(resources: &Resources, document: &Document) -> Option<Setup> {
    let sharing = document.sharing()?;
    let peer = sharing.peer.clone()?;
    let media = Arc::downgrade(sharing.team_media.as_ref()?);
    let dirs = resources.get::<AppDirs>()?.clone();
    let login = resources.get::<Arc<HubLogin>>()?.clone();
    let market = resources.get::<Arc<bae_ui_market::Service>>().cloned();
    let catalog = market.clone();
    let status = market.clone();
    let project = sharing.place.name();
    Some(Setup {
        project: project.clone(),
        read_only: document.read_only(),
        folder: Box::new(|| rfd::FileDialog::new().pick_folder()),
        status: Box::new(move |name| {
            let Some(service) = &status else {
                return Installation::Unlisted;
            };
            let state = service.state();
            let Some(id) = state
                .catalog
                .as_deref()
                .and_then(|cat| unique_match(cat, name))
            else {
                return Installation::Unlisted;
            };
            if state.jobs.contains_key(&id) {
                Installation::Installing
            } else if state.failed.contains_key(&id) {
                Installation::Failed(id)
            } else if state.installed(&id).is_some() {
                Installation::Installed
            } else {
                Installation::Available(id)
            }
        }),
        install: Box::new(move |id| {
            if let Some(service) = &market {
                let allowed = {
                    let state = service.state();
                    state
                        .catalog
                        .as_ref()
                        .and_then(|cat| cat.get(id))
                        .is_some_and(installable)
                        && !state.jobs.contains_key(id)
                        && state.installed(id).is_none()
                };
                if allowed {
                    service.install(id);
                }
            }
        }),
        scan: Arc::new(move |stage, folder| {
            let team = login.setup_team(
                dirs.clone(),
                Place::Secure(peer.clone()),
                project.clone(),
                folder,
            )?;
            let mut report = Report {
                version: peer.version.clone(),
                version_action: peer.version.as_deref().and_then(|number| {
                    use bae_update::Version;
                    let release = Version::parse(number)?;
                    let local = Version::parse(bae_platform::VERSION)?;
                    (number == release.to_string() && release != local).then_some(
                        if release > local {
                            "Update"
                        } else {
                            "Release Page"
                        },
                    )
                }),
                team: Some(team.name),
                ..Default::default()
            };
            let inventory = bae_package::collect::collect(stage, &Default::default());
            for font in inventory.fonts {
                if !font.name.is_empty()
                    && bae_text::ask_fonts(|fonts| {
                        matches!(fonts.resolve(&font.name), bae_text::FontMatch::Found(_))
                            .then_some(())
                    })
                    .is_none()
                {
                    // The current market has no font package kind.
                    report.fonts.push(Missing { name: font.name });
                }
            }
            if let Some(effects) = bae_effects::registries::global() {
                let mut missing = BTreeSet::new();
                for path in stage.traverse() {
                    if let Some(p) = stage.prim(&path)
                        && p.is_a(&PrimType::EFFECT)
                        && let Some(name) = p.value("match_name").and_then(|v| v.as_str())
                        && !name.is_empty()
                        && effects.def(name).is_none()
                        && bae_model::effect::left_out(name).is_none()
                    {
                        missing.insert(name.to_owned());
                    }
                }
                if !missing.is_empty()
                    && let Some(service) = &catalog
                {
                    service.shown();
                }
                report.plugins = missing.into_iter().map(|name| Missing { name }).collect();
            }
            let mut files = inventory
                .assets
                .into_iter()
                .filter_map(|entry| {
                    let mut file = entry.file?;
                    // Recheck the project reference, not a match from an earlier scan.
                    let prim = stage.prim(&entry.path)?;
                    let original = prim.value(asset::attrs::ORIGINAL)?.as_str()?;
                    file.original = original.to_owned();
                    Some((entry.path, file))
                })
                .collect::<Vec<_>>();
            files.sort_by(|a, b| a.1.original.cmp(&b.1.original));
            files.dedup_by(|a, b| {
                a.1.original == b.1.original && a.1.size == b.1.size && a.1.hash == b.1.hash
            });
            let root = team
                .media_root
                .as_deref()
                .filter(|p| p.is_absolute())
                .and_then(|p| p.canonicalize().ok());
            let found = root
                .as_ref()
                .map(|dir| {
                    AssetResolver::new(None, vec![]).search_under(
                        dir,
                        files.iter().map(|(p, f)| (p, f)),
                        || media.strong_count() == 0,
                    )
                })
                .unwrap_or_default();
            let mut matches = HashMap::new();
            for (p, file) in files {
                // Check paths this computer already knows. Never stat a
                // network path supplied by another user during setup.
                if let std::borrow::Cow::Owned(local) = asset::recorded(&file.original)
                    && std::fs::metadata(local).is_ok_and(|m| m.is_file() && m.len() == file.size)
                {
                    continue;
                }
                if let Some(root) = &root
                    && let Some(candidates) = found.get(&p)
                    && let Some(chosen) = best_match(
                        root,
                        file.relative.as_deref().unwrap_or(&file.original),
                        candidates,
                    )
                {
                    matches.insert(file.original, asset::to_slash(&chosen));
                } else {
                    report.bytes = report.bytes.saturating_add(file.size);
                    report.footage.push(file.file_name().to_owned());
                }
            }
            media.upgrade()?.replace(matches);
            report.bytes_per_second = peer.bytes_per_second.load(Ordering::Relaxed);
            Some(report)
        }),
    })
}

fn installable(listing: &bae_market::Listing) -> bool {
    listing.kind == bae_market::catalog::Kind::Effect
        && listing.site.is_none()
        && !listing.sealed
        && listing.newest().is_some()
        && matches!(
            listing.license.as_str(),
            "Apache-2.0"
                | "MIT"
                | "ISC"
                | "BSD-2-Clause"
                | "BSD-3-Clause"
                | "MPL-2.0"
                | "GPL-2.0-only"
                | "GPL-2.0-or-later"
                | "GPL-3.0-only"
                | "GPL-3.0-or-later"
                | "CC0-1.0"
                | "Unlicense"
        )
}

fn unique_match(catalog: &bae_market::Catalog, name: &str) -> Option<String> {
    let mut choices = catalog.plugins.iter().filter(|p| {
        installable(p) && (p.id == name || p.name.of("en") == Some(name) || p.name.get() == name)
    });
    let choice = choices.next()?;
    choices.next().is_none().then(|| choice.id.clone())
}

/// The resolver has already checked size and any recorded hash. Keep the
/// longest matching subdirectory suffix. Ties require user intervention.
fn best_match(root: &Path, original: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    let mut best = None;
    let mut longest = 0;
    for candidate in candidates {
        let path = candidate.canonicalize().ok()?;
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let suffix = asset::to_slash(relative);
        let count = original
            .rsplit('/')
            .zip(suffix.rsplit('/'))
            .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
            .count();
        if count > longest {
            longest = count;
            best = Some(path);
        } else if count == longest {
            best = None;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn team_folder_respects_relative_structure_and_ambiguous_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let paths = ["A", "B"].map(|dir| {
            let path = root.join(dir).join("shot.mov");
            std::fs::create_dir(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"fixture").unwrap();
            path
        });
        assert_eq!(
            best_match(&root, "C:/film/B/shot.mov", &paths).as_ref(),
            Some(&paths[1])
        );
        assert!(best_match(&root, "shot.mov", &paths).is_none());
        assert!(best_match(&root.join("A"), "B/shot.mov", &paths[1..]).is_none());
    }
}
