//! Installed data is a read-only overlay. Only a package change replaces the snapshot.
use crate::{
    Keymap, WorkspacePreset,
    dock::{Layout, Node},
    workbench::shortcuts::presets::PresetFile,
};
use bae_app::{Owner, Registry};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

pub type Payload = Arc<dyn std::any::Any + Send + Sync>;

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub category: String,
    pub path: PathBuf,
    pub payload: Payload,
}

pub const PREFIX: &str = "data:";
static INSTALLED: OnceLock<RwLock<Arc<[Entry]>>> = OnceLock::new();

pub fn installed() -> Arc<[Entry]> {
    INSTALLED
        .get()
        .map(|list| list.read().unwrap().clone())
        .unwrap_or_default()
}

/// Long installed lists share the standard menu search box and key handling.
pub fn pick<'a>(ui: &mut egui::Ui, entries: &'a [Entry], kind: &str) -> Option<&'a Entry> {
    let list = entries.iter().filter(|e| e.kind == kind);
    let long = list.clone().nth(12).is_some();
    let (filter, enter) = if long {
        let id = ui.id().with(kind);
        let frame = ui.ctx().cumulative_frame_nr();
        let open = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(id);
            data.insert_temp(id, frame);
            previous.is_some_and(|last| frame <= last + 1)
        });
        crate::dialog::menu_filter(ui, id, open, 214.)
    } else {
        (String::new(), false)
    };
    let mut selected = None;
    let rows = |ui: &mut egui::Ui| {
        for entry in list {
            if !filter.is_empty()
                && !entry.name.to_ascii_lowercase().contains(&filter)
                && !entry.category.to_ascii_lowercase().contains(&filter)
            {
                continue;
            }
            if ui
                .push_id(&entry.id, |ui| ui.button(&entry.name))
                .inner
                .clicked()
                || enter
            {
                selected = Some(entry);
                break;
            }
        }
    };
    if long {
        egui::ScrollArea::vertical().max_height(280.).show(ui, rows);
    } else {
        rows(ui);
    }
    if selected.is_some() {
        ui.close();
    }
    selected
}

// Use the same typed deserializers as the settings editors. Keep the byte reader's
// line and column diagnostics for malformed UTF-8 without a second copy of each reader.
fn json_text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|utf8| {
        match serde_json::from_slice::<serde_json::Value>(bytes) {
            Err(err) => err.to_string(),
            Ok(_) => utf8.to_string(),
        }
    })
}

pub fn json_value(bytes: &[u8]) -> Result<serde_json::Value, String> {
    bae_model::parse_json_value(json_text(bytes)?).map_err(|e| e.to_string())
}

pub fn json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_str(json_text(bytes)?).map_err(|e| e.to_string())
}

pub fn workspace(bytes: &[u8]) -> Result<Payload, String> {
    fn valid(node: &Node, seen: &mut Vec<crate::dock::FrameId>) -> bool {
        match node {
            Node::Frame(f) => {
                if f.id.0 > u32::MAX / 2 || f.id.0 != 0 && seen.contains(&f.id) {
                    return false;
                }
                seen.push(f.id);
                !f.tabs.is_empty()
                    && f.active < f.tabs.len()
                    && f.tabs.iter().all(|p| !p.0.is_empty())
            }
            Node::Split {
                children, sizes, ..
            } => {
                (2..=64).contains(&children.len())
                    && children.len() == sizes.len()
                    && sizes.iter().all(|s| s.is_finite() && *s > 0.)
                    && children.iter().all(|node| valid(node, seen))
            }
        }
    }
    let layout = Layout::from_json(json_text(bytes)?).map_err(|e| e.to_string())?;
    let panels = layout.panel_ids();
    if !valid(&layout.root, &mut Vec::new())
        || panels.len() > 128
        || !layout.floating.is_empty()
        || !layout.closed.is_empty()
        || panels
            .iter()
            .enumerate()
            .any(|(i, p)| panels[..i].contains(p))
    {
        return Err("invalid or duplicate dock panels".into());
    }
    Ok(Arc::new(layout))
}

pub fn keymap(bytes: &[u8]) -> Result<Payload, String> {
    let f: PresetFile = json(bytes)?;
    if f.kind != "bae-keyboard-shortcuts"
        || f.version != 1
        || f.keymap != "ae"
        || f.changes.is_empty()
        || f.changes
            .add
            .iter()
            .any(|b| b.action.trim().is_empty() || !b.params.is_null())
    {
        return Err("expected an AE keyboard preset with plain actions".into());
    }
    Ok(Arc::new(f.changes))
}

pub fn install(entries: Arc<[Entry]>, spaces: &Registry<WorkspacePreset>, maps: &Registry<Keymap>) {
    if entries.is_empty() && INSTALLED.get().is_none() {
        return;
    }
    let list = INSTALLED.get_or_init(RwLock::default);
    let old = std::mem::replace(&mut *list.write().unwrap(), entries.clone());
    let owner = Owner::plugin("bae.data");
    if old
        .iter()
        .chain(entries.iter())
        .any(|d| d.kind == "workspace")
    {
        spaces.batch(|tx| {
            tx.unregister_owner(&owner);
            for item in entries.iter() {
                if let Some(layout) = item.payload.downcast_ref::<Layout>() {
                    let preset =
                        WorkspacePreset::new(&item.name, "ae", layout.root.clone()).order(1000);
                    let _ = tx.register(owner.clone(), item.id.as_str(), preset);
                }
            }
        });
    }
    if old.iter().chain(entries.iter()).any(|d| d.kind == "keymap")
        && let Some(base) = maps.get("ae")
    {
        maps.batch(|tx| {
            tx.unregister_owner(&owner);
            for item in entries.iter() {
                if let Some(changes) = item.payload.downcast_ref::<crate::KeymapOverrides>() {
                    let mut keys = base.with_overrides(changes);
                    keys.title = item.name.clone();
                    let _ = tx.register(owner.clone(), item.id.as_str(), keys);
                }
            }
        });
    }
}

pub fn has_entries() -> bool {
    INSTALLED
        .get()
        .is_some_and(|s| !s.read().unwrap().is_empty())
}

type Language = std::collections::HashMap<String, String>;
pub fn language(bytes: &[u8]) -> Result<Payload, String> {
    fn slots(s: &str) -> Vec<&str> {
        let mut found: Vec<_> = s
            .split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}').map(|(key, _)| key))
            .collect();
        found.sort_unstable();
        found
    }
    let words: Language = json(bytes)?;
    if words.is_empty() || words.len() > 20000 {
        return Err("invalid language pack size".into());
    }
    for (en, value) in &words {
        let rtl = |c: char| {
            matches!(
                c, '\u{0590}'..='\u{08ff}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                 | '\u{2066}'..='\u{2069}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'
                 | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1eeff}'
            )
        };
        if en.trim().is_empty() || value.trim().is_empty() || value.chars().any(rtl) {
            return Err("expected non-empty left-to-right text".into());
        }
        if slots(en) != slots(value)
            || en.matches('{').count() != value.matches('{').count()
            || en.matches('}').count() != value.matches('}').count()
        {
            return Err(format!("translation placeholders differ for {en}"));
        }
    }
    Ok(Arc::new(words))
}

pub fn set_language(value: &str) {
    if value.starts_with(PREFIX)
        && let Some(e) = installed()
            .iter()
            .find(|e| e.id == value && e.kind == "language")
        && let Some(words) = e.payload.downcast_ref::<Language>()
        && bae_i18n::use_pack(&e.category, words)
    {
        return;
    }
    bae_i18n::set_lang(bae_i18n::lang_for_setting(value));
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub stops: Vec<[f64; 4]>,
    #[serde(default)]
    pub radial: bool,
}

pub fn palette(bytes: &[u8]) -> Result<Payload, String> {
    let p: Palette = json(bytes)?;
    if !(2..=32).contains(&p.stops.len())
        || p.stops.iter().flatten().any(|v| !(0.0..=1.0).contains(v))
        || p.stops.windows(2).any(|s| s[1][0] <= s[0][0])
    {
        return Err("expected 2 to 32 ordered RGB stops in 0..1".into());
    }
    Ok(Arc::new(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_menu_searches_long_lists_by_name_and_category() {
        let entries: Vec<Entry> = (0..150)
            .map(|n| Entry {
                id: format!("item-{n}"),
                name: format!("Ease {n}"),
                kind: "easing".into(),
                category: if n == 137 { "Bounce" } else { "General" }.into(),
                path: PathBuf::new(),
                payload: Arc::new(()),
            })
            .collect();
        for (text, expected) in [("ease 149", "item-149"), ("bounce", "item-137")] {
            let ctx = crate::testing::ctx_with_fonts();
            let mut selected = None;
            let enter = egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            for events in [vec![], vec![egui::Event::Text(text.into())], vec![enter]] {
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    if let Some(entry) = pick(ui, &entries, "easing") {
                        selected = Some(entry.id.as_str());
                    }
                    assert!(ui.min_rect().height() < 360.);
                });
                output.textures_delta.clear();
            }
            assert_eq!(selected, Some(expected));
        }
    }

    #[test]
    fn data_json_keeps_field_and_encoding_errors() {
        for bytes in [
            &b"{\"root\":{\"frame\":{\"id\":1,\"tabs\":[\"\xff\"],\"active\":0}}}"[..],
            br#"{"root":{},"root":{}}"#,
            br#"{"root":{"frame":{"id":1,"id":2,"tabs":["project"],"active":0}}}"#,
        ] {
            let previous = serde_json::from_slice::<Layout>(bytes)
                .err()
                .unwrap()
                .to_string();
            assert_eq!(workspace(bytes).err().unwrap(), previous);
        }
    }

    #[test]
    fn data_input_rules_for_layout_shortcuts_and_translations() {
        let split = r#"{"root":{"split":{"axis":"Column","sizes":[1,2],"children":[{"frame":{"id":1,"tabs":["project"],"active":0}},{"frame":{"id":2,"tabs":["timeline"],"active":0}}]}}}"#;
        assert!(workspace(split.as_bytes()).is_ok());
        for invalid in [
            split.replace("timeline", "project"),
            split.replace("\"id\":2", "\"id\":1"),
            split.replace("\"id\":2", "\"id\":4294967295"),
            split.replace("[1,2]", "[0,2]"),
            split.replace("\"active\":0", "\"active\":1"),
        ] {
            assert!(workspace(invalid.as_bytes()).is_err());
        }
        let map = r#"{"kind":"bae-keyboard-shortcuts","version":1,"keymap":"ae","add":[{"chord":"F6","action":"file.save"}]}"#;
        assert!(keymap(map.as_bytes()).is_ok());
        for invalid in [
            map.replace("\"ae\"", "\"other\""),
            map.replace("F6", "InvalidChord"),
            map.replace("\"action\"", "\"params\":{\"path\":\"file\"},\"action\""),
        ] {
            assert!(keymap(invalid.as_bytes()).is_err());
        }
        assert!(language(br#"{"{from} to {to}":"{to} da {from}"}"#).is_ok());
        for invalid in [
            r#"{"Count {n}":"Conteggio {m}"}"#,
            r#"{"Count {n}":"Conteggio {n}{n}"}"#,
            r#"{"Count {n}":"Conteggio {n"}"#,
            r#"{"Count":"\u202e"}"#,
            r#"{"Count":"\u0627"}"#,
        ] {
            assert!(language(invalid.as_bytes()).is_err());
        }
    }
}
