//! Manifest script contributions, published in the same registry as model commands.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use bae_app::{Owner, Registry};
use bae_model::{CommandError, CommandInfo, DynCommand, EffectDef, Transaction};
use bae_script::{ModuleEntry, ProjectAccess, ScriptEnv, ScriptView};
use serde_json::{Value, json};

use crate::diag::Diagnostic;
use crate::manifest::{MANIFEST_FILE, PluginManifest};
use crate::package::PackageSource;

/// The menu all scripts of plug-ins are in, whatever their manifests say: whoever installs one knows
/// where to look.
pub const MENU: &str = "Animation/Script Tools";

/// Connects installed command and automation entries to the shell's menus and shortcuts.
pub trait ScriptBindings: std::fmt::Debug + Send + Sync {
    /// Publish entries after a successful load, and the project templates to begin from. A reload
    /// replaces this owner's entries.
    fn update(
        &self,
        id: &str,
        entries: &[ScriptEntry],
        templates: &[TemplateEntry],
        plugin: Option<&crate::LoadedPlugin>,
    );

    /// All effects BAE switched off, in place of those it named before: their menu says why they
    /// cannot be used.
    fn switched_off(&self, effects: &[SwitchedOff]) {
        let _ = effects;
    }
}

/// An effect that is not loaded because it is too slow for the graphics card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchedOff {
    /// Its match name.
    pub effect: String,
    /// English name.
    pub name: String,
    /// Name from the package's Simplified Chinese locale.
    pub name_zh: Option<String>,
    /// The category it would be in (English key).
    pub category: String,
}

/// A project template of a plug-in, for the menu of new projects.
#[derive(Debug, Clone)]
pub struct TemplateEntry {
    /// Contribution id.
    pub id: String,
    /// English name.
    pub name: String,
    /// Name from the package's Simplified Chinese locale.
    pub name_zh: Option<String>,
    /// The project.
    pub path: std::path::PathBuf,
}

/// One callable export and its optional shell bindings.
#[derive(Debug, Clone)]
pub struct ScriptEntry {
    /// Registry ID, English name and MCP schema.
    pub info: CommandInfo,
    agent: Option<ProjectAccess>,
    export: String,
    /// Slash-separated English menu path ([`MENU`]).
    pub menu: Option<String>,
    /// Name from the package's Simplified Chinese locale.
    pub name_zh: Option<String>,
    /// Default chords by workspace.
    pub shortcuts: BTreeMap<String, String>,
}

/// An installed module. Its exports share the source and limits.
#[derive(Debug, Clone)]
pub struct ScriptPackage {
    module: Arc<bae_script::CompiledModule>,
    heap_bytes: usize,
    access: ProjectAccess,
    pub(crate) entries: Vec<ScriptEntry>,
}

impl ScriptPackage {
    pub(crate) fn read(
        m: &PluginManifest,
        files: &dyn PackageSource,
    ) -> Result<Option<Self>, Diagnostic> {
        let Some(script) = &m.script else {
            return Ok(None);
        };
        let mut entries = Vec::new();
        let locale = crate::locale::Locale::read(files)?;
        let name_zh = |kind: &str, id: &str| {
            let name = locale.of(crate::locale::ZH, &[kind, id, "name"]);
            name.map(str::to_owned)
        };
        let info = |prefix: &str, id: &str, name: &str, description: &str, params_schema: Value| {
            CommandInfo {
                id: format!("{prefix}.{}.{id}", m.plugin.id),
                title: name.into(),
                description: description.into(),
                params_schema: params_schema.into(),
                owner: Some(m.plugin.id.clone()),
            }
        };
        for c in m.commands.iter().filter(|c| c.implementation == "script") {
            let text = files
                .read_text(&c.schema)
                .map_err(|e| Diagnostic::error(&c.schema, e.to_string()))?;
            let schema = bae_model::parse_json_value(&text)
                .map_err(|e| Diagnostic::error(&c.schema, e.to_string()))?;
            if !schema.is_object()
                || (c.agent.is_some()
                    && (text.len() > 256 << 10
                        || schema["type"] != "object"
                        || schema["properties"].as_object().is_none_or(|fields| {
                            fields.values().any(|v| !v.is_object() && !v.is_boolean())
                        })
                        || schema.get("required").is_some_and(|r| {
                            r.as_array().is_none_or(|a| {
                                a.iter().any(|name| {
                                    name.as_str()
                                        .is_none_or(|k| schema["properties"].get(k).is_none())
                                })
                            })
                        })))
            {
                return Err(Diagnostic::error(
                    &c.schema,
                    "expected an object describing command parameters",
                ));
            }
            entries.push(ScriptEntry {
                agent: c.agent,
                info: info("plugin", &c.id, &c.name, &c.description, schema),
                export: c.entry.clone().expect("validated script entry"),
                menu: c.menu.as_ref().map(|_| MENU.to_owned()),
                name_zh: name_zh("command", &c.id),
                shortcuts: c.shortcut.clone(),
            });
        }
        for a in &m.automations {
            entries.push(ScriptEntry {
                agent: None,
                info: info(
                    "script",
                    &a.id,
                    &a.name,
                    &a.description,
                    json!({"type":"object","properties":{}}),
                ),
                export: a.entry.clone(),
                menu: Some(MENU.to_owned()),
                name_zh: name_zh("automation", &a.id),
                shortcuts: BTreeMap::new(),
            });
        }
        let source = files
            .read_text(&script.entry)
            .map_err(|e| Diagnostic::error(&script.entry, e.to_string()))?;
        let heap_bytes = (script.memory_limit_mb.unwrap_or(64) as usize) << 20;
        let module = bae_script::prepare_module(
            &source,
            heap_bytes,
            entries.iter().map(|e| e.export.as_str()),
        )
        .map_err(|e| Diagnostic::error(&script.entry, e))?;
        Ok(Some(Self {
            module: Arc::new(module),
            heap_bytes,
            access: m.permissions.project.unwrap_or(ProjectAccess::Read),
            entries,
        }))
    }
}

#[derive(Debug)]
struct Services {
    commands: Weak<Registry<dyn DynCommand>>,
    defs: Arc<Registry<EffectDef>>,
    view: Option<Arc<dyn ScriptView>>,
}

struct ScriptCommand {
    settings: Option<Arc<crate::settings::Controls>>,
    info: CommandInfo,
    export: String,
    module: Arc<bae_script::CompiledModule>,
    heap_bytes: usize,
    access: ProjectAccess,
    agent: Option<ProjectAccess>,
    services: Arc<Services>,
}

/// Check the JSON object and simple parameter types even for local commands and batches.
fn accepts(schema: &Value, params: &Value) -> bool {
    let Some(fields) = params.as_object() else {
        return false;
    };
    if schema["required"].as_array().is_some_and(|required| {
        required
            .iter()
            .any(|k| k.as_str().is_none_or(|k| !fields.contains_key(k)))
    }) {
        return false;
    }
    fields.iter().all(|(key, value)| {
        let Some(rule) = schema["properties"].get(key) else {
            return schema["additionalProperties"] != false;
        };
        if rule.as_bool() == Some(false)
            || rule["enum"]
                .as_array()
                .is_some_and(|choices| !choices.contains(value))
        {
            return false;
        }
        match rule["type"].as_str() {
            Some("string") => value.is_string(),
            Some("integer") => value.as_f64().is_some_and(|x| x.fract() == 0.),
            Some("number") => value.is_number(),
            Some("boolean") => value.is_boolean(),
            Some("object") => value.is_object(),
            Some("array") => value.is_array(),
            Some("null") => value.is_null(),
            _ => true,
        }
    })
}

impl DynCommand for ScriptCommand {
    fn info(&self) -> &CommandInfo {
        &self.info
    }

    fn agent_read_only(&self) -> Option<bool> {
        self.agent.map(|a| a == ProjectAccess::Read)
    }

    fn run_json(&self, tx: &mut Transaction<'_>, params: Value) -> Result<Value, CommandError> {
        if self.agent.is_some() {
            if !accepts(&self.info.params_schema, &params) {
                return Err(CommandError::InvalidParams {
                    command: self.info.id.clone(),
                    message: "arguments do not match the command schema".into(),
                });
            }
            if self.agent == Some(ProjectAccess::Write) && self.access != ProjectAccess::Write {
                return Err(CommandError::Failed("project write access required".into()));
            }
        }
        let selection = self
            .services
            .view
            .as_ref()
            .map(|v| v.selection())
            .unwrap_or_default();
        let commands =
            self.services.commands.upgrade().ok_or_else(|| {
                CommandError::Failed("application command registry closed".into())
            })?;
        let env = ScriptEnv {
            commands: &|id| commands.get(id),
            effects: &|name| bae_script::find_effect(&self.services.defs, name),
            active_comp: selection.comp,
            selected_layers: selection.layers,
            time: selection.time,
            view: if self.agent_read_only() == Some(true) {
                None
            } else {
                self.services.view.as_deref()
            },
            time_limit: Some(Duration::from_secs(10)),
        };
        let entry = ModuleEntry {
            settings: self.settings.as_ref().map(|s| s.values().to_string()),
            module: &self.module,
            export: &self.export,
            args: &params,
            heap_bytes: self.heap_bytes,
        };
        let report = bae_script::run_entry(tx, &env, &self.info.id, entry, self.access);
        match report.error {
            Some(error) => Err(CommandError::Failed(format!(
                "{} ({}): {error}",
                self.info.id, self.export
            ))),
            None => Ok(report.result),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ScriptCommands {
    pub registry: Arc<Registry<dyn DynCommand>>,
    services: Arc<Services>,
}

impl ScriptCommands {
    pub fn new(
        registry: Arc<Registry<dyn DynCommand>>,
        defs: Arc<Registry<EffectDef>>,
        view: Option<Arc<dyn ScriptView>>,
    ) -> Self {
        Self {
            services: Arc::new(Services {
                commands: Arc::downgrade(&registry),
                defs,
                view,
            }),
            registry,
        }
    }

    pub fn install(
        &self,
        id: &str,
        package: Option<&ScriptPackage>,
        scope: crate::Scope,
        settings: Option<&Arc<crate::settings::Controls>>,
    ) -> Result<(), Diagnostic> {
        let owner = Owner::plugin(id);
        self.registry.batch(|tx| {
            let snapshot = self.registry.snapshot();
            let entries = package.into_iter().flat_map(|p| p.entries.iter());
            for entry in entries {
                let info = &entry.info;
                if let Some(other) = snapshot.entry(&info.id).filter(|e| e.owner() != &owner) {
                    return Err(Diagnostic::error(
                        MANIFEST_FILE,
                        format!(
                            "command {} is already registered by {}",
                            info.id,
                            other.owner()
                        ),
                    ));
                }
            }
            tx.unregister_owner(&owner);
            if let Some(p) = package {
                for entry in &p.entries {
                    let info = &entry.info;
                    let command = ScriptCommand {
                        settings: settings.cloned(),
                        info: info.clone(),
                        export: entry.export.clone(),
                        module: p.module.clone(),
                        heap_bytes: p.heap_bytes,
                        agent: entry.agent,
                        access: if scope == crate::Scope::Project
                            || entry.agent == Some(ProjectAccess::Read)
                        {
                            p.access.min(ProjectAccess::Read)
                        } else {
                            p.access
                        },
                        services: self.services.clone(),
                    };
                    tx.register_arc(owner.clone(), info.id.as_str(), Arc::new(command))
                        .expect("validated unique contribution id");
                }
            }
            Ok(())
        })
    }
}

impl Default for ScriptCommands {
    fn default() -> Self {
        Self::new(Arc::default(), Arc::default(), None)
    }
}
