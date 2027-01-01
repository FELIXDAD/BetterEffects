//! The host hands off one checked gesture. The command accepts only its ticket,
//! never a package id, arbitrary project command, or extension storage key.

use crate::path::{PATH_ATTR, SetVertices, SetVerticesParams};
use crate::shape::{AddShape, CreateMask};
use crate::{extension_data, query, util::fail};
use bae_model::{
    BezierPath, Command, CommandError, CommandInfo, DynCommand, PrimPath, PrimType, Stage, Time,
    Transaction, Value,
};
use serde_json::{Value as Json, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};

#[derive(Debug)]
pub enum Edit {
    CreateMask(Json),
    AddShape(Json),
    Replace { path: PrimPath, shape: BezierPath },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    stage: u64,
    revision: u64,
    edit: Edit,
    time: Time,
    controls: Option<Json>,
    done: mpsc::Sender<PrimPath>,
}

#[derive(Debug)]
pub struct Pen {
    info: CommandInfo,
    plugin: String,
    tool: String,
    storage: bool,
    pending: Mutex<Option<Pending>>,
}

impl Pen {
    /// Created only for an installed path.pen contribution with project write permission.
    pub fn new(plugin: &str, tool: &str, storage: bool) -> Self {
        Self {
            info: CommandInfo {
                id: format!("path.pen.{plugin}/{tool}"),
                owner: Some(plugin.into()),
                title: "Edit Path".into(),
                description: "Commit the active Pen gesture.".into(),
                params_schema: json!({"type":"object","properties":{"ticket":{"type":"integer"}},"required":["ticket"]}).into(),
            },
            plugin: plugin.into(),
            tool: tool.into(),
            storage,
            pending: Mutex::default(),
        }
    }

    pub fn id(&self) -> &str {
        &self.info.id
    }

    /// The caller retains the receipt. Dropping it invalidates a queued edit.
    pub fn queue(
        &self,
        stage: &Stage,
        time: Time,
        edit: Edit,
        controls: Option<Json>,
    ) -> (Json, mpsc::Receiver<PrimPath>) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (done, receipt) = mpsc::channel();
        *self.pending.lock().unwrap() = Some(Pending {
            id,
            stage: stage.instance_id(),
            revision: stage.revision(),
            time,
            edit,
            controls,
            done,
        });
        (json!({"ticket":id}), receipt)
    }

    /// Identify a static path or a specific keyed value, never an interpolation.
    fn entry(
        &self,
        stage: &Stage,
        path: &PrimPath,
        time: Time,
    ) -> Option<(PrimPath, String, String, String)> {
        let layer = query::owning_layer(stage, path)?;
        let attr = query::attr_spec(stage, path, PATH_ATTR)?;
        if attr.expression.is_some() {
            return None;
        }
        let (key, value) = if attr.keyframes.is_empty() {
            ("static".to_owned(), attr.value.as_ref()?)
        } else {
            let at = query::to_key_time(stage, path, time);
            (at.flicks().to_string(), &attr.keyframes.get(&at)?.value)
        };
        let Value::Bezier(geometry) = value else {
            return None;
        };
        let relative = path.as_str().strip_prefix(layer.as_str())?;
        let source = format!("{}:{key}:{relative}", self.tool);
        // Keep the lookup key short. The complete identity and geometry below
        // are checked independently, including after layer copies and undo.
        let hash = source.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        Some((
            layer,
            format!("pen.{hash:016x}"),
            source,
            serde_json::to_string(&**geometry).ok()?,
        ))
    }

    pub fn controls(&self, stage: &Stage, path: &PrimPath, time: Time) -> Option<Json> {
        if !self.storage {
            return None;
        }
        let (layer, key, source, geometry) = self.entry(stage, path, time)?;
        let mut data = extension_data::get(stage, &self.plugin, Some(&layer), &key).ok()??;
        if data.get("source")?.as_str()? != source || data.get("geometry")?.as_str()? != geometry {
            return None;
        }
        data.get_mut("controls").map(Json::take)
    }

    fn apply(&self, tx: &mut Transaction<'_>, pending: Pending) -> Result<(), CommandError> {
        if tx.stage().instance_id() != pending.stage || tx.stage().revision() != pending.revision {
            return Err(fail("the Pen target changed"));
        }
        if pending.controls.is_some() && !self.storage {
            return Err(fail("the Pen needs storage permission to save controls"));
        }
        let bad = |e: serde_json::Error| fail(e.to_string());
        let path = match pending.edit {
            Edit::CreateMask(params) => {
                CreateMask
                    .run(tx, serde_json::from_value(params).map_err(bad)?)?
                    .mask
            }
            Edit::AddShape(params) => {
                let group = AddShape
                    .run(tx, serde_json::from_value(params).map_err(bad)?)?
                    .group;
                let contents = group
                    .child(query::CONTENTS)
                    .map_err(|e| fail(e.to_string()))?;
                tx.stage()
                    .children(&contents)
                    .into_iter()
                    .find(|p| tx.stage().prim(p).is_some_and(|v| v.is_a(&PrimType::PATH)))
                    .ok_or_else(|| fail("the new group has no path"))?
            }
            Edit::Replace { path, shape } => {
                let at = query::to_key_time(tx.stage(), &path, pending.time);
                SetVertices.run(
                    tx,
                    SetVerticesParams {
                        path: path.clone(),
                        time: Some(at),
                        topology: None,
                        shape,
                    },
                )?;
                path
            }
        };
        if self.storage {
            let (layer, key, source, geometry) = self
                .entry(tx.stage(), &path, pending.time)
                .ok_or_else(|| fail("the Pen needs an editable path value"))?;
            let data = pending
                .controls
                .map(|controls| json!({"source":source,"geometry":geometry,"controls":controls}));
            extension_data::set(tx, &self.plugin, Some(&layer), &key, data.as_ref())?;
        }
        pending
            .done
            .send(path)
            .map_err(|_| fail("the Pen gesture was cancelled"))
    }
}

impl DynCommand for Pen {
    fn info(&self) -> &CommandInfo {
        &self.info
    }

    fn run_json(&self, tx: &mut Transaction<'_>, params: Json) -> Result<Json, CommandError> {
        let id = params.get("ticket").and_then(Json::as_u64);
        let next = self
            .pending
            .lock()
            .unwrap()
            .take_if(|p| Some(p.id) == id)
            .ok_or_else(|| fail("the Pen gesture expired"))?;
        self.apply(tx, next)?;
        Ok(Json::Null)
    }
}
