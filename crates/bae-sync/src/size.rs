//! Read-only, anonymous accounting for a saved project. Disk bytes and the
//! uncompressed property payloads are separate: Loro compresses across edits.
use std::fs::File;
use std::path::Path;

use bae_model::loro::{
    Container, IdSpan, LoroDoc, LoroMap, LoroValue, TreeID, ValueOrContainer, VersionVector,
};
use bae_model::project::{parse_manifest, project_entry, project_zip};
use rustc_hash::FxHashMap;
use serde::Serialize;

use crate::ops::{Target, Walker};
use crate::{DocKey, Element, document_of};

// Only fixed labels can leave this module, even for custom plug-in types.
type Kind = &'static str;

// Only a few fixed kinds, regardless of project size. Keep them in JSON
// key order without instantiating two trees for a single CLI report.
#[derive(Default)]
struct Totals<T>(Vec<(Kind, T)>);

impl<T: Default> Totals<T> {
    fn entry(&mut self, kind: Kind) -> &mut T {
        let i = self.0.partition_point(|(key, _)| *key < kind);
        if self.0.get(i).is_none_or(|(key, _)| *key != kind) {
            self.0.insert(i, (kind, T::default()));
        }
        &mut self.0[i].1
    }
}

impl<T: Serialize> Serialize for Totals<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(key, total)| (key, total)))
    }
}

#[derive(Default, Serialize)]
pub struct Report {
    file_bytes: u64,
    stored_bytes: Totals<u64>,
    payload_bytes: Totals<Bytes>,
    largest: Vec<Item>,
}

#[derive(Default, Serialize)]
struct Bytes {
    current_bytes: u64,
    history_bytes: u64,
}

#[derive(Serialize)]
struct Item {
    kind: Kind,
    current_bytes: u64,
    history_bytes: u64,
}

impl Item {
    fn total(&self) -> u64 {
        self.current_bytes + self.history_bytes
    }
}

impl Report {
    fn add(&mut self, kind: Kind, bytes: Bytes) {
        let sum = self.payload_bytes.entry(kind);
        sum.current_bytes += bytes.current_bytes;
        sum.history_bytes += bytes.history_bytes;
        let item = Item {
            kind,
            current_bytes: bytes.current_bytes,
            history_bytes: bytes.history_bytes,
        };
        let at = self.largest.partition_point(|other| {
            (other.total(), other.kind, other.current_bytes)
                >= (item.total(), kind, item.current_bytes)
        });
        if at < 10 {
            self.largest.insert(at, item);
            self.largest.truncate(10);
        }
    }
}

/// Read the last complete save only. Don't open a Stage, follow links, run
/// recovery or join a shared folder. Return no identifying details on failure.
pub fn measure(path: &Path) -> Option<Report> {
    let file = File::open(path).ok()?;
    let file_bytes = file.metadata().ok()?.len();
    let mut zip = project_zip(&file, path).ok()?;
    let index = zip.index_for_name("project.json")?;
    let manifest = project_entry(&mut zip, index).ok()?;
    let mut needed = parse_manifest(&manifest).ok()?.layer_stack;
    let mut report = Report {
        file_bytes,
        ..Report::default()
    };
    let mut other = file_bytes;
    for i in 0..zip.len() {
        let entry = zip.by_index_data(i).ok()?;
        let name = std::str::from_utf8(entry.name_raw()).ok()?;
        let stored = entry.compressed_size();
        let size = entry.size();
        let kind = if name.starts_with("assets/") || name.starts_with("fonts/") {
            let kind = if name.starts_with("assets/") {
                "asset"
            } else {
                "font"
            };
            if size > 0 {
                report.add(
                    kind,
                    Bytes {
                        current_bytes: size,
                        history_bytes: 0,
                    },
                );
            }
            kind
        } else {
            match document_of(name) {
                Some(DocKey::History) => {
                    report.add(
                        "versions",
                        Bytes {
                            current_bytes: 0,
                            history_bytes: size,
                        },
                    );
                    "versions"
                }
                Some(key) => {
                    let kind = if let DocKey::Sublayer(id) = key {
                        needed.retain(|v| *v != id);
                        "sublayer"
                    } else {
                        "branch"
                    };
                    let data = project_entry(&mut zip, i).ok()?;
                    let doc = LoroDoc::new();
                    doc.import(&data).ok()?;
                    drop(data);
                    properties(&doc, &mut report)?;
                    kind
                }
                None => continue,
            }
        };
        other = other.checked_sub(stored)?;
        *report.stored_bytes.entry(kind) += stored;
    }
    *report.stored_bytes.entry("other") = other;
    needed.is_empty().then_some(report)
}

#[derive(Default)]
struct Property {
    written: u64,
    live: u64,
}

type Properties = FxHashMap<(TreeID, String, Kind), Property>;

fn properties(doc: &LoroDoc, report: &mut Report) -> Option<()> {
    let mut items = Properties::default();
    let mut start = VersionVector::default();
    if doc.is_shallow() {
        // The retained initial state precedes the first walkable edit.
        let cut = doc.shallow_since_frontiers();
        start = doc.frontiers_to_vv(&cut)?;
        // fork_at is unsupported on shallow snapshots. This document is
        // private to measure(), so visit the retained root in place.
        doc.checkout(&cut).ok()?;
        let root = state(doc, &mut items, true);
        doc.try_checkout_to_latest().ok()?;
        root?;
    }
    state(doc, &mut items, false)?;
    for span in doc.oplog_vv().sub_iter(&start) {
        let mut from = span.counter.start;
        while from < span.counter.end {
            // Bound temporary decoded operations and the walker's path cache.
            let to = from.saturating_add(512).min(span.counter.end);
            Walker::new(doc).walk_report(IdSpan::new(span.peer, from, to), &mut |op| {
                if (from..to).contains(&op.id.counter)
                    && let Target::Element {
                        node,
                        attr,
                        element,
                        value: Some(LoroValue::String(raw)),
                    } = op.target
                {
                    let k = kind(doc, node, attr, element, raw.as_str());
                    items.entry((node, attr.into(), k)).or_default().written +=
                        raw.as_str().len() as u64;
                }
            });
            from = to;
        }
    }
    for ((_, _, k), v) in items {
        report.add(
            k,
            Bytes {
                current_bytes: v.live,
                history_bytes: v.written.saturating_sub(v.live),
            },
        );
    }
    Some(())
}

fn map(parent: &LoroMap, key: &str) -> Option<LoroMap> {
    match parent.get(key)? {
        ValueOrContainer::Container(Container::Map(m)) => Some(m),
        _ => None,
    }
}

fn state(doc: &LoroDoc, items: &mut Properties, base: bool) -> Option<()> {
    let tree = doc.get_tree("prims");
    for node in tree.nodes() {
        if tree.is_node_deleted(&node).ok()? {
            continue;
        }
        let Some(attrs) = map(&tree.get_meta(node).ok()?, "attrs") else {
            continue;
        };
        for name in attrs.keys() {
            let attr = name.as_str();
            if attr == bae_model::AE_ID {
                continue;
            }
            let Some(a) = map(&attrs, attr) else { continue };
            let mut add = |element, v| {
                if let ValueOrContainer::Value(LoroValue::String(raw)) = v {
                    let k = kind(doc, node, attr, element, raw.as_str());
                    let p = items.entry((node, attr.into(), k)).or_default();
                    let n = raw.as_str().len() as u64;
                    if base { p.written += n } else { p.live += n }
                }
            };
            for (key, element) in [("value", Element::Value), ("expr", Element::Expression)] {
                if let Some(value) = a.get(key) {
                    add(element, value);
                }
            }
            if let Some(keys) = map(&a, "keys") {
                keys.for_each(|time, v| {
                    if let Ok(t) = time.parse() {
                        add(Element::Keyframe(bae_model::Time(t)), v)
                    }
                });
            }
        }
    }
    Some(())
}

fn effect(doc: &LoroDoc, node: TreeID) -> Option<String> {
    let attrs = map(&doc.get_tree("prims").get_meta(node).ok()?, "attrs")?;
    let ValueOrContainer::Value(LoroValue::String(v)) = map(&attrs, "match_name")?.get("value")?
    else {
        return None;
    };
    match bae_model::Value::from_stored_json(v.as_str())? {
        bae_model::Value::String(s) => Some(s),
        _ => None,
    }
}

fn kind(doc: &LoroDoc, node: TreeID, attr: &str, element: Element, raw: &str) -> Kind {
    match element {
        Element::Expression => return "expression",
        Element::Keyframe(_) => return "keyframe",
        Element::Value => {}
    }
    match attr {
        "state" => "effect_state",
        "tracker:solution" => "camera_solution",
        "tracker:points" => "camera_link",
        a if a.starts_with("tracker:measured:") => "camera_measurements",
        "ae:renderQueue" => "render_queue",
        "ae:mesh" => "mesh",
        _ => {
            // The model writes the type tag first. Never decode large base64
            // values or trust a serialized tag as an output label.
            let ty = raw
                .strip_prefix(r#"{"type":""#)
                .and_then(|s| s.split_once('"'))
                .map(|(t, _)| t);
            if matches!(ty, Some("bytes" | "float_list")) && attr.starts_with("param:") {
                match effect(doc, node).as_deref() {
                    Some("ADBE Samurai") => return "roto",
                    Some("ADBE FreePin3") => return "puppet",
                    Some("ADBE MESH WARP") => return "mesh",
                    Some("ADBE Lumetri") if matches!(attr, "param:0125" | "param:0126") => {
                        return "lut";
                    }
                    _ => {}
                }
            }
            match ty {
                Some("bezier") => "path",
                Some("text_document") => "text",
                Some("float_list") => "number_list",
                Some("bytes") => "binary",
                Some("string") => "string",
                _ => "other_value",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::{AuthorId, CommandRegistry, Stage, SublayerId, Value, loro::ExportMode};
    use serde_json::json;

    #[test]
    fn anonymous_report_keeps_json_order_totals_and_ties() {
        use std::collections::BTreeMap;

        #[derive(Serialize)]
        struct Previous {
            file_bytes: u64,
            stored_bytes: BTreeMap<Kind, u64>,
            payload_bytes: BTreeMap<Kind, Bytes>,
            largest: Vec<PreviousItem>,
        }
        #[derive(Serialize)]
        struct PreviousItem {
            kind: Kind,
            #[serde(flatten)]
            bytes: Bytes,
        }
        let mut report = Report::default();
        let mut previous = Previous {
            file_bytes: 0,
            stored_bytes: BTreeMap::new(),
            payload_bytes: BTreeMap::new(),
            largest: Vec::new(),
        };
        for kind in ["versions", "asset", "font", "asset"] {
            *report.stored_bytes.entry(kind) += 7;
            *previous.stored_bytes.entry(kind).or_default() += 7;
            for current_bytes in [4, 9, 2] {
                let bytes = || Bytes {
                    current_bytes,
                    history_bytes: 10 - current_bytes,
                };
                report.add(kind, bytes());
                let sum = previous.payload_bytes.entry(kind).or_default();
                sum.current_bytes += current_bytes;
                sum.history_bytes += 10 - current_bytes;
                previous.largest.push(PreviousItem {
                    kind,
                    bytes: bytes(),
                });
            }
        }
        previous
            .largest
            .sort_by_key(|i| std::cmp::Reverse((i.kind, i.bytes.current_bytes)));
        previous.largest.truncate(10);
        assert_eq!(
            serde_json::to_string_pretty(&report).unwrap(),
            serde_json::to_string_pretty(&previous).unwrap()
        );
    }

    #[test]
    fn retained_base_counts_once_even_after_replacement() {
        let reg = CommandRegistry::with_builtins();
        let author = AuthorId::new("user:editor").unwrap();
        let mut stage = Stage::new();
        reg.execute(
            &mut stage,
            &author,
            "prim.create",
            json!({"path":"/Fx","prim_type":"Effect"}),
        )
        .unwrap();
        let set = |stage: &mut Stage, n| {
            let value = Value::Bytes(vec![12; n].into());
            reg.execute(
                stage,
                &author,
                "attr.set",
                json!({"path":"/Fx","attr":"state","value":value}),
            )
            .unwrap();
            serde_json::to_string(&value).unwrap().len() as u64
        };
        set(&mut stage, 4096);
        let old = set(&mut stage, 3072);
        let doc = stage.sublayer(&SublayerId::root()).unwrap().doc().clone();
        let cut = doc.oplog_frontiers();
        let new = set(&mut stage, 512);
        let bytes = doc.export(ExportMode::shallow_snapshot(&cut)).unwrap();
        let shallow = LoroDoc::new();
        shallow.import(&bytes).unwrap();
        assert!(shallow.is_shallow());
        let mut report = Report::default();
        properties(&shallow, &mut report).unwrap();
        assert_eq!(shallow.state_frontiers(), shallow.oplog_frontiers());
        let state = report.payload_bytes.entry("effect_state");
        assert_eq!((state.current_bytes, state.history_bytes), (new, old));
    }
}
