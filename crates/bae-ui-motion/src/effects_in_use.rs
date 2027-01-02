//! Which version of the effect table the viewer's frames depend on.
//!
//! After Effects plug-ins are found one by one for a minute or more after the
//! app starts, and each one found is a new generation of the registry. A
//! preview that started over at every generation dropped the frames it was
//! preparing and all it had cached, so playback stood still until the last
//! plug-in was found, although the project used none of them. What counts is
//! whether an effect the project uses is another one now.

use std::collections::HashSet;
use std::sync::Arc;

use bae_app::{Registry, RegistrySnapshot};
use bae_model::{Stage, Value};
use bae_render::Effect;
use bae_render::effect::{FRAME_INTERPOLATOR_ID, registry_id};

/// See the module documentation. One per viewer, asked on the UI thread.
#[derive(Default)]
pub(crate) struct EffectsInUse {
    seen: Option<Seen>,
    /// The fonts looked at last, and how often they were others in a project with text.
    fonts: (u64, u64),
}

struct Seen {
    /// The table frames are drawn with (at least for the effects used).
    table: RegistrySnapshot<dyn Effect>,
    /// The project version and the registry generation looked at last.
    revision: u64,
    generation: u64,
    /// The registry ids of the effects the project uses; looked for only once
    /// another generation arrives.
    used: Option<HashSet<String>>,
}

impl EffectsInUse {
    /// The generation of `registry` at which an effect `stage` uses last
    /// changed. Cheap while neither changes.
    pub(crate) fn version(&mut self, stage: &Stage, registry: &Registry<dyn Effect>) -> u64 {
        let revision = stage.revision();
        // The journal of edits starts with the first read.
        let _ = stage.changes_since(revision);
        let seen = self.seen.get_or_insert_with(|| Seen {
            generation: registry.generation(),
            table: registry.snapshot(),
            revision,
            used: None,
        });
        if seen.revision != revision {
            if crate::comp_effects::may_differ(stage, seen.revision) {
                // It may use one now that was found since.
                seen.used = None;
                seen.table = registry.snapshot();
                seen.generation = seen.table.generation();
            }
            seen.revision = revision;
        }
        if seen.generation != registry.generation() {
            let now = registry.snapshot();
            let used = seen.used.get_or_insert_with(|| used_effects(stage));
            // (An AE project has only the beginning of a long name.)
            let find = |table: &RegistrySnapshot<dyn Effect>, id: &str| {
                let whole = || {
                    let ids = table.iter().map(|e| e.id().as_ref());
                    table.get(bae_model::effect::whole_name(id, ids)?)
                };
                table.get(id).or_else(whole).cloned()
            };
            let same = |id: &String| match (find(&seen.table, id), find(&now, id)) {
                (Some(a), Some(b)) => Arc::ptr_eq(&a, &b),
                (None, None) => true,
                _ => false,
            };
            seen.generation = now.generation();
            if !used.iter().all(same) {
                seen.table = now;
            }
        }
        // (And one was found to look at other layers.)
        seen.table.generation() + (bae_render::effect::lookers_found() << 40)
    }
}

impl EffectsInUse {
    /// The version of the fonts frames of `stage` depend on, `now` being [`bae_text::fonts_version`]:
    /// one that came changes no picture without text.
    pub(crate) fn fonts(&mut self, stage: &Stage, now: u64) -> u64 {
        if self.fonts.0 != now {
            self.fonts.0 = now;
            self.fonts.1 += u64::from(has_text(stage));
        }
        self.fonts.1
    }
}

fn has_text(stage: &Stage) -> bool {
    let is_text = |layer: &bae_model::Sublayer| {
        let mut specs = layer.paths().filter_map(|path| layer.spec(path));
        specs.any(|spec| spec.attrs.contains_key("text:source"))
    };
    let mut projects = stage.attached_projects();
    stage.sublayers().any(is_text)
        || projects.any(|key| stage.attached_project(key).is_some_and(has_text))
}

/// The registry ids of every effect in the project and those it links to,
/// switched on or not, in any comp and any sublayer.
pub(crate) fn used_effects(stage: &Stage) -> HashSet<String> {
    fn add(stage: &Stage, out: &mut HashSet<String>) {
        for layer in stage.sublayers() {
            for path in layer.paths() {
                let name = layer
                    .spec(path)
                    .and_then(|spec| spec.attrs.get("match_name"))
                    .and_then(|attr| attr.value.as_ref())
                    .and_then(Value::as_str);
                if let Some(name) = name {
                    out.insert(registry_id(name).into_owned());
                }
            }
        }
        for key in stage.attached_projects() {
            if let Some(project) = stage.attached_project(key) {
                add(project, out);
            }
        }
    }
    let mut out = HashSet::from([FRAME_INTERPOLATOR_ID.to_owned()]);
    add(stage, &mut out);
    out
}
