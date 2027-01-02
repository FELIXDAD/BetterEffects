//! Verify a candidate before publishing it. The model never looks up an
//! original to satisfy an archive entry. The application supplies the renderer.
use super::*;
use bae_model::asset::{hash_file_cancellable, hash_reader};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

pub trait FrameCheck: Send + Sync {
    fn check(
        &self,
        source: &PackSource<'_>,
        packed: &PackSource<'_>,
        comps: &[PrimPath],
    ) -> Result<(), PackageError>;
}

static CHECK: RwLock<Option<Arc<dyn FrameCheck>>> = RwLock::new(None);
pub fn install_frame_check(check: Arc<dyn FrameCheck>) {
    *CHECK.write().unwrap() = Some(check);
}

fn mismatch(name: &str) -> PackageError {
    PackageError::Unsupported(format!("Package verification failed: {name}"))
}

impl Plan {
    pub(super) fn verify(
        &self,
        source: &PackSource<'_>,
        path: &Path,
        assets: &[bae_model::BaezAsset],
        folder: Option<&Path>,
    ) -> Result<Duration, PackageError> {
        let start = Instant::now();
        let package = PackageReader::open(path)?;
        let cancelled = || source.check().is_err();
        let mut prepared = assets.iter();
        for f in self.packed_files() {
            source.check()?;
            let in_archive = folder.is_none() || f.name.starts_with(FONTS_DIR);
            let hash = |p: &Path| hash_file_cancellable(p, cancelled).map_err(io_err(p));
            let (before, after, len) = if in_archive {
                let src = &prepared.next().ok_or_else(|| mismatch(&f.name))?.source;
                let entry = package.entry(&f.name).ok_or_else(|| mismatch(&f.name))?;
                let after = hash_reader(&mut package.open_entry(&f.name)?, &cancelled)
                    .map_err(io_err(path))?;
                (hash(src)?, after, entry.size)
            } else {
                let dest = folder.unwrap().join(&f.name);
                let before = match &f.source {
                    FileSource::Disk(src) => hash(src)?,
                    FileSource::Packaged(key) => hash_reader(
                        &mut self.locator.package().unwrap().open_entry(key)?,
                        &cancelled,
                    )
                    .map_err(io_err(path))?,
                };
                (
                    before,
                    hash(&dest)?,
                    fs::metadata(&dest).map_err(io_err(&dest))?.len(),
                )
            };
            if before != after || len != f.size {
                return Err(mismatch(&f.name));
            }
        }
        let elapsed = start.elapsed();
        let packed = if folder.is_some() {
            Project::open(path)?
        } else {
            Project::open_isolated(path, None)?
        };
        let check = CHECK.read().unwrap().clone();
        let test = |plan: &Plan,
                    original: &PackSource<'_>,
                    out: &Project,
                    from: &str|
         -> Result<(), PackageError> {
            for item in &plan.items {
                if let Some(expected) = &item.packaged_as {
                    let file = out
                        .stage
                        .prim(&item.entry.path)
                        .and_then(|v| AssetFile::from_prim(&v));
                    if file.and_then(|f| f.relative) != Some(format!("{from}{expected}")) {
                        return Err(mismatch(expected));
                    }
                }
            }
            if let Some(check) = &check
                && folder.is_none()
            {
                let packed = PackSource {
                    location: Some(path),
                    ..PackSource::project(out)
                };
                check.check(original, &packed, &plan.inventory.comps)?;
            }
            Ok(())
        };
        test(
            self,
            source,
            &packed,
            if folder.is_some() { BESIDE } else { "" },
        )?;
        for LinkedProject {
            file: index,
            origin,
            project: child,
            plan,
        } in &self.children
        {
            source.check()?;
            let key = &self.files[*index].name;
            let (out, from) = if let Some(dir) = folder {
                (Project::open(dir.join(key))?, links::prefix(key))
            } else {
                (Project::open_isolated(path, Some(key))?, String::new())
            };
            // Children were scanned without attachments. Restore their
            // reference context for the source side of the comparison too.
            let location = child
                .location()
                .or_else(|| plan.locator.package().map(|p| p.path()));
            let loaded = if check.is_some()
                && folder.is_none()
                && !plan.inventory.external_projects.is_empty()
            {
                match origin {
                    FileSource::Disk(p) => Some(Project::open(p)?),
                    FileSource::Packaged(k) => Some(Project::open_isolated(
                        location.ok_or_else(|| mismatch(key))?,
                        Some(k),
                    )?),
                }
            } else {
                None
            };
            let original = PackSource {
                location,
                cancel: source.cancel,
                ..PackSource::project(loaded.as_ref().unwrap_or(child))
            };
            test(plan, &original, &out, &from).map_err(|e| match e {
                PackageError::Unsupported(reason) => mismatch(&format!("{key} — {reason}")),
                e => e,
            })?;
        }
        Ok(elapsed)
    }
}
