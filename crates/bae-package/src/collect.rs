//! Asset collection: every `Asset` prim of a project, which of them the timeline
//! uses (directly or through nested comps), and the fonts text layers need.
//!
//! "Used" follows AE's *Collect Files*: with no roots, every comp, layer, clip or
//! panel of the project counts, so an asset is used when any prim references it.
//! With roots (selected comps), only those prims and whatever they reference —
//! pre-comps recursively — count. A reference is an `asset_ref` / `prim_ref` value,
//! static or keyframed, in the winning opinion of an attribute.

use bae_model::ColdSort as _;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use bae_model::{AssetFile, AttrSpec, PrimPath, PrimType, PrimView, Stage, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Attribute names read from `Asset` prims besides the file reference
/// (`bae_model::asset::attrs`).
pub mod attrs {
    pub const NAME: &str = "name";
    pub const KIND: &str = "kind";
    pub const SEQUENCE_PATTERN: &str = "sequence:pattern";
    pub const SEQUENCE_FIRST_FRAME: &str = "sequence:first_frame";
}

/// The `kind` of an `Asset` prim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    /// One file: a movie, a still, an audio file.
    Footage,
    /// An image sequence: one file per frame.
    Sequence,
    /// A solid color (no file).
    Solid,
    /// A placeholder for footage that does not exist yet (no file).
    Placeholder,
    /// A kind this build does not know (plugin assets); packed like footage.
    Other,
}

impl AssetKind {
    fn parse(token: Option<&str>) -> Self {
        match token {
            None | Some("footage") => AssetKind::Footage,
            Some("sequence") => AssetKind::Sequence,
            Some("solid") => AssetKind::Solid,
            Some("placeholder") => AssetKind::Placeholder,
            Some(_) => AssetKind::Other,
        }
    }
}

/// How an image sequence names its frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SequencePattern {
    /// File name with one `#` per padded digit, e.g. `shot_####.png`.
    pub pattern: Option<String>,
    /// First frame number.
    pub first_frame: i64,
}

/// One `Asset` prim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AssetEntry {
    pub path: PrimPath,
    /// Display name (`name` attribute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub kind: AssetKind,
    /// The file reference; `None` for solids, placeholders and assets that never
    /// had a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<AssetFile>,
    /// For image sequences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<SequencePattern>,
    /// For 3D models: where their pictures are looked for as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures: Option<PathBuf>,
    /// Prims (in scope) that reference this asset: layers, clips, panels …
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<PrimPath>,
}

impl AssetEntry {
    /// Read an asset prim.
    pub fn from_prim(prim: &PrimView<'_>) -> Self {
        let s = |n| prim.value(n).and_then(Value::as_str).map(str::to_owned);
        let kind = AssetKind::parse(prim.value(attrs::KIND).and_then(Value::as_str));
        let file = AssetFile::from_prim(prim);
        let sequence = (kind == AssetKind::Sequence).then(|| SequencePattern {
            pattern: s(attrs::SEQUENCE_PATTERN).filter(|p| !p.is_empty()),
            first_frame: match prim.value(attrs::SEQUENCE_FIRST_FRAME) {
                Some(Value::Int(v)) => *v,
                _ => 0,
            },
        });
        AssetEntry {
            path: prim.path().clone(),
            name: s(attrs::NAME),
            kind,
            file,
            sequence,
            pictures: s("model:pictures")
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
            users: Vec::new(),
        }
    }

    /// Whether anything in scope references the asset.
    pub fn is_used(&self) -> bool {
        !self.users.is_empty()
    }
}

/// A font used by text layers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FontUse {
    /// PostScript name, as stored in the text document.
    pub name: String,
    /// Text layers (in scope) that use it.
    pub users: Vec<PrimPath>,
}

/// What a project needs from outside its project data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Inventory {
    /// Every `Asset` prim of the project, in project order, used or not.
    pub assets: Vec<AssetEntry>,
    /// Fonts used in scope, sorted by name.
    pub fonts: Vec<FontUse>,
    /// Other projects referenced in scope (`Reference::project`).
    pub external_projects: Vec<String>,
    /// The comps in scope: every comp, or the roots and the comps they nest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comps: Vec<PrimPath>,
}

impl Inventory {
    pub fn asset(&self, path: &PrimPath) -> Option<&AssetEntry> {
        self.assets.iter().find(|a| &a.path == path)
    }

    pub fn used(&self) -> impl Iterator<Item = &AssetEntry> {
        self.assets.iter().filter(|a| a.is_used())
    }

    pub fn unused(&self) -> impl Iterator<Item = &AssetEntry> {
        self.assets.iter().filter(|a| !a.is_used())
    }
}

/// Scope of a collection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CollectOptions {
    /// Collect for these prims (usually comps) and everything they reference,
    /// recursively. Empty: the whole project.
    #[serde(default)]
    pub roots: Vec<PrimPath>,
}

/// Find the project's assets and fonts and who uses them.
pub fn collect(stage: &Stage, options: &CollectOptions) -> Inventory {
    let all = stage.traverse();
    let mut assets: Vec<AssetEntry> = Vec::new();
    let mut asset_index: BTreeMap<PrimPath, usize> = BTreeMap::new();
    for path in &all {
        if let Some(view) = stage.prim(path)
            && view.is_a(&PrimType::ASSET)
        {
            asset_index.insert(path.clone(), assets.len());
            assets.push(AssetEntry::from_prim(&view));
        }
    }
    // Masks that take their pixels from a Photoshop file name it themselves.
    let masks = all.iter().filter(|path| !asset_index.contains_key(*path));
    let masks = masks.filter_map(|path| {
        let mut mask = AssetEntry::from_prim(&stage.prim(path)?);
        mask.file.as_ref()?;
        mask.kind = AssetKind::Other;
        mask.users = vec![path.clone()];
        Some(mask)
    });
    assets.extend(masks);

    let mut fonts: BTreeMap<String, Vec<PrimPath>> = BTreeMap::new();
    let mut external: Vec<String> = Vec::new();
    let is_comp = |p: &PrimPath| stage.prim(p).is_some_and(|v| v.is_a(&PrimType::COMP));
    let mut comps: Vec<PrimPath> = Vec::new();
    let mut by_name: HashMap<String, Vec<PrimPath>> = HashMap::new();
    for path in &all {
        if (is_comp(path) || asset_index.contains_key(path))
            && let Some(view) = stage.prim(path)
        {
            let name = view
                .value(attrs::NAME)
                .and_then(Value::as_str)
                .unwrap_or(path.name());
            by_name
                .entry(name.to_owned())
                .or_default()
                .push(path.clone());
        }
    }
    let mut uncertain = None;
    let mut visit = |view: &PrimView<'_>, follow: &mut Vec<PrimPath>| {
        for r in view.references() {
            if let Some(key) = &r.project {
                if !external.contains(key) {
                    external.push(key.clone());
                }
            } else if let Some(&i) = asset_index.get(&r.prim) {
                if !assets[i].users.contains(view.path()) {
                    assets[i].users.push(view.path().clone());
                }
            } else {
                follow.push(r.prim.clone());
            }
        }
        for name in view.attr_names() {
            let Some(spec) = view.attr(name) else {
                continue;
            };
            if let Some(expr) = &spec.expression {
                let mut found = Vec::new();
                if !named_items(&expr.source, &mut found) {
                    uncertain = Some(view.path().clone());
                }
                for name in found {
                    if let Some(paths) = by_name.get(&name) {
                        for path in paths {
                            if let Some(&i) = asset_index.get(path) {
                                let users = &mut assets[i].users;
                                if !users.contains(view.path()) {
                                    users.push(view.path().clone());
                                }
                            } else {
                                follow.push(path.clone());
                            }
                        }
                    } else {
                        uncertain = Some(view.path().clone());
                    }
                }
            }
            for value in values(spec) {
                match value {
                    Value::AssetRef(target) | Value::PrimRef(target) => {
                        if let Some(&i) = asset_index.get(target) {
                            let users = &mut assets[i].users;
                            if !users.contains(view.path()) {
                                users.push(view.path().clone());
                            }
                        } else {
                            follow.push(target.clone());
                        }
                    }
                    Value::TextDocument(doc) => {
                        for style in std::iter::once(&doc.style)
                            .chain(doc.runs.iter().map(|r| &r.style))
                            .filter(|s| !s.font.is_empty())
                        {
                            let users = fonts.entry(style.font.clone()).or_default();
                            if !users.contains(view.path()) {
                                users.push(view.path().clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    };

    if options.roots.is_empty() {
        comps = all.iter().filter(|p| is_comp(p)).cloned().collect();
        let mut ignored = Vec::new();
        for path in &all {
            if let Some(view) = stage.prim(path) {
                visit(&view, &mut ignored);
            }
            ignored.clear();
        }
    } else {
        // Breadth-first over subtrees: roots first, then whatever they reference
        // (pre-comps, nested pre-comps …). Each subtree is scanned once.
        let mut queue: Vec<PrimPath> = options.roots.clone();
        let mut scanned: HashSet<PrimPath> = HashSet::new();
        while let Some(root) = queue.pop() {
            if asset_index.contains_key(&root)
                || scanned.iter().any(|s| s.is_prefix_of(&root))
                || !stage.has_prim(&root)
            {
                continue;
            }
            scanned.insert(root.clone());
            let mut stack = vec![root];
            let mut follow = Vec::new();
            while let Some(path) = stack.pop() {
                if let Some(view) = stage.prim(&path) {
                    if view.is_a(&PrimType::COMP) && !comps.contains(&path) {
                        comps.push(path.clone());
                    }
                    visit(&view, &mut follow);
                }
                stack.extend(stage.children(&path));
            }
            queue.extend(follow);
        }
    }

    if let Some(user) = uncertain {
        if !options.roots.is_empty() {
            return collect(stage, &CollectOptions::default());
        }
        for a in &mut assets {
            if !a.users.contains(&user) {
                a.users.push(user.clone());
            }
        }
    }
    for i in 0..assets.len() {
        let path = &assets[i].path;
        if path.name() == bae_model::asset::PROXY_PRIM
            && let Some(parent) = path.parent()
        {
            if let Some(&original) = asset_index.get(&parent) {
                let mut users = assets[original].users.clone();
                for user in &assets[i].users {
                    if !users.contains(user) {
                        users.push(user.clone());
                    }
                }
                assets[original].users.clone_from(&users);
                assets[i].users = users;
            } else if comps.contains(&parent) {
                assets[i].users.push(parent);
            }
        }
    }
    external.cold_sort();
    Inventory {
        assets,
        fonts: fonts
            .into_iter()
            .map(|(name, users)| FontUse { name, users })
            .collect(),
        external_projects: external,
        comps,
    }
}

/// The static value and every keyframe value of an opinion.
fn values(spec: &AttrSpec) -> impl Iterator<Item = &Value> {
    spec.value
        .iter()
        .chain(spec.keyframes.values().map(|k| &k.value))
}

/// Ask the same lexer that colours expressions. A non-literal lookup, indirect
/// call or access by project index can select any item after a reduction.
fn named_items(source: &str, names: &mut Vec<String>) -> bool {
    use bae_anim::ExpressionToken;
    let tokens: Vec<_> = bae_anim::expression_tokens(source)
        .into_iter()
        .filter(|(_, kind)| *kind != ExpressionToken::Comment)
        .map(|(range, _)| &source[range])
        .collect();
    for (i, &token) in tokens.iter().enumerate() {
        match token {
            "footage" | "comp" => {
                let ["(", arg, ")", ..] = &tokens[i + 1..] else {
                    return false;
                };
                let Some(name) = literal(arg) else {
                    return false;
                };
                names.push(name);
            }
            "thisProject"
                if tokens.get(i + 1..i + 4) == Some(&[".", "item", "("])
                    && tokens.get(i + 5) == Some(&")") =>
            {
                let Some(name) = literal(tokens[i + 4]) else {
                    return false;
                };
                names.push(name);
            }
            "thisProject" | "eval" | "Function" | "globalThis" => return false,
            "this" if tokens.get(i + 1) == Some(&"[") => return false,
            s if s.starts_with('\x60') && s.contains("$") => return false,
            _ => {}
        }
    }
    true
}

pub(crate) fn literal(token: &str) -> Option<String> {
    let quote = token.chars().next()?;
    if !matches!(quote, '\'' | '"' | '\x60') {
        return None;
    }
    let inner = token.strip_prefix(quote)?.strip_suffix(quote)?;
    if inner.contains('$') && quote == '\x60' {
        return None;
    }
    if !inner.contains('\\') {
        return Some(inner.into());
    }
    if quote == '"' {
        return serde_json::from_str(token).ok();
    }
    let mut result = String::new();
    let mut input = inner.chars();
    while let Some(c) = input.next() {
        result.push(if c == '\\' {
            let next = input.next()?;
            if !matches!(next, '\\' | '/' | '\'' | '"') {
                return None;
            }
            next
        } else {
            c
        });
    }
    Some(result)
}
