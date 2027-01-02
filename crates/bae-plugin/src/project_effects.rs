//! Project definitions contain data, never a package, URL or native entry.
//! Both newly submitted and reopened definitions use the market WGSL loader.

use std::{collections::BTreeMap, sync::Arc};

use bae_model::{Change, EffectDef, PrimPath, Stage, SubscriptionId, Value};
use parking_lot::Mutex;
use serde_json::{Value as Json, json};

use crate::{
    AppEffectRegistries, DeclarativeEffect, Diagnostic, EffectRegistrar, MemorySource, Notice,
    NoticeKind, Notices, Package, manifest::MANIFEST_FILE,
};

/// Project attribute namespace, one value per definition, shared by instances.
pub const PREFIX: &str = "extension:effect:";
const SINGLE: usize = 256 << 10;
const TOTAL: usize = 1 << 20;
const COUNT: usize = 64;

/// Persistent FNV-1a over the two validated ASCII identifiers separated by
/// a NUL. The stored identifiers are checked on replacement, too.
fn match_name(plugin: &str, id: &str) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for b in plugin.bytes().chain([0]).chain(id.bytes()) {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    format!("BAE_FX_{hash:016x}")
}

fn owner(name: &str) -> String {
    // Cannot be a reverse-DNS id, including that of the authoring panel.
    format!("project:{name}")
}

/// What the host can commit after all checks passed.
pub struct Definition {
    /// Definition being replaced, for preserving existing instance values.
    pub previous: Option<Arc<EffectDef>>,
    /// Validated parameter declaration and persistent match name.
    pub def: EffectDef,
    /// Validated source to store with the project.
    pub encoded: String,
}

struct Checked {
    definition: Definition,
    effect: Arc<DeclarativeEffect>,
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("effect.wgsl", message)
}

fn first(problems: Vec<Diagnostic>) -> Diagnostic {
    problems
        .into_iter()
        .find(|d| d.severity == crate::Severity::Error)
        .unwrap_or_else(|| error("invalid shader"))
}

fn checked(encoded: &str) -> Result<Checked, Diagnostic> {
    load(encoded, false)
}

/// A checked, transient final node. Only the requesting preview renderer
/// sees this implementation. It never enters the project's effect library.
pub fn port(plugin: &str, wgsl: &str) -> Result<Arc<DeclarativeEffect>, Diagnostic> {
    let data = json!({"plugin":plugin,"id":"port","name":"Port","wgsl":wgsl,"param":[]});
    Ok(load(&data.to_string(), true)?.effect)
}

fn load(encoded: &str, port: bool) -> Result<Checked, Diagnostic> {
    if encoded.len() > SINGLE {
        return Err(error("definition size limit exceeded"));
    }
    let spec: Json =
        bae_model::parse_json_value(encoded).map_err(|_| error("invalid definition"))?;
    let field = |key: &str| {
        spec[key]
            .as_str()
            .ok_or_else(|| error(format!("expected {key}")))
    };
    let (plugin, id, name, wgsl) = (
        field("plugin")?,
        field("id")?,
        field("name")?,
        field("wgsl")?,
    );
    crate::id::check_plugin_id(plugin).map_err(error)?;
    crate::id::check_contribution_id(id).map_err(error)?;
    if name.trim().is_empty()
        || name.encode_utf16().count() > 31
        || name.chars().any(char::is_control)
    {
        return Err(error("effect name must be 1–31 UTF-16 units"));
    }
    let params = spec["param"]
        .as_array()
        .ok_or_else(|| error("expected param array"))?;
    if params.iter().any(|p| !p.is_object()) {
        return Err(error("expected parameter objects"));
    }
    // Serialize a fixed manifest structure. Untrusted fields never select
    // contributions, shader files, capabilities, aliases or an implementation.
    let manifest = json!({
        "schema_version":1,
        "plugin":{"id":plugin,"api":"1.0","version":"1.0.0","name":name},
        "effect":[{"id":id,"name":name,"category":"Utility","implementation":"wgsl",
            "shader":"effect.wgsl","style":"pixel","entry":"pixel","param":params}]
    });
    let text = toml::to_string(&manifest).map_err(|e| error(e.to_string()))?;
    let source = MemorySource::new("project")
        .with_file(MANIFEST_FILE, text)
        .with_file("effect.wgsl", wgsl);
    let mut package = Package::load(&source).map_err(first)?;
    let faults = package.check_loops();
    if !faults.is_empty() {
        return Err(first(faults));
    }
    let def = &mut package.effects[0].def;
    if def.params.iter().any(|p| {
        !(1..=9_999_999).contains(&p.id)
            || p.name.encode_utf16().count() > 31
            || p.name.chars().any(char::is_control)
    }) {
        return Err(error(
            "parameter id or name exceeds the project format limit",
        ));
    }
    def.match_name = if port {
        "BAE.Panel.Port".into()
    } else {
        match_name(plugin, id)
    };
    // The effect is complete in the project, even without the authoring plug-in.
    def.plugin = None;
    let definition = Definition {
        previous: None,
        def: def.clone(),
        encoded: encoded.into(),
    };
    Ok(Checked {
        definition,
        effect: DeclarativeEffect::from_package(&package).remove(0),
    })
}

fn entries(stage: &Stage) -> Vec<(&str, &str)> {
    let Some(project) = stage.prim(&PrimPath::new("/project").unwrap()) else {
        return Vec::new();
    };
    project
        .attr_names()
        .into_iter()
        .filter_map(|attr| {
            let name = attr.strip_prefix(PREFIX)?;
            let Value::String(data) = project.value(attr)? else {
                return None;
            };
            Some((name, data.as_str()))
        })
        .collect()
}

#[derive(Default)]
struct Current {
    active: BTreeMap<String, String>,
    prepared: Option<Checked>,
}

/// One set for the stage currently being viewed. Other renderers consume
/// ordinary effect registry snapshots, including the render queue.
#[derive(Clone)]
pub struct ProjectEffects {
    registries: AppEffectRegistries,
    notices: Notices,
    current: Arc<Mutex<Current>>,
}

impl ProjectEffects {
    /// Connect project definitions to the same registries as installed effects.
    pub fn new(registries: AppEffectRegistries, notices: Notices) -> Self {
        Self {
            registries,
            notices,
            current: Arc::default(),
        }
    }

    /// The sender identity is taken exclusively from the installed page.
    pub fn prepare(
        &self,
        stage: &Stage,
        plugin: &str,
        mut spec: Json,
    ) -> Result<Definition, Diagnostic> {
        let object = spec
            .as_object_mut()
            .ok_or_else(|| error("expected effect object"))?;
        if object
            .keys()
            .any(|k| !matches!(k.as_str(), "id" | "name" | "param" | "wgsl"))
        {
            return Err(error("unknown effect field"));
        }
        object.insert("plugin".into(), json!(plugin));
        let encoded = spec.to_string();
        let checked = checked(&encoded)?;
        let def = checked.definition.def.clone();
        let name = &def.match_name;
        if self.registries.foreign_owner(name, &owner(name)).is_some() {
            return Err(error("match_name collision"));
        }
        let mut size = encoded.len();
        let mut count = 1;
        for (key, data) in entries(stage) {
            if key == name {
                let old: Json = bae_model::parse_json_value(data)
                    .map_err(|_| error("invalid stored definition"))?;
                if old["plugin"] != plugin || old["id"] != spec["id"] {
                    return Err(error("match_name collision"));
                }
            } else {
                size += data.len();
                count += 1;
            }
        }
        if size > TOTAL || count > COUNT {
            return Err(error("project effect limit exceeded"));
        }
        let previous = self.registries.definitions.get(name);
        if let Some(old) = &previous
            && def.params.iter().any(|p| {
                old.param(p.id)
                    .is_some_and(|before| before.kind.value_type() != p.kind.value_type())
            })
        {
            return Err(error("use a new id for a different parameter type"));
        }
        self.current.lock().prepared = Some(checked);
        Ok(Definition {
            previous,
            def,
            encoded,
        })
    }

    /// Load on open and subscribe to the handful of edits that can change
    /// definitions (including undo, peer edits and switching sublayers).
    pub fn watch(&self, stage: &mut Stage) -> SubscriptionId {
        self.sync(stage);
        let this = self.clone();
        stage.subscribe_with_stage(move |stage, event| {
            if event.changes.iter().any(|change| match change {
                Change::AttrChanged { attr, .. } => attr.starts_with(PREFIX),
                Change::PrimMoved { from, to } => {
                    from.as_str() == "/project" || to.as_str() == "/project"
                }
                _ => change.path().is_root() || change.path().as_str() == "/project",
            }) {
                this.sync(stage);
            }
        })
    }

    /// Also used for a read-only history view and the command-line renderer.
    pub fn sync(&self, stage: &Stage) {
        let entries = entries(stage);
        let mut current = self.current.lock();
        let mut regs = self.registries.clone();
        let reject = |name: &str, detail: String| {
            self.notices.post(Notice {
                kind: NoticeKind::LoadFailed,
                plugin: name.into(),
                detail,
            })
        };
        let over = entries.len() > COUNT
            || entries.iter().map(|(_, data)| data.len()).sum::<usize>() > TOTAL;
        current.active.retain(|name, _| {
            if !over && entries.iter().any(|(n, _)| *n == name.as_str()) {
                return true;
            }
            regs.unregister(&owner(name), &[]);
            false
        });
        if over {
            reject("project", "project effect limit exceeded".into());
            return;
        }
        for (name, data) in entries {
            if current.active.get(name).is_some_and(|s| s == data) {
                continue;
            }
            let prepared = current.prepared.take_if(|p| p.definition.encoded == data);
            let result = prepared.map_or_else(|| checked(data), Ok);
            let checked = match result {
                Ok(c) => c,
                Err(d) => {
                    if current.active.remove(name).is_some() {
                        regs.unregister(&owner(name), &[]);
                    }
                    reject(name, d.to_string());
                    continue;
                }
            };
            let id = owner(name);
            if name != checked.definition.def.match_name || regs.foreign_owner(name, &id).is_some()
            {
                if current.active.remove(name).is_some() {
                    regs.unregister(&id, &[]);
                }
                reject(name, "match_name collision".into());
                continue;
            }
            regs.register(&id, checked.definition.def, checked.effect);
            current
                .active
                .insert(name.into(), checked.definition.encoded);
        }
    }
}
