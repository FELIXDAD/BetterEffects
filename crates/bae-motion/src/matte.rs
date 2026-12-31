//! `layer.set_track_matte`: AE 2023+ track mattes — any layer of the comp as the
//! matte, Alpha or Luma, inverted or not.

use std::collections::{BTreeSet, HashMap};

use bae_model::{Command, CommandError, PrimPath, Transaction, Value};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::query;
use crate::util::{ensure_unlocked, fail, set};

/// Track matte types, as stored in `track_matte`.
pub const MATTES: [&str; 5] = ["none", "alpha", "alpha_inverted", "luma", "luma_inverted"];

pub struct SetTrackMatte;

#[derive(Deserialize, JsonSchema)]
pub struct SetTrackMatteParams {
    pub layers: Vec<PrimPath>,
    /// none, alpha, alpha_inverted, luma or luma_inverted.
    pub matte: String,
    /// The matte layer (another layer of the same comp). Omitted: unchanged; a
    /// layer without one gets the layer above (AE 2023+: without a matte layer
    /// the type does nothing). Its Video switch is turned off, as AE does when a
    /// layer becomes a matte.
    #[serde(default)]
    pub source: Option<PrimPath>,
    /// Choose the layer above or below each target instead of a common source.
    #[serde(default)]
    pub adjacent: Option<String>,
}

impl Command for SetTrackMatte {
    type Params = SetTrackMatteParams;
    type Output = ();
    const ID: &'static str = "layer.set_track_matte";
    const TITLE: &'static str = "Set Track Matte";
    const DESCRIPTION: &'static str = "Set layers' track matte: the type (none, alpha, alpha_inverted, luma, luma_inverted) and optionally the matte layer (Timeline Track Matte column, Layer > Track Matte).";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<(), CommandError> {
        if !MATTES.contains(&p.matte.as_str()) {
            return Err(fail(format!("unknown track matte `{}`", p.matte)));
        }
        let below = match (p.adjacent.as_deref(), &p.source) {
            (None, _) => None,
            (Some("above"), None) => Some(false),
            (Some("below"), None) => Some(true),
            _ => {
                return Err(fail(
                    "choose a single source or an adjacent layer (above or below)",
                ));
            }
        };
        ensure_unlocked(tx.stage(), &p.layers)?;
        if let Some(s) = &p.source {
            if p.layers.contains(s) {
                return Err(fail("a layer cannot be its own track matte"));
            }
            let comp = query::owning_comp(tx.stage(), s);
            if p.layers
                .iter()
                .any(|l| query::owning_comp(tx.stage(), l) != comp)
                || !query::is_layer(tx.stage(), s)
            {
                return Err(fail(format!("{s} is not a layer of the same comp")));
            }
        }
        let mut neighbors = HashMap::new();
        let mut sources = BTreeSet::new();
        for l in &p.layers {
            let current = tx.stage().prim(l).and_then(|v| {
                v.value("track_matte_layer")
                    .and_then(|v| v.as_prim_ref().cloned())
            });
            let source = if let Some(source) = &p.source {
                Some(source.clone())
            } else if below.is_some() || (current.is_none() && p.matte != "none") {
                let comp = query::owning_comp(tx.stage(), l).ok_or_else(|| fail("missing comp"))?;
                let adjacent = neighbors.entry(comp.clone()).or_insert_with(|| {
                    let layers = query::comp_layers(tx.stage(), &comp);
                    layers
                        .windows(2)
                        .map(|pair| {
                            let i = usize::from(!below.unwrap_or(false));
                            (pair[i].clone(), pair[1 - i].clone())
                        })
                        .collect::<HashMap<_, _>>()
                });
                let source = adjacent.get(l).cloned();
                if below.is_some() && source.is_none() {
                    continue;
                }
                source
            } else {
                None
            };
            set(tx, l, "track_matte", Value::Enum(p.matte.clone()))?;
            if let Some(s) = source {
                set(tx, l, "track_matte_layer", Value::PrimRef(s.clone()))?;
                sources.insert(s);
            }
        }
        for s in &sources {
            crate::layer::hide(tx, s)?;
        }
        Ok(())
    }
}
