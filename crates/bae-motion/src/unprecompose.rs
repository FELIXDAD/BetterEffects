//! Expand selected pre-comp instances in a single transaction. The source comp stays intact.
//! A parent null carries the original transform in layer time, including animated properties.

use std::collections::HashSet;

use bae_anim::LayerTiming;
use bae_model::{
    Command, CommandError, LayerKind, PrimPath, PrimType, PrimView, Stage, Time, Transaction, Value,
};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::layer::{
    CreateLayer, CreateLayerParams, DeleteLayers, DeleteLayersParams, LayersOutput, PasteLayers,
    PasteLayersParams, copy_layers, same_comp,
};
use crate::query;
use crate::util::{ensure_unlocked, fail, set, write_attr};

pub struct Unprecompose;

#[derive(Deserialize, JsonSchema)]
pub struct UnprecomposeParams {
    /// Pre-comp layer instances in one composition.
    pub layers: Vec<PrimPath>,
}

/// A reason to keep the instance intact, with the layer or referencing property that needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub layer: PrimPath,
    pub reason: &'static str,
}

fn on(v: &PrimView<'_>, attr: &str) -> bool {
    v.value(attr).and_then(Value::as_bool) == Some(true)
}

fn different(v: &PrimView<'_>, attr: &str, default: &str) -> bool {
    v.value(attr)
        .and_then(Value::as_str)
        .is_some_and(|s| s != default)
}

fn parent(stage: &Stage, path: &PrimPath) -> Option<PrimPath> {
    stage.prim(path)?.value("parent")?.as_prim_ref().cloned()
}

fn animated(v: &PrimView<'_>, attr: &str) -> bool {
    v.attr(attr).is_some_and(|a| {
        !a.keyframes.is_empty() || a.expression.as_ref().is_some_and(|e| e.enabled)
    })
}

fn needs_transform(v: &PrimView<'_>) -> bool {
    let val = |name| query::static_value(v, name);
    val("transform:position") != val("transform:anchor_point")
        || val("transform:scale") != Some(Value::Vec3([100.; 3]))
        || on(v, "transform:separate_dimensions")
        || on(v, "three_d")
        || v.value("parent").is_some()
        || v.attr_names()
            .into_iter()
            .any(|a| a.starts_with("transform:") && animated(v, a))
        || val("transform:rotation")
            .and_then(|v| v.as_f64())
            .unwrap_or_default()
            != 0.
}

fn check_layer(
    stage: &Stage,
    path: &PrimPath,
    source: &PrimPath,
    add: &mut impl FnMut(&PrimPath, &'static str),
) {
    let Some(v) = stage.prim(path) else {
        return;
    };
    let collapsed = on(&v, "collapse_transformation");
    let outer = query::layer_timing(stage, path);
    // Reversing [in, out) would need (out, in]. Sorting the endpoints changes
    // both boundary frames. A normal layer cannot express those open ends.
    if outer.stretch_percent() < 0. {
        add(
            path,
            "Reversed pre-comp timing changes which boundary frames are visible.",
        );
    }
    let opacity = v
        .value("transform:opacity")
        .and_then(Value::as_f64)
        .unwrap_or(100.);
    let matte = different(&v, "track_matte", "none") || v.value("track_matte_layer").is_some();
    for (blocked, why) in [
        (
            query::is_locked(stage, path),
            "The pre-comp layer is locked.",
        ),
        (
            !crate::effect::effects_of(stage, path).is_empty(),
            "Effects apply to the combined image.",
        ),
        (
            bae_model::layer_styles::effective_styles(stage, path).is_some(),
            "Layer styles apply to the combined image.",
        ),
        (
            different(&v, "blend_mode", "normal") || on(&v, "preserve_transparency"),
            "Blending depends on the combined image.",
        ),
        (matte, "A track matte clips the combined image."),
        (
            v.attr_names().into_iter().any(|a| {
                a.starts_with(bae_model::essential::OVERRIDE_PREFIX)
                    && (v.value(a).is_some() || animated(&v, a))
            }),
            "Essential Properties override the source composition.",
        ),
        (
            animated(&v, "audio:levels")
                || v.value("audio:levels")
                    .is_some_and(|levels| levels != &Value::Vec2([0.; 2])),
            "Audio levels apply to the entire pre-comp.",
        ),
        (
            query::is_remapped(stage, path),
            "Time remapping changes the source time.",
        ),
        (
            opacity != 100. || animated(&v, "transform:opacity"),
            "Group opacity cannot be applied to overlapping layers separately.",
        ),
        (
            on(&v, "motion_blur"),
            "Motion blur applies to the pre-comp.",
        ),
        (
            on(&v, "three_d") && !collapsed,
            "A 3D layer requires Collapse Transformations.",
        ),
        (
            on(&v, "adjustment_layer")
                || on(&v, "guide")
                || different(&v, "frame_blending", "off")
                || different(&v, "auto_orient", "off"),
            "Layer switches change how this group renders.",
        ),
        (
            on(&v, "solo"),
            "Solo would change which layers are visible.",
        ),
    ] {
        if blocked {
            add(path, why);
        }
    }
    if stage
        .prim(source)
        .is_some_and(|v| on(&v, "preserve_frame_rate"))
    {
        add(path, "The source composition preserves its own frame rate.");
    }
    let inner = query::comp_layers(stage, source);
    if inner.is_empty() {
        add(path, "The source composition is empty.");
    }
    for l in &inner {
        let Some(child) = stage.prim(l) else {
            continue;
        };
        let group = matches!(
            query::layer_kind(stage, l).as_deref(),
            Some("adjustment" | "camera" | "light")
        ) || on(&child, "adjustment_layer")
            || on(&child, "preserve_transparency")
            || different(&child, "blend_mode", "normal");
        if !collapsed && on(&child, "three_d") {
            add(l, "A 3D layer requires Collapse Transformations.");
        }
        if group || on(&child, "guide") {
            add(
                l,
                "This layer depends on the source composition's rendering context.",
            );
        }
        if on(&child, "solo") {
            add(l, "Solo would change which layers are visible.");
        }
        let stretch =
            outer.stretch_percent() * query::layer_timing(stage, l).stretch_percent() / 100.;
        if !(1.0..=9900.0).contains(&stretch.abs()) {
            add(l, "Combined time stretch is outside the supported range.");
        }
    }
}

/// Check every selected instance before making any change. Never delete an unresolved reference.
pub fn problems(stage: &Stage, layers: &[PrimPath]) -> Vec<Problem> {
    let mut found = Vec::new();
    let mut add = |layer: &PrimPath, reason| {
        let p = Problem {
            layer: query::owning_layer(stage, layer).unwrap_or_else(|| layer.clone()),
            reason,
        };
        if !found.contains(&p) {
            found.push(p);
        }
    };
    let mut sources = HashSet::new();
    let mut parents = HashSet::new();
    let mut names = Vec::new();
    for path in layers {
        let Some(source) = query::precomp_source(stage, path) else {
            add(path, "Select pre-comp layers only.");
            continue;
        };
        check_layer(stage, path, &source, &mut add);
        sources.insert(source);
        names.push(query::display_name_of(stage, path));
        if let Some(comp) = query::owning_comp(stage, path) {
            parents.insert(comp);
        }
    }
    for comp in &parents {
        if !query::soloed_groups(stage, comp).is_empty() {
            add(comp, "Solo would change which layers are visible.");
        }
        let stack = query::comp_layers(stage, comp);
        for pair in stack.windows(2) {
            if layers.contains(&pair[0])
                && let Some(v) = stage.prim(&pair[1])
                && different(&v, "track_matte", "none")
                && v.value("track_matte_layer").is_none()
            {
                add(
                    &pair[1],
                    "This layer uses the selected layer as a track matte.",
                );
            }
        }
    }
    let mut todo = vec![PrimPath::root()];
    while let Some(path) = todo.pop() {
        todo.extend(stage.children(&path));
        let Some(v) = stage.prim(&path) else {
            continue;
        };
        if v.is_a(&PrimType::MASK)
            && let Some(owner) = layers.iter().find(|l| l.is_ancestor_of(&path))
        {
            add(owner, "Masks clip the combined image.");
        }
        let owner = || query::owning_comp(stage, &path);
        for name in v.attr_names() {
            let Some(attr) = v.attr(name) else {
                continue;
            };
            if let Some(expr) = attr.expression.as_ref().filter(|e| e.enabled) {
                let text = &expr.source;
                // A layer index or a name may be computed. Inspect tokens so references split
                // by whitespace still count, but words in comments do not.
                let comp = owner();
                let moving = comp.as_ref().is_some_and(|p| sources.contains(p));
                let local = comp.as_ref().is_some_and(|p| parents.contains(p));
                let mut reads_layers = false;
                let mut reads_comp = false;
                let mut uses_local = false;
                let mut named = false;
                for (range, kind) in bae_anim::expression_tokens(text) {
                    let token = &text[range];
                    match kind {
                        bae_anim::ExpressionToken::Identifier => match token {
                            "layer" | "layers" | "numLayers" => reads_layers = true,
                            "comp" => reads_comp = true,
                            "index" | "parent" | "thisComp" => uses_local = true,
                            _ => {}
                        },
                        bae_anim::ExpressionToken::String => {
                            named |= names.iter().any(|name| {
                                token.get(1..token.len().saturating_sub(1)) == Some(name.as_str())
                            })
                        }
                        _ => {}
                    }
                }
                if moving
                    || layers.iter().any(|l| l.is_prefix_of(&path))
                    || (local && (reads_layers || uses_local))
                    || (reads_layers && (reads_comp || named))
                {
                    add(
                        &path,
                        "An expression depends on the layer or its composition.",
                    );
                }
            }
            for value in attr
                .value
                .iter()
                .chain(attr.keyframes.values().map(|k| &k.value))
            {
                let Some(target) = value.as_prim_ref() else {
                    continue;
                };
                if !layers.iter().any(|l| l.is_prefix_of(target)) {
                    continue;
                }
                match name {
                    "parent" if layers.contains(target) && query::is_layer(stage, &path) => {
                        if query::is_locked(stage, &path) {
                            add(&path, "A locked child cannot be reparented.");
                        }
                    }
                    "track_matte_layer" => add(
                        &path,
                        "This layer uses the selected layer as a track matte.",
                    ),
                    _ => add(&path, "A property references the selected layer."),
                }
            }
        }
    }
    found
}

fn timings(
    tx: &mut Transaction<'_>,
    path: &PrimPath,
    inner: LayerTiming,
    outer: LayerTiming,
) -> Result<(), CommandError> {
    // Attribute keys, including time remap, are already in the child's local time.
    let low = outer.in_point.min(outer.out_point);
    let high = outer.in_point.max(outer.out_point);
    let trim = |at| outer.comp_time(at).clamp(low, high);
    set(
        tx,
        path,
        "start_time",
        Value::Time(outer.comp_time(inner.start_time)),
    )?;
    set(tx, path, "in_point", Value::Time(trim(inner.in_point)))?;
    set(tx, path, "out_point", Value::Time(trim(inner.out_point)))?;
    set(
        tx,
        path,
        "stretch",
        Value::Float(outer.stretch_percent() * inner.stretch_percent() / 100.),
    )
}

fn carrier(
    tx: &mut Transaction<'_>,
    comp: &PrimPath,
    path: &PrimPath,
) -> Result<Option<PrimPath>, CommandError> {
    let stage = tx.stage();
    let layer = stage.require_prim(path)?;
    let stack = query::comp_layers(stage, comp);
    let children: Vec<_> = stack
        .iter()
        .filter(|l| parent(stage, l).as_ref() == Some(path))
        .cloned()
        .collect();
    if children.is_empty() && !needs_transform(&layer) {
        return Ok(None);
    }
    let mut params = CreateLayerParams::with_source(comp, LayerKind::Null, path, Time::ZERO);
    params.source = None;
    params.index = stack.iter().position(|l| l == path);
    params.name = Some(query::display_name_of(stage, path));
    let attrs: Vec<_> = layer
        .attr_names()
        .into_iter()
        .filter(|a| {
            (a.starts_with("transform:") && *a != "transform:opacity")
                || matches!(
                    *a,
                    "parent"
                        | "three_d"
                        | "start_time"
                        | "stretch"
                        | "in_point"
                        | "out_point"
                        | "label"
                )
        })
        .filter_map(|a| Some((a.to_owned(), layer.attr(a)?.clone())))
        .collect();
    let null = CreateLayer.run(tx, params)?.path;
    // The null's generated position is not the fallback of an imported layer.
    write_attr(tx, &null, "transform:position", Default::default())?;
    for (name, attr) in attrs {
        write_attr(tx, &null, &name, attr)?;
    }
    for child in children {
        set(tx, &child, "parent", Value::PrimRef(null.clone()))?;
    }
    Ok(Some(null))
}

impl Command for Unprecompose {
    type Params = UnprecomposeParams;
    type Output = LayersOutput;
    const ID: &'static str = "layer.unprecompose";
    const TITLE: &'static str = "Un-precompose";
    const DESCRIPTION: &'static str = "Expand selected pre-comp instances in place and keep their source compositions. Refuse changes that cannot preserve the picture.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<LayersOutput, CommandError> {
        let stage = tx.stage();
        let comp = same_comp(stage, &p.layers)?;
        ensure_unlocked(stage, &p.layers)?;
        let problems = problems(stage, &p.layers);
        if !problems.is_empty() {
            let lines = problems
                .iter()
                .map(|p| format!("{} — {}", query::display_name_of(stage, &p.layer), p.reason))
                .collect::<Vec<_>>();
            return Err(fail(lines.join("\n")));
        }
        let selected: HashSet<_> = p.layers.iter().collect();
        let instances: Vec<_> = query::comp_layers(stage, &comp)
            .into_iter()
            .filter(|l| selected.contains(l))
            .collect();
        let mut paths = Vec::new();
        for path in &instances {
            let stage = tx.stage();
            let source = query::precomp_source(stage, path)
                .ok_or_else(|| fail("missing source composition"))?;
            let originals = query::comp_layers(stage, &source);
            let outer = query::layer_timing(stage, path);
            let v = stage.require_prim(path)?;
            let mute = v.value("audio_enabled").and_then(Value::as_bool) == Some(false);
            let hide = v.value("enabled").and_then(Value::as_bool) == Some(false);
            let layers = copy_layers(stage, &originals, Time::ZERO);
            let null = carrier(tx, &comp, path)?;
            let pasted = PasteLayers.run(
                tx,
                PasteLayersParams {
                    comp: comp.clone(),
                    layers,
                    above: Some(path.clone()),
                    time: None,
                },
            )?;
            for (original, copy) in originals.iter().zip(&pasted.paths) {
                let inner = query::layer_timing(tx.stage(), original);
                timings(tx, copy, inner, outer)?;
                if let Some(null) = &null
                    && parent(tx.stage(), copy).is_none()
                {
                    set(tx, copy, "parent", Value::PrimRef(null.clone()))?;
                }
                if hide {
                    set(tx, copy, "enabled", Value::Bool(false))?;
                }
                if mute {
                    set(tx, copy, "audio_enabled", Value::Bool(false))?;
                }
            }
            paths.extend(pasted.paths);
        }
        DeleteLayers.run(
            tx,
            DeleteLayersParams {
                layers: instances,
                time: Time::ZERO,
            },
        )?;
        Ok(LayersOutput { paths })
    }
}
