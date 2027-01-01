//! Extension-private JSON in ordinary project attributes. One attribute per
//! key lets offline edits merge and keeps older readers and copies lossless.
//! The caller supplies the installed package id, never a page or script argument.

use bae_model::commands::{ClearAttr, ClearAttrParams, SetAttr, SetAttrParams};
use bae_model::{Command, CommandError, PrimPath, PrimType, Stage, Transaction, Value};
use serde_json::Value as Json;

use crate::project_settings::PROJECT;
use crate::util::{create, ensure_unlocked, fail};

/// Maximum keys per extension and scope.
pub const MAX_KEYS: usize = 256;
/// Maximum total UTF-8 bytes in the values of one scope.
pub const MAX_SCOPE: usize = 256 * 1024;
/// Maximum total UTF-8 bytes in the values of one extension.
pub const MAX_PROJECT: usize = 1024 * 1024;

/// Also used for the host's local, non-project settings.
pub fn valid_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn address(
    stage: &Stage,
    plugin: &str,
    layer: Option<&PrimPath>,
    key: &str,
) -> Result<(PrimPath, String), CommandError> {
    if !valid_key(key)
        || !(1..=128).contains(&plugin.len())
        || !plugin
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".-".contains(&c))
    {
        return Err(fail("invalid extension id or storage key"));
    }
    let path = if let Some(path) = layer {
        let kind = stage.require_prim(path)?.prim_type();
        if kind != Some(&PrimType::LAYER) && kind != Some(&PrimType::EFFECT) {
            return Err(fail("expected a layer or effect"));
        }
        path.clone()
    } else {
        PrimPath::new(PROJECT).expect("project path")
    };
    // Attribute names cannot contain dots. Package ids cannot contain '_',
    // so the translation is one-to-one and still supports prefix lookups.
    Ok((
        path,
        format!("extension:data:{}:", plugin.replace('.', "_")),
    ))
}

fn attribute(prefix: &str, key: &str) -> String {
    // Keys allow underscores, but never colons. A fixed terminator keeps
    // even a final dot valid without expanding the 64-byte key unboundedly.
    format!("{prefix}{}_", key.replace('.', ":"))
}

/// None is an absent entry, distinct from an explicitly stored JSON null.
pub fn get(
    stage: &Stage,
    plugin: &str,
    layer: Option<&PrimPath>,
    key: &str,
) -> Result<Option<Json>, CommandError> {
    let (path, prefix) = address(stage, plugin, layer, key)?;
    let name = attribute(&prefix, key);
    match stage.prim(&path).and_then(|v| v.value(&name)) {
        None => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) if s.len() <= MAX_SCOPE => serde_json::from_str(s)
            .map(Some)
            .map_err(|_| fail("invalid extension data")),
        _ => Err(fail("invalid extension data")),
    }
}

/// Run inside the host command's transaction, after checking storage and
/// project-write grants. None removes the key. No global command takes an id.
pub fn set(
    tx: &mut Transaction<'_>,
    plugin: &str,
    layer: Option<&PrimPath>,
    key: &str,
    value: Option<&Json>,
) -> Result<(), CommandError> {
    let stage = tx.stage();
    let (path, prefix) = address(stage, plugin, layer, key)?;
    let attr = attribute(&prefix, key);
    ensure_unlocked(stage, [&path])?;
    let Some(value) = value else {
        let Some(view) = stage.prim(&path) else {
            return Ok(());
        };
        let mut opinions = view
            .opinions()
            .iter()
            .filter(|o| o.spec.attrs.contains_key(&attr));
        let Some(current) = opinions.next() else {
            return Ok(());
        };
        if current.sublayer() == tx.target() && opinions.next().is_none() {
            return ClearAttr.run(tx, ClearAttrParams { path, attr });
        }
        // Do not uncover an inherited value by removing a stronger opinion.
        return SetAttr.run(
            tx,
            SetAttrParams {
                path,
                attr,
                value: Value::String(String::new()),
            },
        );
    };
    let encoded = value.to_string();
    let mut total = encoded.len();
    let mut scope = total;
    let mut count = 1;
    // Count only composed entries, excluding the key being replaced. This
    // work happens on writes only, never on a frame tick or a lookup.
    for sub in stage.sublayers() {
        for p in sub.paths() {
            for (name, spec) in &sub.spec(p).expect("existing path").attrs {
                let name = name.as_str();
                if !name.starts_with(&prefix) || (p == &path && name == attr) {
                    continue;
                }
                if let Some(Value::String(s)) = &spec.value
                    && !s.is_empty()
                    && stage
                        .attr_opinion(p, name)
                        .is_some_and(|(o, _)| o.sublayer() == sub.id())
                {
                    total += s.len();
                    if p == &path {
                        scope += s.len();
                        count += 1;
                    }
                }
            }
        }
    }
    if count > MAX_KEYS || scope > MAX_SCOPE || total > MAX_PROJECT {
        return Err(fail("extension storage limit exceeded"));
    }
    if !stage.has_prim(&path) {
        create(tx, &path, PrimType::PROJECT, None)?;
    }
    SetAttr.run(
        tx,
        SetAttrParams {
            path,
            attr,
            value: Value::String(encoded),
        },
    )
}
