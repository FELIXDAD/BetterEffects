//! Sparse overrides below an imported model layer. Do not edit the source asset.
use crate::keys::{SetAt, SetAtParams};
use crate::util::{child, create, ensure_unlocked, fail, set};
use bae_model::{
    Command, CommandError, PrimPath, PrimType, Time, Transaction, Value, asset::ObjectKey,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub struct EditObjects;

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct Edit {
    pub source: ObjectKey,
    /// Existing stable child, also used to reconnect an orphan.
    #[serde(default)]
    pub node: Option<PrimPath>,
    pub values: Vec<(String, Value)>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Params {
    pub layer: PrimPath,
    pub edits: Vec<Edit>,
    #[serde(default)]
    pub time: Time,
    #[serde(default)]
    pub auto_key: bool,
}

impl Command for EditObjects {
    type Params = Params;
    type Output = ();
    const ID: &'static str = "model.edit_objects";
    const TITLE: &'static str = "Edit Model Objects";
    const DESCRIPTION: &'static str =
        "Edit or reconnect imported objects without changing the model file.";

    fn run(&self, tx: &mut Transaction<'_>, p: Params) -> Result<(), CommandError> {
        ensure_unlocked(tx.stage(), [&p.layer])?;
        let layer = tx.stage().require_prim(&p.layer)?;
        if !layer.is_a(&PrimType::LAYER) {
            return Err(fail("Expected a model layer"));
        }
        let mut existing = std::collections::HashMap::new();
        for path in layer.children() {
            if let Some(key) = tx.stage().prim(&path).and_then(|v| ObjectKey::read(&v)) {
                existing.insert(key.path, path);
            }
        }
        let mut next = existing.len();
        for edit in p.edits {
            let key = edit.source;
            if key.path.is_empty() {
                return Err(fail("Empty model object path"));
            }
            let node = if let Some(node) = edit.node {
                if node.parent().as_ref() != Some(&p.layer)
                    || existing.get(&key.path).is_some_and(|other| other != &node)
                {
                    return Err(fail("Invalid or occupied model object"));
                }
                let old = ObjectKey::read(&tx.stage().require_prim(&node)?)
                    .ok_or_else(|| fail("Invalid override node"))?;
                existing.remove(&old.path);
                node
            } else if let Some(node) = existing.get(&key.path) {
                node.clone()
            } else {
                loop {
                    next += 1;
                    let node = child(&p.layer, &format!("object_{next}"))?;
                    if !tx.stage().has_prim(&node) {
                        create(tx, &node, PrimType::new(ObjectKey::TYPE), None)?;
                        break node;
                    }
                }
            };
            if existing.insert(key.path.clone(), node.clone()).is_none() {
                set(tx, &node, "source:path", key.path)?;
                set(tx, &node, "source:name", key.name)?;
                set(tx, &node, "source:geometry", key.geometry)?;
            }
            for (attr, value) in edit.values {
                match (attr.as_str(), &value) {
                    (
                        "transform:position" | "transform:orientation" | "transform:scale",
                        Value::Vec3(v),
                    ) if v.iter().all(|n| n.is_finite()) => {}
                    ("object:hidden", Value::Bool(_)) => {}
                    _ => return Err(fail("Invalid model object edit")),
                }
                SetAt.run(
                    tx,
                    SetAtParams {
                        path: node.clone(),
                        attr,
                        time: p.time,
                        value,
                        auto_key: p.auto_key,
                        exact: false,
                    },
                )?;
            }
        }
        Ok(())
    }
}
