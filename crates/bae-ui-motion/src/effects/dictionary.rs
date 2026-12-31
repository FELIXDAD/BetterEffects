//! Effect dictionaries and per-vendor language settings. Only the legacy format
//! explicitly opts into sharing translations between unrelated effects.
pub mod editor;
mod personal;
pub(crate) use personal::install;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};

use bae_model::EffectDef;
use bae_model::effect::ParamKind;
use serde_json::Value;

/// Categories shown in the per-vendor settings. Group headings are parameters.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Category {
    EffectName,
    ParameterName,
    PopupOption,
    ButtonAndLabel,
}

const CC: &str = "cc";

// The panel switch temporarily bypasses the dictionary for this session.
// Keep the settings table intact, including each vendor's exclusions.
static SHOW_TRANSLATIONS: AtomicBool = AtomicBool::new(true);

pub(crate) fn showing_translations() -> bool {
    SHOW_TRANSLATIONS.load(Ordering::Relaxed)
}

pub(crate) fn toggle_translations() {
    SHOW_TRANSLATIONS.fetch_xor(true, Ordering::Relaxed);
    invalidate();
}

fn selected(vendor: &str, category: Category) -> bool {
    showing_translations() && enabled(vendor, category)
}

static SELECTIONS: LazyLock<RwLock<bae_prefs::EffectTranslations>> = LazyLock::new(RwLock::default);

pub fn default_enabled(vendor: &str, category: Category) -> bool {
    bae_prefs::EffectTranslations::defaults(vendor)[category as usize]
}

pub fn enabled(vendor: &str, category: Category) -> bool {
    SELECTIONS.read().unwrap().row(vendor)[category as usize]
}

pub fn set_enabled(vendor: &str, category: Category, on: bool) {
    SELECTIONS
        .write()
        .unwrap()
        .vendors
        .entry(vendor.into())
        .or_insert_with(|| bae_prefs::EffectTranslations::defaults(vendor))[category as usize] = on;
    invalidate();
}

pub fn configure(store: &bae_prefs::PrefsStore) {
    fn apply(prefs: &bae_prefs::Preferences) {
        let next = prefs.effect_translations();
        let mut current = SELECTIONS.write().unwrap();
        if *current != next {
            SHOW_TRANSLATIONS.store(next.enabled, Ordering::Relaxed);
            *current = next;
            invalidate();
        }
    }
    apply(&store.current());
    store.subscribe(apply);
}

const OTHER: &str = "other-plugins";

/// Keep families distinct even if a publisher ships several suites. For an
/// unrecognized plug-in the category comes from its own registration.
fn family(def: &EffectDef) -> &str {
    let name = def.match_name.as_str();
    if name.starts_with("S_") || def.category.starts_with("Sapphire") {
        "boris-fx"
    } else if name.starts_with("BCC ") || def.category.starts_with("BCC ") {
        "Boris FX · Continuum"
    } else if name.starts_with("tc ")
        || name.starts_with("Trapcode ")
        || def.category.contains("Trapcode")
    {
        "Maxon · Trapcode"
    } else if name.starts_with("Deep Glow") || name == "PEDG2" {
        "plugin-everything"
    } else if name.starts_with("Twixtor") {
        "RE:Vision Effects"
    } else if name == "Optical Flares" {
        "Video Copilot"
    } else if super::standard_category(super::listed_category(&def.category)) {
        OTHER
    } else {
        &def.category
    }
}

pub fn installed() -> Vec<(String, String)> {
    let Some(registries) = super::global() else {
        return vec![];
    };
    let mut families = std::collections::BTreeMap::new();
    let mut other = None;
    for entry in registries.defs.snapshot().iter() {
        let def = entry.item();
        if def
            .plugin
            .as_ref()
            .is_none_or(|p| p.id != bae_aex::catalog::OWNER)
            || crate::catalog::ae_effect(&def.match_name).is_some()
        {
            continue;
        }
        if let Some(id) = personal::vendor(def) {
            if id == OTHER {
                other = Some((id.to_owned(), bae_ui::tr("Other Plug-ins").to_owned()));
                continue;
            }
            let label = match id {
                "boris-fx" => "Boris FX · Sapphire",
                "plugin-everything" => "Plugin Everything",
                _ => id,
            };
            families.insert(label.to_owned(), id.to_owned());
        }
    }
    families
        .into_iter()
        .map(|(name, id)| (id, name))
        .chain(other)
        .collect()
}

pub(super) fn menu_title(spec: bae_ui::MenuItemSpec, match_name: &str) -> bae_ui::MenuItemSpec {
    let Some((_, effect)) = BUNDLED.effects.get(match_name) else {
        return spec;
    };
    let Some(term) = effect.terms.get(&Text::Name) else {
        return spec;
    };
    if spec.title != term.source {
        return spec;
    }
    let id = match_name.to_owned();
    spec.label_when(move |_| lookup(&id, Text::Name, &term.source))
}

pub(super) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Text {
    Name,
    Parameter(u32),
    Option(u32, usize),
    Caption(u32),
    Checkbox(u32),
    OptionsButton,
}

impl Text {
    fn category(self) -> Category {
        match self {
            Self::Name => Category::EffectName,
            Self::Parameter(_) => Category::ParameterName,
            Self::Option(..) => Category::PopupOption,
            Self::Caption(_) | Self::Checkbox(_) | Self::OptionsButton => Category::ButtonAndLabel,
        }
    }
}

// Use the built-in catalog, including obsolete effects. Some match names
// (e.g. CSRainfall) don't start with CC, and plug-ins can use similar names.
static CC_EFFECTS: LazyLock<HashMap<&str, &EffectDef>> = LazyLock::new(|| {
    bae_effects::builtins()
        .iter()
        .map(|fx| fx.def())
        .filter(|def| def.name.starts_with("CC "))
        .map(|def| (def.match_name.as_str(), def))
        .collect()
});

// Count Unicode scalar values, not UTF-8 bytes.
fn valid(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= limit && !s.chars().any(char::is_control)
}

#[derive(Default)]
struct Titles {
    exact: HashMap<String, Label>,
    folded: HashMap<String, Option<String>>,
}

impl Titles {
    fn insert(&mut self, label: Label) {
        let key = &label.source;
        let text = &label.value;
        if !valid(key, 256) || !valid(text, 128) {
            return;
        }
        self.folded
            .entry(key.to_ascii_lowercase())
            .and_modify(|v| {
                if v.as_ref()
                    .and_then(|key| self.exact.get(key))
                    .is_none_or(|old| old.value != *text)
                {
                    *v = None;
                }
            })
            .or_insert_with(|| Some(key.to_owned()));
        self.exact.insert(key.to_owned(), label);
    }

    fn title(&self, name: &str) -> Option<&Label> {
        self.exact.get(name).or_else(|| {
            self.exact
                .get(self.folded.get(&name.to_ascii_lowercase())?.as_ref()?)
        })
    }

    fn caption(&self, name: &str) -> Option<Caption<'_>> {
        if let Some(text) = self.title(name) {
            return Some(Caption::translated(text));
        }
        // An ambiguous full title must not fall through to an unnumbered one.
        if self.folded.contains_key(&name.to_ascii_lowercase()) {
            return None;
        }
        let (number, title) = name.split_once(". ")?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let term = self.title(title)?;
        Some(Caption {
            value: format!("{number}. {}", term.value),
            term: Some(Cow::Borrowed(term)),
        })
    }
}

// Keep the matched entry with its display value. Hover must obey exactly
// the same version, type, dynamic-state and language checks as the row.
struct Caption<'a> {
    value: String,
    term: Option<Cow<'a, Label>>,
}

impl<'a> Caption<'a> {
    fn original(source: &str) -> Self {
        Self {
            value: source.into(),
            term: None,
        }
    }
    fn translated(term: &'a Label) -> Self {
        Self {
            value: term.value.clone(),
            term: Some(Cow::Borrowed(term)),
        }
    }

    fn tooltip(&self, source: &str) -> Option<String> {
        let term = self.term.as_ref()?;
        if term.note.is_empty() {
            return Some(source.to_owned());
        }
        let original = if source.split_once(". ").is_some_and(|(n, rest)| {
            !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && rest.eq_ignore_ascii_case(&term.source)
        }) {
            source
        } else {
            &term.source
        };
        Some(format!("{original}\n{}", term.note))
    }
}

#[derive(Clone)]
struct Label {
    source: String,
    value: String,
    note: String,
}

impl Label {
    fn read(data: &Value) -> Option<Self> {
        let source = data["source"].as_str()?;
        let value = data["value"].as_str()?;
        let note = data["note"].as_str()?;
        (valid(source, 256) && valid(value, 128) && valid(note, 512)).then(|| Self {
            source: source.into(),
            value: value.into(),
            note: note.into(),
        })
    }
}

// PF_Param_* (EffectParamDef.flags.ae_type). The UI's normalized slider
// kind alone cannot distinguish FixedSlider from FloatSlider.
fn ae_type(name: &str) -> Option<u8> {
    Some(match name {
        "Layer" => 0,
        "IntSlider" => 1,
        "FixedSlider" => 2,
        "Angle" => 3,
        "Checkbox" => 4,
        "Color" => 5,
        "Point" => 6,
        "Popup" => 7,
        "NoData" => 9,
        "FloatSlider" => 10,
        "ArbitraryData" => 11,
        "Path" => 12,
        "GroupStart" => 13,
        "GroupEnd" => 14,
        "Button" => 15,
        "Point3D" => 18,
        _ => return None,
    })
}

// Built-ins have model kinds but no AE type byte. Only accept the
// corresponding kind and require the exact English source as well.
fn builtin_type(kind: &ParamKind) -> Option<u8> {
    Some(match kind {
        ParamKind::Layer => 0,
        ParamKind::Slider { integer: true, .. } => 1,
        ParamKind::Slider { integer: false, .. } => 10,
        ParamKind::Angle => 3,
        ParamKind::Checkbox => 4,
        ParamKind::Color => 5,
        ParamKind::Point => 6,
        ParamKind::Popup { .. } => 7,
        ParamKind::ArbitraryData => 11,
        ParamKind::Path => 12,
        ParamKind::GroupStart => 13,
        ParamKind::GroupEnd => 14,
        ParamKind::Button => 15,
        ParamKind::Point3d => 18,
        _ => return None,
    })
}

struct Effect {
    version: String,
    count: usize,
    // Keep rejected IDs so they never fall through to a name-only match.
    kinds: HashMap<u32, Option<u8>>,
    terms: HashMap<Text, Label>,
    fallback: Titles,
}

impl Effect {
    fn read(data: &Value) -> Option<Self> {
        let version = data["version"].as_str()?;
        let count = usize::try_from(data["paramCount"].as_u64()?).ok()?;
        if !valid(version, 64) || count == 0 {
            return None;
        }
        let mut kinds = HashMap::new();
        let mut terms = HashMap::new();
        let mut add = |key, data: &Value| {
            if let Some(label) = Label::read(data) {
                terms.insert(key, label);
            }
        };
        add(Text::Name, &data["name"]);
        add(Text::OptionsButton, &data["optionsButton"]);
        for (key, param) in data["params"].as_object()? {
            let Ok(id) = key.parse::<u32>() else { continue };
            if key != &id.to_string() || id == 0 {
                continue;
            }
            kinds.insert(id, param["type"].as_str().and_then(ae_type));
            add(Text::Parameter(id), &param["label"]);
            add(Text::Caption(id), &param["caption"]);
            add(Text::Checkbox(id), &param["checkbox"]);
            if let Some(options) = param["options"].as_object() {
                for (index, term) in options {
                    if let Ok(n) = index.parse::<usize>()
                        && n > 0
                        && index == &n.to_string()
                    {
                        add(Text::Option(id, n), term);
                    }
                }
            }
        }
        let mut fallback = Titles::default();
        if let Some(entries) = data["fallback"]["label"].as_object() {
            for (source, term) in entries {
                if let Some(label) = Label::read(term)
                    && &label.source == source
                {
                    fallback.insert(label);
                }
            }
        }
        Some(Self {
            version: version.into(),
            count,
            kinds,
            terms,
            fallback,
        })
    }

    fn translate(&self, def: &EffectDef, key: Text, source: &str) -> Option<Caption<'_>> {
        let id = match key {
            Text::Name | Text::OptionsButton => {
                let label = self.terms.get(&key)?;
                return (source == label.source).then(|| Caption::translated(label));
            }
            Text::Parameter(id) | Text::Caption(id) | Text::Checkbox(id) | Text::Option(id, _) => {
                id
            }
        };
        let param = def.param(id)?;
        let version = def.plugin.as_ref().map(|p| p.version.as_str());
        let same = version == Some(self.version.as_str()) && self.count == def.params.len();
        let Some(kind) = self.kinds.get(&id) else {
            if key != Text::Parameter(id) {
                return None;
            }
            return if same {
                self.fallback.caption(source)
            } else {
                self.fallback.exact.get(source).map(Caption::translated)
            };
        };
        let actual = if def.plugin.is_none() {
            builtin_type(&param.kind)
        } else {
            param.flags.ae_type
        };
        if actual.is_none() || actual != *kind {
            return None;
        }
        let label = self.terms.get(&key)?;
        // Only a stable ID on an unchanged layout can repair a bad native
        // translation. Dynamic captions and menu items always need the source.
        let positional = id
            .checked_sub(1)
            .and_then(|i| def.params.get(i as usize))
            .is_some_and(|p| p.id == id);
        let by_id = key == Text::Parameter(id)
            && !positional
            && version != Some("0.0.0-dev+0")
            && same
            && source == param.name
            && param.flags.former_id.is_none();
        (by_id || label.source == source).then(|| Caption::translated(label))
    }
}

enum Dictionary {
    Legacy(Titles),
    Scoped {
        vendor: String,
        effects: HashMap<String, Effect>,
    },
}

impl Dictionary {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let data: Value = serde_json::from_slice(bytes).ok()?;
        if data.get("schemaVersion").is_none() && data.get("effects").is_none() {
            if !data["enabled"].as_bool()? {
                return None;
            }
            let mut titles = Titles::default();
            for (name, value) in data["titles"].as_object()? {
                if let Some(text) = value.as_str() {
                    titles.insert(Label {
                        source: name.clone(),
                        value: text.into(),
                        note: String::new(),
                    });
                }
            }
            return Some(Self::Legacy(titles));
        }
        if data["schemaVersion"].as_u64()? != 1
            || data["locale"] != "zh-CN"
            || data["revision"].as_u64()? == 0
            || !valid(data["vendor"]["id"].as_str()?, 64)
            || !valid(data["vendor"]["name"].as_str()?, 128)
        {
            return None;
        }
        let mut effects = HashMap::new();
        for (name, effect) in data["effects"].as_object()? {
            if valid(name, 256)
                && let Some(effect) = Effect::read(effect)
            {
                effects.insert(name.clone(), effect);
            }
        }
        Some(Self::Scoped {
            vendor: data["vendor"]["id"].as_str()?.into(),
            effects,
        })
    }

    fn translate(
        &self,
        def: &EffectDef,
        key: Text,
        source: &str,
        selected: impl Fn(&str, Category) -> bool,
    ) -> Option<Caption<'_>> {
        let builtin_cc = def.plugin.is_none() && CC_EFFECTS.contains_key(def.match_name.as_str());
        if !builtin_cc && def.plugin.as_ref()?.id != bae_aex::catalog::OWNER {
            return None;
        }
        match self {
            Self::Legacy(titles) => {
                if builtin_cc || !matches!(key, Text::Parameter(_)) {
                    return None;
                }
                if !selected("legacy", key.category()) {
                    return Some(Caption::original(source));
                }
                titles.caption(source)
            }
            Self::Scoped { vendor, effects } => {
                if builtin_cc != (vendor == CC) {
                    return None;
                }
                let effect = effects.get(&def.match_name)?;
                if !selected(vendor, key.category()) {
                    return Some(Caption::original(source));
                }
                effect.translate(def, key, source)
            }
        }
    }

    #[cfg(test)]
    fn caption(&self, def: &EffectDef, id: u32, name: &str) -> Option<String> {
        self.translate(def, Text::Parameter(id), name, default_enabled)
            .map(|c| c.value)
    }
}

static PACK: bae_gpu::Pack = bae_gpu::Pack::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/dictionary.deflate"
)));

struct Bundled {
    effects: HashMap<String, (String, Effect)>,
    common: HashMap<String, Label>,
    blend_modes: HashMap<String, Label>,
    keep: std::collections::HashSet<String>,
}

static BUNDLED: LazyLock<Bundled> = LazyLock::new(|| {
    let mut effects = HashMap::new();
    for file in ["cc", "boris-fx", "plugin-everything"] {
        let Some(Dictionary::Scoped {
            vendor,
            effects: entries,
        }) = Dictionary::parse(PACK.file(file))
        else {
            continue;
        };
        for (name, entry) in entries {
            effects.insert(name, (vendor.clone(), entry));
        }
    }
    #[derive(serde::Deserialize, Default)]
    struct Terms {
        controls: HashMap<String, String>,
        blend_modes: HashMap<String, String>,
    }
    let terms: Terms = serde_json::from_slice(PACK.file("common")).unwrap_or_default();
    let labels = |terms: HashMap<String, String>| {
        terms
            .into_iter()
            .map(|(source, value)| {
                (
                    source.clone(),
                    Label {
                        source,
                        value,
                        note: String::new(),
                    },
                )
            })
            .collect()
    };
    let keep = serde_json::from_slice(PACK.file("keep")).unwrap_or_default();
    Bundled {
        effects,
        common: labels(terms.controls),
        blend_modes: labels(terms.blend_modes),
        keep,
    }
});

static LOCAL: LazyLock<Option<Dictionary>> = LazyLock::new(|| {
    let path = std::env::var_os("BAE_AEX_PARAMETER_DICTIONARY")?;
    Dictionary::parse(&std::fs::read(path).ok()?)
});

pub(crate) fn can_switch() -> bool {
    super::chinese() && SELECTIONS.read().unwrap().enabled
}

// The editor needs the default even when translations are temporarily hidden.
fn base(def: &EffectDef, key: Text, source: &str) -> Option<Caption<'static>> {
    if BUNDLED.keep.contains(source) {
        return None;
    }
    let local = LOCAL
        .as_ref()
        .and_then(|d| d.translate(def, key, source, |_, _| true));
    let entry = BUNDLED.effects.get(&def.match_name);
    let text = local.or_else(|| {
        let (vendor, effect) = entry?;
        let owner = def.plugin.as_ref().map(|p| p.id.as_str());
        if (vendor == CC && owner.is_none())
            || (vendor != CC && owner == Some(bae_aex::catalog::OWNER))
        {
            return effect.translate(def, key, source);
        }
        None
    });
    if let Some(text) = text {
        return text
            .term
            .as_ref()
            .is_none_or(|t| !BUNDLED.keep.contains(&t.source))
            .then_some(text);
    }
    if def.plugin.is_some() && key != Text::Name {
        let term = BUNDLED.common.get(source).or_else(|| match key {
            Text::Option(..) => BUNDLED.blend_modes.get(source),
            _ => None,
        });
        return term.map(Caption::translated);
    }
    None
}

// Personal entries have already been checked. A bare caption is never a key
// into the UI dictionary, even with translations off or for an unknown vendor.
fn plugin_text(def: &EffectDef, key: Text, source: &str) -> Caption<'static> {
    let vendor = personal::vendor(def).unwrap_or("plugin");
    if selected(vendor, key.category())
        && let Some(text) = base(def, key, source)
    {
        return text;
    }
    Caption::original(source)
}

fn resolve(match_name: &str, key: Text, source: &str) -> Option<Caption<'static>> {
    if !super::chinese() {
        return None;
    }
    if let Some(caption) = personal::caption(match_name, key, source) {
        return Some(caption);
    }
    if let Some(def) = CC_EFFECTS.get(match_name) {
        if super::definition(match_name)
            .is_some_and(|d| d.plugin.is_some() || d.match_name != match_name)
        {
            return None;
        }
        return Some(plugin_text(def, key, source));
    }
    if crate::catalog::ae_effect(match_name).is_some() {
        return None;
    }
    let def = super::definition(match_name)?;
    (def.plugin.as_ref()?.id == bae_aex::catalog::OWNER && def.match_name == match_name)
        .then(|| plugin_text(&def, key, source))
}

pub(super) fn lookup(match_name: &str, key: Text, source: &str) -> Option<String> {
    resolve(match_name, key, source).map(|caption| caption.value)
}

// Timeline layers reuse a plug-in definition. Cache its fixed labels together;
// instance-specific names and hover notes always follow the live control.
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn invalidate() {
    REVISION.fetch_add(1, Ordering::Release);
}

type Fixed = std::sync::Arc<HashMap<u32, String>>;
pub(crate) fn fixed_labels(match_name: &str) -> Option<Fixed> {
    if !super::chinese() {
        return None;
    }
    let def = super::definition(match_name)?;
    if def.plugin.as_ref()?.id != bae_aex::catalog::OWNER || def.match_name != match_name {
        return None;
    }
    type EffectLabels = (std::sync::Weak<EffectDef>, Fixed);
    #[derive(Default)]
    struct Labels {
        revision: u64,
        effects: HashMap<String, EffectLabels>,
    }
    thread_local! {
        static CACHE: std::cell::RefCell<Labels> = std::cell::RefCell::default();
    }
    CACHE.with_borrow_mut(|cache| {
        let revision = REVISION.load(Ordering::Acquire);
        if revision != cache.revision {
            cache.effects.clear();
            cache.revision = revision;
        }
        let name = &def.match_name;
        if let Some((owner, labels)) = cache.effects.get(name)
            && owner.as_ptr() == std::sync::Arc::as_ptr(&def)
        {
            return Some(labels.clone());
        }
        if cache.effects.len() >= 128 {
            cache.effects.clear();
        }
        let labels: HashMap<_, _> = def
            .params
            .iter()
            .map(|p| (p.id, super::param_label(name, p)))
            .collect();
        let labels = std::sync::Arc::new(labels);
        cache.effects.insert(
            name.clone(),
            (std::sync::Arc::downgrade(&def), labels.clone()),
        );
        Some(labels)
    })
}

/// Also index the alternative spelling when translations are off.
pub(super) fn alternate(match_name: &str, shown: &str) -> Option<&'static str> {
    let (_, effect) = BUNDLED.effects.get(match_name)?;
    let term = effect.terms.get(&Text::Name)?;
    if shown == term.source {
        Some(&term.value)
    } else if shown == term.value {
        Some(&term.source)
    } else {
        None
    }
}

fn tips_enabled(resources: &bae_app::Resources) -> bool {
    resources
        .get::<std::sync::Arc<bae_prefs::PrefsStore>>()
        .is_none_or(|store| {
            let prefs = store.current();
            prefs.bool("appearance.show_tool_tips")
                && prefs.bool(bae_prefs::keys::EFFECT_DICTIONARY_TIPS)
        })
}

pub(super) fn hover(
    resources: &bae_app::Resources,
    response: &egui::Response,
    match_name: &str,
    key: Text,
    source: &str,
) {
    if response.contains_pointer()
        && showing_translations()
        && tips_enabled(resources)
        && let Some(tip) =
            resolve(match_name, key, source).and_then(|caption| caption.tooltip(source))
    {
        response.clone().on_hover_text(tip);
    }
}

#[cfg(test)]
pub(super) fn check_cached_labels(dirs: &bae_platform::AppDirs) {
    use personal::{Entry, Store};
    let mut def = tests::glow();
    def.match_name = "Label Test".into();
    def.category = "Label Vendor".into();
    def.params.truncate(2);
    def.params[0].name = "Flow".into();
    def.params[1].name = "Opacity".into();
    let mut row = Entry::new(&def, &def.params[0]).unwrap();
    row.value = "个人译文".into();
    let name = def.match_name.clone();
    super::global()
        .unwrap()
        .defs
        .register(
            bae_app::Owner::plugin(bae_aex::catalog::OWNER),
            bae_render::effect::registry_id(&name),
            def,
        )
        .unwrap();
    for (name, group) in [
        ("Aster", "Distort"),
        ("Fern", "Blur & Sharpen"),
        ("Juniper", ""),
    ] {
        let mut def = tests::glow();
        def.name = name.into();
        def.match_name = name.into();
        def.category = group.into();
        super::global()
            .unwrap()
            .defs
            .register(
                bae_app::Owner::plugin(bae_aex::catalog::OWNER),
                bae_render::effect::registry_id(name),
                def,
            )
            .unwrap();
    }
    let vendors = installed();
    assert_eq!(vendors.last().unwrap().0, "other-plugins");
    assert_eq!(
        vendors
            .iter()
            .filter(|(id, _)| id == "other-plugins")
            .count(),
        1
    );
    assert!(
        !vendors
            .iter()
            .any(|(id, _)| matches!(id.as_str(), "Aster" | "Fern" | "Juniper"))
    );
    let get = || fixed_labels(&name).unwrap();
    let labels = get();
    assert_eq!(labels[&50], "Flow");
    assert_eq!(labels[&1000], "不透明度");
    assert!(std::sync::Arc::ptr_eq(&labels, &get()));
    assert!(
        installed()
            .iter()
            .any(|(id, name)| id == "Label Vendor" && name == id)
    );
    let prefs = bae_prefs::PrefsStore::default();
    configure(&prefs);
    let mut draft = (*prefs.current()).clone();
    let mut table = draft.effect_translations();
    table.vendors.insert("Label Vendor".into(), [false; 4]);
    draft.set_effect_translations(&table);
    prefs.set(draft).unwrap();
    assert_eq!(get()[&1000], "Opacity");
    prefs.set(bae_prefs::Preferences::default()).unwrap();
    assert_eq!(get()[&1000], "不透明度");
    let mut store = Store::open(dirs).unwrap();
    let mut book = store.book.clone();
    book.insert(row);
    store.save(book).unwrap();
    assert_eq!(get()[&50], "个人译文");
    toggle_translations();
    assert_eq!(get()[&50], "Flow");
    assert_eq!(get()[&1000], "Opacity");
    toggle_translations();
    assert_eq!(get()[&50], "个人译文");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bundled_terms_only_translate_the_effects_own_words_or_common_controls() {
        let mut def = glow();
        let text = |def: &EffectDef, key, source| plugin_text(def, key, source).value;
        assert_eq!(text(&def, Text::Parameter(50), "Brightness"), "亮度");
        assert_eq!(text(&def, Text::Name, "S_Glow"), "S_Glow");
        assert_eq!(text(&def, Text::Parameter(50), "Flow"), "Flow");
        def.match_name = "Other".into();
        for key in [
            Text::Parameter(50),
            Text::Option(50, 1),
            Text::Caption(50),
            Text::Checkbox(50),
        ] {
            assert_eq!(text(&def, key, "Opacity"), "不透明度");
            assert_eq!(text(&def, key, "Render"), "Render");
            assert_eq!(text(&def, key, "Motion"), "Motion");
        }
        assert_eq!(text(&def, Text::Name, "Opacity"), "Opacity");
        for (en, zh) in [
            ("Add", "相加"),
            ("Screen", "屏幕"),
            ("Normal", "正常"),
            ("Overlay", "叠加"),
        ] {
            assert_eq!(text(&def, Text::Option(50, 1), en), zh);
            assert_eq!(text(&def, Text::Parameter(50), en), en);
            assert_eq!(text(&def, Text::Caption(50), en), en);
        }
        assert_eq!(text(&def, Text::Parameter(50), "Random Seed"), "随机植入");
        assert!(BUNDLED.effects.contains_key("S_Glow"));
        assert!(BUNDLED.keep.contains("Flow"));
        assert!(
            BUNDLED
                .common
                .keys()
                .all(|word| !BUNDLED.keep.contains(word))
        );
    }

    #[test]
    fn sapphire_labels_are_specific_to_the_control_and_its_context() {
        let mut def = glow();
        def.match_name = "S_Shake".into();
        let effect = &BUNDLED.effects.get("S_Shake").expect("bundled Shake").1;
        let key = Text::Parameter(50);
        assert_eq!(
            effect.translate(&def, key, "Amplitude").unwrap().value,
            "振幅"
        );
        assert!(effect.translate(&def, key, "Brightness").is_none());
        assert!(
            effect
                .translate(&def, Text::Parameter(51), "Amplitude")
                .is_none()
        );
        def.params[0].flags.ae_type = Some(10);
        assert!(effect.translate(&def, key, "Amplitude").is_none());
        assert_eq!(effect.terms[&Text::Option(1, 1)].value, "普通");
        assert_eq!(effect.terms[&Text::Option(79, 2)].value, "正常");
        assert!(!effect.terms.contains_key(&Text::Parameter(108)));
        assert_eq!(
            BUNDLED.effects["S_Hotspots"].1.terms[&Text::Parameter(51)].value,
            "高光阈值"
        );
        assert_eq!(
            BUNDLED.effects["S_Glow"].1.terms[&Text::Parameter(52)].value,
            "发光阈值"
        );
    }

    #[test]
    fn deep_glow_keeps_the_brand_and_the_two_view_menus_distinct() {
        let mut def = glow();
        def.match_name = "PEDG2".into();
        let (vendor, effect) = BUNDLED.effects.get(&def.match_name).expect("bundled PEDG2");
        assert_eq!(vendor, "plugin-everything");
        assert!(!effect.terms.contains_key(&Text::Name));
        assert_eq!(effect.terms[&Text::Parameter(55)].value, "去黑底");
        assert_eq!(effect.terms[&Text::Option(53, 4)].value, "查看光圈");
        assert_eq!(effect.terms[&Text::Option(135, 4)].value, "镜头污渍输入");
        assert!(!effect.terms.contains_key(&Text::Parameter(119)));
        assert_eq!(personal::vendor(&def), Some(vendor.as_str()));
    }

    #[test]
    fn hover_uses_the_matched_original_and_never_explains_an_unmatched_state() {
        let d = read(&sample());
        let mut def = glow();
        def.params[0].name = "???".into();
        let help = |key, source: &str| {
            d.translate(&def, key, source, default_enabled)
                .and_then(|caption| caption.tooltip(source))
        };
        let tip = help(Text::Parameter(50), "???").unwrap();
        assert!(tip.starts_with("Brightness\n") && tip.lines().count() == 2);
        assert!(help(Text::Parameter(50), "Changed").is_none());
        assert!(help(Text::Name, "S_Glow").is_none());
    }

    #[test]
    fn settings_apply_live_without_mutating_other_vendors_or_columns() {
        let vendor = "test-only";
        assert!(enabled(vendor, Category::PopupOption));
        set_enabled(vendor, Category::PopupOption, false);
        assert!(!enabled(vendor, Category::PopupOption));
        assert!(enabled(vendor, Category::ParameterName));
        assert!(enabled("other", Category::PopupOption));
        set_enabled(vendor, Category::PopupOption, true);
        assert!(enabled(vendor, Category::PopupOption));
    }

    #[test]
    fn vendor_columns_are_independent_and_names_are_opt_in() {
        use Category::*;
        assert!(!default_enabled("boris-fx", EffectName));
        for column in [ParameterName, PopupOption, ButtonAndLabel] {
            assert!(default_enabled("boris-fx", column));
        }
        let term = |source: &str| json!({"source":source,"value":"译文","note":"说明"});
        let mut data = sample();
        let fx = &mut data["effects"]["S_Glow"];
        fx["name"] = term("Glow");
        fx["optionsButton"] = term("Setup");
        fx["params"]["50"]["label"] = term("Brightness");
        fx["params"]["100"] = json!({"type":"Popup","options":{"2":term("Threshold")}});
        fx["params"]["239"] = json!({"type":"Button","caption":term("Load")});
        fx["params"]["60"] = json!({"type":"Checkbox","checkbox":term("Use")});
        let d = read(&data);
        let mut def = glow();
        for (index, id, kind) in [(1, 100, 7), (2, 239, 15), (3, 60, 4)] {
            def.params[index].id = id;
            def.params[index].flags.ae_type = Some(kind);
        }
        for (key, source, column) in [
            (Text::Name, "Glow", EffectName),
            (Text::Parameter(50), "Brightness", ParameterName),
            (Text::Option(100, 2), "Threshold", PopupOption),
            (Text::Caption(239), "Load", ButtonAndLabel),
            (Text::Checkbox(60), "Use", ButtonAndLabel),
            (Text::OptionsButton, "Setup", ButtonAndLabel),
        ] {
            let only = |vendor: &str, category| vendor == "boris-fx" && category == column;
            assert_eq!(
                d.translate(&def, key, source, only)
                    .map(|c| c.value)
                    .as_deref(),
                Some("译文")
            );
            assert_eq!(
                d.translate(&def, key, source, |_, c| c != column)
                    .map(|c| c.value)
                    .as_deref(),
                Some(source)
            );
            assert_eq!(
                d.translate(&def, key, source, |v, _| v == "other")
                    .map(|c| c.value)
                    .as_deref(),
                Some(source)
            );
        }
        for (key, source) in [
            (Text::Caption(239), "Save"),
            (Text::Option(100, 1), "Threshold"),
            (Text::Option(100, 2), "Result"),
        ] {
            assert_eq!(
                d.translate(&def, key, source, default_enabled)
                    .map(|c| c.value),
                None
            );
        }
    }

    #[test]
    fn cc_uses_registered_builtins_and_defaults_to_english() {
        let d = Dictionary::parse(PACK.file("cc")).unwrap();
        let world = bae_effects::get("CC Particle World")
            .unwrap()
            .registered_def();
        let sweep = bae_effects::get("CC Light Sweep").unwrap().registered_def();
        assert!(world.plugin.is_none() && sweep.plugin.is_none());
        assert!(CC_EFFECTS.contains_key("CSRainfall"));
        for column in [
            Category::EffectName,
            Category::ParameterName,
            Category::PopupOption,
            Category::ButtonAndLabel,
        ] {
            assert!(!default_enabled(CC, column));
        }
        for (def, key, en, zh) in [
            (&world, Text::Name, "CC Particle World", "CC 粒子世界"),
            (&world, Text::Parameter(6), "Producer", "发射器"),
            (&world, Text::Parameter(4), "Birth Rate", "出生速率"),
            (&sweep, Text::Parameter(4), "Width", "宽度"),
            (&sweep, Text::Option(3, 2), "Smooth", "平滑"),
        ] {
            assert_eq!(
                d.translate(def, key, en, default_enabled)
                    .map(|c| c.value)
                    .as_deref(),
                Some(en)
            );
            assert_eq!(
                d.translate(def, key, en, |v, _| v == CC)
                    .map(|c| c.value)
                    .as_deref(),
                Some(zh)
            );
        }
        let mut impostor = sweep.clone();
        impostor.plugin = glow().plugin;
        assert_eq!(
            d.translate(&impostor, Text::Name, "CC Light Sweep", |_, _| true)
                .map(|c| c.value),
            None
        );
        let mut data = sample();
        data["effects"]["CC Light Sweep"] = json!({"version":"1","paramCount":9,"params":{},"name":{"source":"CC Light Sweep","value":"错误","note":"说明"}});
        assert_eq!(
            read(&data)
                .translate(&sweep, Text::Name, "CC Light Sweep", |_, _| true)
                .map(|c| c.value),
            None
        );
    }

    #[test]
    fn cc_sample_matches_registered_types_and_option_numbers() {
        let Dictionary::Scoped { vendor, effects } = Dictionary::parse(PACK.file("cc")).unwrap()
        else {
            panic!()
        };
        assert_eq!(vendor, CC);
        for (name, fx) in effects {
            let def = bae_effects::get(&name).unwrap().registered_def();
            assert_eq!(fx.count, def.params.len());
            for (key, label) in &fx.terms {
                let source = match *key {
                    Text::Name => &def.name,
                    Text::Parameter(id) => &def.param(id).unwrap().name,
                    Text::Option(id, n) => {
                        let ParamKind::Popup { options } = &def.param(id).unwrap().kind else {
                            panic!()
                        };
                        &options[n - 1]
                    }
                    _ => continue,
                };
                assert_eq!(source, &label.source);
                assert_eq!(
                    fx.translate(&def, *key, source).as_ref().map(|c| &c.value),
                    Some(&label.value)
                );
            }
        }
    }

    pub(super) fn sample() -> Value {
        serde_json::from_str(include_str!(
            "../../../../dictionaries/locales/zh-CN/boris-fx.json"
        ))
        .unwrap()
    }

    pub(super) fn glow() -> EffectDef {
        let mut def: EffectDef = serde_json::from_value(json!({
            "match_name":"S_Glow","name":"Glow",
            "plugin":{"id":bae_aex::catalog::OWNER, "version":"3.0.0-dev+1"},
            "params":[{"id":50,"name":"Brightness","kind":"checkbox","flags":{"ae_type":2}}]
        }))
        .unwrap();
        let mut padding = def.params[0].clone();
        for id in 1000..1053 {
            padding.id = id;
            def.params.push(padding.clone());
        }
        def
    }

    fn read(data: &Value) -> Dictionary {
        Dictionary::parse(data.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn sample_is_scoped_to_the_full_registered_effect_and_owner() {
        let mut data = sample();
        let mut other = data["effects"]["S_Glow"].clone();
        other["params"]["50"]["label"]["value"] = json!("另一效果");
        data["effects"]["S_Glow2"] = other;
        let d = read(&data);
        let mut def = glow();
        let lookup = |def: &EffectDef| d.caption(def, 50, "Brightness");
        assert_eq!(lookup(&def).as_deref(), Some("亮度"));
        def.match_name = "S_Glow2".into();
        assert_eq!(lookup(&def).as_deref(), Some("另一效果"));
        def.match_name = "S_Glo".into();
        assert_eq!(lookup(&def), None);
        def.match_name = "S_Glow".into();
        def.plugin.as_mut().unwrap().id = "other".into();
        assert_eq!(lookup(&def), None);
        def.plugin = None;
        assert_eq!(lookup(&def), None);
    }

    #[test]
    fn only_stable_ids_repair_bad_names_and_never_mask_dynamic_changes() {
        let d = read(&sample());
        let mut def = glow();
        for bad in ["���", "错误译名"] {
            def.params[0].name = bad.into();
            assert_eq!(d.caption(&def, 50, bad).as_deref(), Some("亮度"));
        }
        assert_eq!(d.caption(&def, 50, "Changed"), None);
        def.params[0].flags.former_id = Some(1);
        assert_eq!(d.caption(&def, 50, "错误译名"), None);
        def.params[0].flags.former_id = None;
        def.params.swap(0, 49);
        assert_eq!(d.caption(&def, 50, "错误译名"), None);
    }

    #[test]
    fn stale_layout_requires_exact_source_and_type() {
        let d = read(&sample());
        let mut def = glow();
        def.params[0].name = "BRIGHTNESS".into();
        def.plugin.as_mut().unwrap().version = "4.0.0+1".into();
        assert_eq!(d.caption(&def, 50, "BRIGHTNESS"), None);
        assert_eq!(d.caption(&def, 50, "Brightness").as_deref(), Some("亮度"));
        def.plugin.as_mut().unwrap().version = "3.0.0-dev+1".into();
        def.params.pop();
        assert_eq!(d.caption(&def, 50, "BRIGHTNESS"), None);
        assert_eq!(d.caption(&def, 50, "Brightness").as_deref(), Some("亮度"));
        def.params[0].flags.ae_type = Some(10);
        assert_eq!(d.caption(&def, 50, "Brightness"), None);
    }

    #[test]
    fn fallback_stays_local_and_cannot_override_a_rejected_entry() {
        let mut data = sample();
        let fx = &mut data["effects"]["S_Glow"];
        fx["fallback"] = json!({"label":{
            "Enable":{"source":"Enable","value":"启用","note":"说明"},
            "Gain":{"source":"Gain","value":"增益","note":"说明"},
            "GAIN":{"source":"GAIN","value":"强度","note":"说明"}
        }});
        let d = read(&data);
        let mut def = glow();
        assert_eq!(
            d.caption(&def, 1000, "1. enable").as_deref(),
            Some("1. 启用")
        );
        assert_eq!(d.caption(&def, 1000, "gain"), None);
        assert_eq!(d.caption(&def, 50, "Enable"), None);
        def.params.pop();
        assert_eq!(d.caption(&def, 1000, "1. enable"), None);
        assert_eq!(d.caption(&def, 1000, "Enable").as_deref(), Some("启用"));
        def.match_name = "Other".into();
        assert_eq!(d.caption(&def, 1000, "Enable"), None);
    }

    #[test]
    fn a_bad_entry_does_not_poison_its_neighbors() {
        let mut data = sample();
        let mut def = glow();
        def.params[1].id = 52;
        def.params[1].name = "Threshold".into();
        for (key, bad) in [
            ("value", "文".repeat(129)),
            ("source", "x\n".into()),
            ("note", "\t".into()),
            ("note", "x".repeat(513)),
        ] {
            data["effects"]["S_Glow"]["params"]["50"]["label"][key] = json!(bad);
            let d = read(&data);
            assert_eq!(d.caption(&def, 50, "Brightness"), None);
            assert!(d.caption(&def, 52, "Threshold").is_some());
            data = sample();
        }
        for (key, bad) in [
            ("schemaVersion", json!(2)),
            ("locale", json!("en-US")),
            ("revision", json!(0)),
        ] {
            data[key] = bad;
            assert!(Dictionary::parse(data.to_string().as_bytes()).is_none());
            data = sample();
        }
    }

    #[test]
    fn titles_keep_numbers_and_prefer_explicit_entries() {
        let data =
            "\u{feff}{\"enabled\":true,\"titles\":{\"color\":\"颜色\",\"2. Color\":\"第二色\"}}";
        let Dictionary::Legacy(titles) = Dictionary::parse(data.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(
            titles.caption("Color").map(|c| c.value).as_deref(),
            Some("颜色")
        );
        assert_eq!(
            titles.caption("1. Color").map(|c| c.value).as_deref(),
            Some("1. 颜色")
        );
        assert_eq!(
            titles.caption("2. Color").map(|c| c.value).as_deref(),
            Some("第二色")
        );
        assert_eq!(titles.caption("A. Color").map(|c| c.value), None);
        assert_eq!(titles.caption("Unknown").map(|c| c.value), None);
    }

    #[test]
    fn disabled_invalid_and_ambiguous_titles_fall_back() {
        assert!(Dictionary::parse(br#"{"enabled":false,"titles":{"x":"z"}}"#).is_none());
        assert!(Dictionary::parse(b"bad").is_none());
        let data = br#"{"enabled":true,"titles":{"xY":"a","Xy":"b","z":""}}"#;
        let Dictionary::Legacy(titles) = Dictionary::parse(data).unwrap() else {
            panic!()
        };
        assert_eq!(titles.caption("XY").map(|c| c.value), None);
        assert_eq!(titles.caption("xY").map(|c| c.value).as_deref(), Some("a"));
        assert_eq!(titles.caption("z").map(|c| c.value), None);
    }
}
