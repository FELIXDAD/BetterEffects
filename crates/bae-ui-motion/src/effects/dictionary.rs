//! Local AE parameter labels, read once per session. Only the legacy format
//! explicitly opts into sharing translations between unrelated effects.
use std::collections::HashMap;
use std::sync::OnceLock;

use bae_model::EffectDef;
use serde_json::Value;

// Count Unicode scalar values, not UTF-8 bytes.
fn valid(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= limit && !s.chars().any(char::is_control)
}

#[derive(Default)]
struct Titles {
    exact: HashMap<String, String>,
    folded: HashMap<String, Option<String>>,
}

impl Titles {
    fn insert(&mut self, key: &str, text: &str) {
        if !valid(key, 256) || !valid(text, 128) {
            return;
        }
        self.exact.insert(key.to_owned(), text.to_owned());
        self.folded
            .entry(key.to_ascii_lowercase())
            .and_modify(|v| {
                if v.as_deref() != Some(text) {
                    *v = None;
                }
            })
            .or_insert_with(|| Some(text.to_owned()));
    }

    fn title(&self, name: &str) -> Option<&str> {
        self.exact
            .get(name)
            .map(String::as_str)
            .or_else(|| self.folded.get(&name.to_ascii_lowercase())?.as_deref())
    }

    fn caption(&self, name: &str) -> Option<String> {
        if let Some(text) = self.title(name) {
            return Some(text.to_owned());
        }
        // An ambiguous full title must not fall through to an unnumbered one.
        if self.folded.contains_key(&name.to_ascii_lowercase()) {
            return None;
        }
        let (number, title) = name.split_once(". ")?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(format!("{number}. {}", self.title(title)?))
    }
}

struct Label {
    source: String,
    value: String,
    // Retain the explanation for the original-name tooltip.
    #[allow(dead_code)]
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

struct Effect {
    version: String,
    count: usize,
    // Keep an invalid or unsupported entry as a tombstone: matching its
    // name instead would silently override a rejected ID or type.
    labels: HashMap<u32, Option<(u8, Label)>>,
    fallback: Titles,
}

impl Effect {
    fn read(data: &Value) -> Option<Self> {
        let version = data["version"].as_str()?;
        let count = usize::try_from(data["paramCount"].as_u64()?).ok()?;
        if !valid(version, 64) || count == 0 {
            return None;
        }
        let mut labels = HashMap::new();
        for (key, param) in data["params"].as_object()? {
            let Ok(id) = key.parse::<u32>() else { continue };
            if key != &id.to_string() || id == 0 {
                continue;
            }
            let kind = param["type"].as_str().and_then(ae_type);
            labels.insert(id, kind.zip(Label::read(&param["label"])));
        }
        let mut fallback = Titles::default();
        if let Some(entries) = data["fallback"]["label"].as_object() {
            for (source, term) in entries {
                if let Some(label) = Label::read(term)
                    && &label.source == source
                {
                    fallback.insert(source, &label.value);
                }
            }
        }
        Some(Self {
            version: version.into(),
            count,
            labels,
            fallback,
        })
    }

    fn caption(&self, def: &EffectDef, version: &str, id: u32, name: &str) -> Option<String> {
        let param = def.param(id)?;
        let same = self.version == version && self.count == def.params.len();
        let Some(entry) = self.labels.get(&id) else {
            return if same {
                self.fallback.caption(name)
            } else {
                self.fallback.exact.get(name).cloned()
            };
        };
        let (kind, label) = entry.as_ref()?;
        if param.flags.ae_type != Some(*kind) {
            return None;
        }
        // Only a stable ID on an unchanged layout can repair a bad native
        // translation. Never override a new per-instance title by ID alone.
        // A missing disk ID may have been filled with the one-based index.
        let positional = id
            .checked_sub(1)
            .and_then(|i| def.params.get(i as usize))
            .is_some_and(|p| p.id == id);
        let by_id = !positional
            && version != "0.0.0-dev+0"
            && same
            && name == param.name
            && param.flags.former_id.is_none();
        (by_id || label.source == name).then(|| label.value.clone())
    }
}

enum Dictionary {
    Legacy(Titles),
    Scoped(HashMap<String, Effect>),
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
                    titles.insert(name, text);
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
        Some(Self::Scoped(effects))
    }

    fn caption(&self, def: &EffectDef, id: u32, name: &str) -> Option<String> {
        let plugin = def.plugin.as_ref()?;
        if plugin.id != bae_aex::catalog::OWNER {
            return None;
        }
        match self {
            Self::Legacy(titles) => titles.caption(name),
            Self::Scoped(effects) => {
                effects
                    .get(&def.match_name)?
                    .caption(def, &plugin.version, id, name)
            }
        }
    }
}

pub(super) fn lookup(match_name: &str, id: u32, name: &str) -> Option<String> {
    static DICTIONARY: OnceLock<Option<Dictionary>> = OnceLock::new();
    let dictionary = DICTIONARY
        .get_or_init(|| {
            let path = std::env::var_os("BAE_AEX_PARAMETER_DICTIONARY")?;
            Dictionary::parse(&std::fs::read(path).ok()?)
        })
        .as_ref()?;
    let def = super::definition(match_name)?;
    if def.match_name != match_name {
        return None;
    }
    dictionary.caption(&def, id, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        serde_json::from_str(include_str!(
            "../../../../dictionaries/locales/zh-CN/boris-fx.json"
        ))
        .unwrap()
    }

    fn glow() -> EffectDef {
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
        assert_eq!(titles.caption("Color").as_deref(), Some("颜色"));
        assert_eq!(titles.caption("1. Color").as_deref(), Some("1. 颜色"));
        assert_eq!(titles.caption("2. Color").as_deref(), Some("第二色"));
        assert_eq!(titles.caption("A. Color"), None);
        assert_eq!(titles.caption("Unknown"), None);
    }

    #[test]
    fn disabled_invalid_and_ambiguous_titles_fall_back() {
        assert!(Dictionary::parse(br#"{"enabled":false,"titles":{"x":"z"}}"#).is_none());
        assert!(Dictionary::parse(b"bad").is_none());
        let data = br#"{"enabled":true,"titles":{"xY":"a","Xy":"b","z":""}}"#;
        let Dictionary::Legacy(titles) = Dictionary::parse(data).unwrap() else {
            panic!()
        };
        assert_eq!(titles.caption("XY"), None);
        assert_eq!(titles.caption("xY").as_deref(), Some("a"));
        assert_eq!(titles.caption("z"), None);
    }
}
