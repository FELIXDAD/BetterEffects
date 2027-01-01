//! Validate a whole product in fresh runner processes before changing a
//! single live registration. Never copy or modify the vendor's files.

use super::super::{Describe, OFF, OWNER, Prepared, describer, prepare};
use super::*;
use crate::{effect::AexEffect, learned::Learned};
use bae_app::Owner;
use bae_plugin::{AppEffectRegistries, Notices};

impl crate::Again {
    pub fn apply_versions(&self, ids: &BTreeSet<String>) {
        self.while_scanning(|| {
            let installer = Installer {
                known: &self.known,
                registries: &self.registries,
                runner: &self.runner,
                notices: &self.notices,
                describe: describer(&self.runner, false),
                learned: Arc::new(Learned::load(self.dirs.cache.join("aex-learned.json"))),
            };
            for id in ids {
                installer.apply(id, |folders, paths| scan_if(folders, |p| paths.contains(p)));
            }
        });
    }
}

pub(super) struct Installer<'a> {
    pub(super) known: &'a Known,
    pub(super) registries: &'a AppEffectRegistries,
    pub(super) runner: &'a Path,
    pub(super) notices: &'a Notices,
    pub(super) describe: Describe,
    pub(super) learned: Arc<Learned>,
}

impl Installer<'_> {
    pub(super) fn apply(
        &self,
        id: &str,
        scan: impl FnOnce(&[PathBuf], &BTreeSet<PathBuf>) -> Found,
    ) {
        let index = &self.known.products;
        let files = index.files.lock();
        let (Some(row), Some(edit), Some(version)) = (
            files.rows.get(id),
            files.edits.get(id),
            files.pending.get(id),
        ) else {
            return;
        };
        let paths = row
            .files
            .iter()
            .chain(edit.files.keys())
            .filter(|p| files.stamps.contains_key(*p))
            .cloned()
            .collect();
        let (row, version, folders) = (row.clone(), version.clone(), files.folders.clone());
        drop(files);
        let found = scan(&folders, &paths);
        if let Err(why) = self.replace(row, version, paths, found) {
            index
                .files
                .lock()
                .broken
                .insert(id.into(), updates::failure(&why));
        }
    }

    fn replace(
        &self,
        mut row: Product,
        version: String,
        paths: BTreeSet<PathBuf>,
        found: Found,
    ) -> Result<(), String> {
        let missing = || bae_aex_host::scan::NO_EFFECT.to_owned();
        if let Some(bad) = found.skipped.iter().find(|f| paths.contains(&f.path)) {
            return Err(bad.why.clone());
        }
        let mut descriptions = BTreeMap::new();
        for path in &paths {
            if !found.effects.iter().any(|i| i.path == *path) {
                return Err(missing());
            }
            // The normal describer starts an isolated runner for each file.
            let info = (self.describe)(path, true).map_err(|e| e.to_string())?;
            descriptions.insert(path, info);
        }
        let old: BTreeSet<_> = row.effects.iter().map(|(key, _)| key.clone()).collect();
        let mut staged = Vec::new();
        let mut ids = BTreeSet::new();
        let off = OFF.lock().clone();
        for item in &found.effects {
            let name = item.descriptor.match_name.as_str();
            let results = descriptions.get(&item.path).ok_or_else(missing)?;
            let info = results
                .get(item.effect as usize)
                .or_else(|| results.first().filter(|r| r.is_err()))
                .ok_or_else(missing)?
                .as_ref()
                .map_err(Clone::clone)?;
            if !info.match_name.is_empty() && info.match_name != name {
                return Err(missing());
            }
            let Some(entry) = prepare(
                self.registries,
                self.notices,
                self.runner,
                item,
                info,
                &self.learned,
                &off,
            )?
            else {
                continue;
            };
            // Registry transactions validate ids on write. Do it for all
            // members first, before publishing any replacements or removals.
            if entry.id.is_empty()
                || entry
                    .id
                    .contains(|c: char| c.is_control() || c.is_whitespace())
                || !ids.insert(entry.id.clone())
                || (!old.contains(name) && self.known.effects.lock().contains_key(name))
            {
                return Err(format!("Invalid or duplicate effect identifier {name}"));
            }
            staged.push((item, entry));
        }
        if staged.is_empty() {
            return Err(missing());
        }
        let index = &self.known.products;
        index.wait_idle();
        {
            let files = index.files.lock();
            if paths
                .iter()
                .any(|p| files.stamps.get(p).is_none_or(|f| f.changed(p)))
            {
                return Err("The plug-in changed during the update.".into());
            }
        }
        if let Some(list) = &index.list
            && !list.prefer(None, &BTreeSet::from([row.id.clone()]))
        {
            return Err("The plug-in preference could not be saved.".into());
        }
        index.wait_idle();
        self.commit(&old, &staged)?;
        crate::stay::unload(&row.files);

        row.effects.clear();
        row.from_market = false;
        row.version = version;
        row.problem.clear();
        row.files = paths.into_iter().collect();
        let mut files = index.files.lock();
        let mut known = self.known.effects.lock();
        for key in old {
            known.remove(&key);
            files.held.remove(&key);
            files.versions.remove(&key);
        }
        for (item, _) in staged {
            let d = &item.descriptor;
            let name = d.match_name.as_str().to_owned();
            let stamp = files.stamps[&item.path].at;
            known.insert(name.clone(), (item.path.clone(), item.effect, stamp));
            files.versions.insert(name.clone(), d.version);
            row.effects.push((name, d.name.clone()));
        }
        files.pending.remove(&row.id);
        files.broken.remove(&row.id);
        files.edits.remove(&row.id);
        files.rows.insert(row.id.clone(), row);
        Ok(())
    }

    fn commit(
        &self,
        old: &BTreeSet<String>,
        staged: &[(&Installed, Prepared)],
    ) -> Result<(), String> {
        let _off = OFF.lock();
        let gone: Vec<_> = old
            .iter()
            .filter(|name| {
                !staged
                    .iter()
                    .any(|(i, _)| i.descriptor.match_name.as_str() == name.as_str())
            })
            .map(|name| registry_id(name))
            .collect();
        let registries = self.registries;
        let owner = Owner::plugin(OWNER);
        // As at startup, project readers can use a definition immediately.
        registries.effects.batch(|tx| {
            for id in &gone {
                tx.unregister(id);
            }
            for (_, entry) in staged {
                tx.replace(owner.clone(), entry.id.as_str(), entry.effect.clone())
                    .map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(())
        })?;
        AexEffect::retire(registries, old);
        for (_, entry) in staged {
            AexEffect::track(&entry.effect);
        }
        registries.definitions.batch(|tx| {
            for id in &gone {
                tx.unregister(id);
            }
            for (_, entry) in staged {
                tx.replace(owner.clone(), entry.id.as_str(), entry.def.clone())
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        })
    }
}
