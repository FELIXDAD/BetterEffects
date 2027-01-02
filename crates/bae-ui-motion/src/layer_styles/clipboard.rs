//! Timeline style headings share one effect prim on each layer. Keep its
//! parameter specs together, including keys and disabled expressions.
use super::*;
use crate::session::{KeyClipboard, Session};
use bae_motion::{CopiedContent, query};

pub(crate) fn is_style(item: &CopiedContent) -> bool {
    item.path.name() == styles::PRIM && item.path.parent() == item.path.layer()
}

pub(crate) fn copy(stage: &Stage, s: &Session, layers: &[PrimPath]) -> Vec<CopiedContent> {
    let mut out = Vec::new();
    for layer in layers {
        let root = format!("{layer}#styles");
        let all = s.selected_groups.contains(&root);
        let prefix = format!("{root}#");
        let groups: Vec<_> = s
            .selected_groups
            .iter()
            .filter_map(|row| row.strip_prefix(&prefix))
            .filter_map(|token| {
                styles::group(if token == "advanced" {
                    "blendingOptions"
                } else {
                    token
                })
            })
            .map(|g| g.enabled / 100)
            .collect();
        if !all && groups.is_empty() {
            continue;
        }
        let Some(path) = styles::effective_styles(stage, layer) else {
            continue;
        };
        let Some(mut item) = bae_motion::copy_content(stage, &[path]).pop() else {
            continue;
        };
        let Ok(local) = layer.child(styles::PRIM) else {
            continue;
        };
        item.path = local;
        item.tree.children.clear();
        let attrs = &mut item.tree.spec.attrs;
        attrs.retain(|name, _| {
            (all && name == "enabled")
                || param_id(name).is_some_and(|id| all || groups.contains(&(id / 100)))
        });
        if all {
            attrs
                .entry("enabled".into())
                .or_insert_with(|| bae_model::AttrSpec::with_value(Value::Bool(true)));
        }
        if !attrs.is_empty() {
            out.push(item);
        }
    }
    out
}

/// Cutting a style turns it off, without removing its values or animation.
pub(crate) fn cut(cx: &mut PanelContext<'_>, s: &mut Session) -> bool {
    if !s.selected_groups.iter().any(|g| g.contains("#styles"))
        || !s.content_clipboard.iter().any(is_style)
    {
        return false;
    }
    let mut effects = Vec::new();
    cx.one_step(|cx| {
        for item in &s.content_clipboard {
            if !is_style(item) {
                if bae_motion::effect::layer_of_effect(&item.path).is_some() {
                    effects.push(&item.path);
                }
                continue;
            }
            if !cx.stage.has_prim(&item.path)
                && let Some(layer) = item.path.parent()
            {
                cx.invoke_with(
                    "layer.styles",
                    crate::args!({"layers":[layer],"operation":"convert"}),
                );
            }
            for attr in item.tree.spec.attrs.keys().filter(|a| {
                a.as_str() == "enabled" || param_id(a).is_some_and(|id| id != 0 && id % 100 == 0)
            }) {
                cx.invoke_with(
                    "attr.set",
                    crate::args!({"path":item.path,"attr":attr,"value":Value::Bool(false)}),
                );
            }
        }
        if !effects.is_empty() {
            cx.invoke_with("effect.remove", crate::args!({"effects":effects}));
        }
    });
    s.selected_groups.clear();
    s.selected_effects.clear();
    true
}

fn takes(stage: &Stage, layer: &PrimPath) -> bool {
    !matches!(
        query::layer_kind(stage, layer).as_deref(),
        Some("camera" | "light" | "null")
    )
}

pub(crate) fn paste(cx: &mut PanelContext<'_>, s: &Session, layers: &[PrimPath]) {
    let targets: Vec<_> = layers.iter().filter(|l| takes(cx.stage, l)).collect();
    if targets.is_empty() {
        why::say(
            cx,
            crate::actions::ids::PASTE,
            why::not_taken(cx.stage, s, crate::actions::ids::PASTE),
        );
        return;
    }
    let mut effects = Vec::new();
    cx.one_step(|cx| {
        for item in &s.content_clipboard {
            if is_style(item) {
                let attrs = &item.tree.spec.attrs;
                cx.invoke_with(
                    "layer.styles",
                    crate::args!({
                        "layers": targets, "operation": "paste",
                        "attrs": attrs, "replace": attrs.contains_key("enabled")
                    }),
                );
            } else if bae_motion::effect::layer_of_effect(&item.path).is_some() {
                effects.push(&item.tree);
            }
        }
        if !effects.is_empty() {
            cx.invoke_with(
                "effect.paste",
                crate::args!({"layers": targets, "effects": effects, "selected": s.selected_effects}),
            );
        }
    });
}

/// A pasted property or key makes its missing group with the usual defaults.
pub(crate) fn missing_group(stage: &Stage, path: &PrimPath, attr: &str) -> Option<&'static str> {
    if path.name() != styles::PRIM {
        return None;
    }
    let layer = path.parent()?;
    if !query::is_layer(stage, &layer) || !takes(stage, &layer) || query::is_locked(stage, &layer) {
        return None;
    }
    let id = param_id(attr)?;
    let group = styles::GROUPS
        .iter()
        .find(|g| g.enabled == id || g.fields.iter().any(|f| f.id == id))?;
    query::attr_spec(stage, path, &param_attr(group.enabled))
        .is_none()
        .then_some(group.token)
}

pub(crate) fn prepare(cx: &mut PanelContext<'_>, items: &[bae_motion::PasteKeysItem]) {
    let mut missing = std::collections::BTreeSet::new();
    for item in items {
        if let Some(style) = missing_group(cx.stage, &item.path, &item.attr)
            && let Some(layer) = item.path.parent()
            && missing.insert((layer.clone(), style))
        {
            cx.invoke_with(
                "layer.styles",
                crate::args!({"layers":[layer],"operation":"add","style":style}),
            );
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Transfer {
    Styles(Vec<CopiedContent>),
    Properties(KeyClipboard),
}

impl Transfer {
    fn from_session(s: &Session) -> Option<Self> {
        if s.content_clipboard.iter().any(is_style) {
            Some(Self::Styles(s.content_clipboard.clone()))
        } else {
            let keys = s.clipboard.as_ref()?;
            (!keys.props.is_empty() && keys.props.iter().all(|p| p.rel == styles::PRIM))
                .then(|| Self::Properties(keys.clone()))
        }
    }

    fn install(self, s: &mut Session) -> bool {
        match self {
            Self::Styles(items)
                if items.iter().any(is_style)
                    && items.iter().all(|i| {
                        is_style(i) || bae_motion::effect::layer_of_effect(&i.path).is_some()
                    }) =>
            {
                s.content_clipboard = items;
                s.clipboard = None;
            }
            Self::Properties(keys)
                if !keys.props.is_empty()
                    && keys.props.iter().all(|p| {
                        p.rel == styles::PRIM && param_id(&p.attr).is_some() && !p.keys.is_empty()
                    }) =>
            {
                s.clipboard = Some(keys);
                s.content_clipboard.clear();
            }
            _ => return false,
        }
        s.layer_clipboard.clear();
        s.expression_clipboard.clear();
        s.item_clipboard.clear();
        true
    }
}

pub(crate) fn publish(s: &Session) {
    if let Some(board) = &s.artwork.source
        && let Some(clip) = Transfer::from_session(s)
        && let Ok(bytes) = serde_json::to_vec(&clip)
    {
        board.write_styles(bytes);
    }
}

pub(crate) fn receive(s: &mut Session) {
    if let Some(board) = s.artwork.other_styles()
        && let Some(bytes) = board.read_styles()
        && let Ok(clip) = bae_model::read_json::<Transfer>(&bytes)
        && clip.install(s)
    {
        s.artwork.copied_here();
    }
}
