//! Keep renderer discovery independent of reader and menu selection.
use super::{Artisan, BTreeMap, CRASHES_BEFORE_GIVING_UP, Known, OnceLock, Path, PathBuf, Runner};

/// Renderers found by the general plug-in scan, including colliding names.
#[derive(Default)]
pub struct Renderers(Vec<(PathBuf, Artisan)>);

impl Renderers {
    /// Open a renderer-owned dialog in a fresh process, only on explicit
    /// user action. The caller commits the returned bytes with the settings.
    pub fn dialog(
        &self,
        key: &str,
        about: bool,
        flat: bae_model::Bytes,
    ) -> Result<Option<Vec<u8>>, String> {
        let (plugin, renderer) = self
            .resolve(key, false)
            .or_else(|| self.interactive(key))
            .ok_or_else(|| key.to_owned())?;
        let exe = crate::runner_exe().ok_or_else(|| crate::no_runner().why)?;
        let edit = || {
            let mut runner = Runner::start_for_user(&exe, plugin)?;
            runner.open_artisan(plugin, renderer, flat)?;
            runner.artisan_dialog(about)
        };
        edit().map_err(|why| format!("{} · {why}", renderer.name))
    }

    /// Each description is tied to the file BAE scanned.
    pub fn all(&self) -> &[(PathBuf, Artisan)] {
        &self.0
    }

    /// Prefer the ordinary entry when a file registers both modes.
    /// Built-in keys must never be shadowed by third-party registrations.
    pub fn choices(&self) -> impl Iterator<Item = &Artisan> {
        self.0.iter().filter_map(|(file, r)| {
            ((!r.interactive
                || !self.0.iter().any(|(path, other)| {
                    !other.interactive && (other.match_name == r.match_name || path == file)
                }))
                && !matches!(
                    r.match_name.as_str(),
                    "ADBE Advanced 3d" | "ADBE Escher" | "ADBE Calder" | "ADBE Ernst"
                )
                && self.resolve(&r.match_name, r.interactive).is_some())
            .then_some(r)
        })
    }

    /// A companion must come from the selected file. Some plug-ins use
    /// separate names for the two entries. Never guess between two views.
    pub fn interactive(&self, key: &str) -> Option<(&Path, &Artisan)> {
        let Some((file, _)) = self.resolve(key, false) else {
            if self
                .0
                .iter()
                .any(|(_, r)| !r.interactive && r.match_name == key)
            {
                return None;
            }
            return self.resolve(key, true);
        };
        let mut views = self.0.iter().filter(|(p, r)| p == file && r.interactive);
        if let Some((_, entry)) = views.clone().find(|(_, r)| r.match_name == key) {
            return self
                .resolve(&entry.match_name, true)
                .filter(|(p, _)| *p == file);
        }
        let (_, candidate) = views.next()?;
        views.next().is_none().then_some((file, candidate))
    }

    /// A saved renderer key is usable only with one unambiguous provider.
    /// Identical copies were folded at discovery. Distinct versions remain ambiguous.
    pub fn resolve(&self, key: &str, interactive: bool) -> Option<(&Path, &Artisan)> {
        let mut matches = self
            .0
            .iter()
            .filter(|(_, r)| r.match_name == key && r.interactive == interactive);
        let (path, artisan) = matches.next()?;
        matches
            .next()
            .is_none()
            .then_some((path.as_path(), artisan))
    }
}

static RENDERERS: OnceLock<Renderers> = OnceLock::new();

/// Empty before discovery or if no plug-in supplied a renderer.
pub fn renderers() -> &'static Renderers {
    static EMPTY: Renderers = Renderers(Vec::new());
    RENDERERS.get().unwrap_or(&EMPTY)
}

fn providers(order: &[PathBuf], known: &BTreeMap<PathBuf, Known>) -> Renderers {
    let mut renderers = Renderers::default();
    for path in order {
        let Some(entries) = known
            .get(path)
            .filter(|k| k.crashes < CRASHES_BEFORE_GIVING_UP)
            .and_then(|k| k.stays.as_ref().ok())
            .and_then(|stays| stays.artisans.as_ref())
        else {
            continue;
        };
        for entry in entries {
            if !renderers.0.iter().any(|(_, seen)| {
                seen.match_name == entry.match_name
                    && seen.interactive == entry.interactive
                    && seen.version == entry.version
                    && seen.api == entry.api
            }) {
                renderers.0.push((path.clone(), entry.clone()));
            }
        }
    }
    renderers
}

pub(super) fn publish(order: &[PathBuf], known: &BTreeMap<PathBuf, Known>) {
    let renderers = providers(order, known);
    if !renderers.0.is_empty() && RENDERERS.set(renderers).is_ok() {
        bae_render::graph::external::install(crate::artisan::prepare, crate::artisan::view_key);
        bae_anim::ExternalRenderer::install_projection(crate::artisan::project);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Stays, is_started};
    use super::*;
    #[test]
    fn pre_artisan_cache_is_probed_once_on_upgrade() {
        let mut cached: Known = serde_json::from_str(
            r#"{"stamp":[1,1],"runner":[2,2],"stays":{"Ok":{"idle":false,"commands":[],"formats":[]}}}"#,
        ).unwrap();
        assert!(!is_started(Some(&cached), (2, 2)));
        assert!(is_started(Some(&cached), (3, 3)));
        cached.stays.as_mut().unwrap().artisans = Some(Vec::new());
        assert!(!is_started(Some(&cached), (3, 3)));
    }

    #[test]
    fn interactive_peers_never_cross_plugin_files() {
        let registration = |file: &str, name: &str, interactive| {
            (
                PathBuf::from(file),
                Artisan {
                    name: name.into(),
                    match_name: name.into(),
                    interactive,
                    api: [1, 0],
                    version: [1, 0],
                    options: false,
                    about: false,
                    query: true,
                },
            )
        };
        let mut entries = Renderers(vec![
            registration("a", "ordinary", false),
            registration("b", "view", true),
        ]);
        assert!(entries.interactive("ordinary").is_none());
        assert_eq!(entries.choices().count(), 2);
        entries.0.push(registration("a", "local", true));
        assert_eq!(
            entries.interactive("ordinary").unwrap().1.match_name,
            "local"
        );
        entries.0.push(registration("a", "alternate", true));
        assert!(entries.interactive("ordinary").is_none());
        entries.0.push(registration("a", "ordinary", true));
        assert_eq!(
            entries.interactive("ordinary").unwrap().1.match_name,
            "ordinary"
        );
    }

    #[test]
    fn renderer_lookup_folds_equal_versions_in_scan_order() {
        let renderer = |key: &str, interactive| Artisan {
            name: "Scene".into(),
            match_name: key.into(),
            interactive,
            api: [1, 0],
            version: [1, 3],
            query: false,
            options: false,
            about: false,
        };
        let provider = |entries, crashes| Known {
            stamp: (1, 1),
            runner: (2, 2),
            crashes,
            stays: Ok(Stays {
                artisans: Some(entries),
                ..Stays::default()
            }),
        };
        let first = provider(vec![renderer("a", true), renderer("a", false)], 0);
        let mut files = BTreeMap::from([
            (PathBuf::from("first"), first),
            (
                PathBuf::from("second"),
                provider(vec![renderer("b", false)], 0),
            ),
            (
                PathBuf::from("broken"),
                provider(vec![renderer("a", false)], CRASHES_BEFORE_GIVING_UP),
            ),
        ]);
        let mut failed = provider(Vec::new(), 0);
        failed.stays = Err("startup failed".into());
        files.insert("failed".into(), failed);
        let order = ["first", "duplicate", "second", "broken", "failed"].map(PathBuf::from);
        let found = providers(&order, &files);
        assert!(found.resolve("Scene", false).is_none());
        assert!(found.resolve("b", true).is_none());
        assert_eq!(found.resolve("b", false).unwrap().0, Path::new("second"));
        for interactive in [true, false] {
            assert_eq!(
                found.resolve("a", interactive).unwrap().0,
                Path::new("first")
            );
        }
        files.insert("duplicate".into(), provider(vec![renderer("a", false)], 0));
        let found = providers(&order, &files);
        assert_eq!(found.resolve("a", false).unwrap().0, Path::new("first"));
        let mut reversed = order.clone();
        reversed.swap(0, 1);
        let found = providers(&reversed, &files);
        assert_eq!(found.resolve("a", false).unwrap().0, Path::new("duplicate"));
        let mut newer = renderer("a", false);
        newer.version = [1, 4];
        files.insert("duplicate".into(), provider(vec![newer], 0));
        let found = providers(&order, &files);
        assert!(found.resolve("a", false).is_none());
        assert!(found.resolve("a", true).is_some());
        assert_eq!(
            found
                .choices()
                .map(|r| r.match_name.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        assert!(
            found
                .all()
                .iter()
                .any(|(path, _)| path == Path::new("duplicate"))
        );
    }
}
