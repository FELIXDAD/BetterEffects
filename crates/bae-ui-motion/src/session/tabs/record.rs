//! The existing `view.timelines` record, directly in the manifest's JSON tree.
//! Selection order matters. Only disclosure sets and map keys are unordered.

use super::*;
use serde_json::{Map, Value as Json};

type Props = Vec<(PrimPath, String)>;
type Reveals = HashMap<PrimPath, Reveal>;

pub(super) fn save(session: &Session) -> Json {
    let mut tabs = Map::new();
    for (path, tab) in &session.tabs {
        if session.active_comp.as_ref() != Some(path) {
            tabs.insert(path.as_str().into(), write_tab(tab, None));
        }
    }
    if let Some(active) = &session.active_comp {
        let value = match session.tabs.get(active) {
            Some(tab) => write_tab(tab, Some(session)),
            None => write_tab(&Tab::default(), Some(session)),
        };
        tabs.insert(active.as_str().into(), value);
    }
    Json::Array(vec![Json::Object(tabs), write_reveals(&session.reveal)])
}

fn write_tab(tab: &Tab, active: Option<&Session>) -> Json {
    // The active tab's selections live in the session until we switch away.
    let (graph, layers, props, keys, curves) = match active {
        Some(s) => (
            s.graph_editor,
            &s.selected_layers,
            &s.selected_props,
            &s.selected_keys,
            &s.graph_set,
        ),
        None => (tab.graph, &tab.layers, &tab.props, &tab.keys, &tab.curves),
    };
    let mut fields = Map::new();
    fn put(fields: &mut Map<String, Json>, name: &str, value: Json) {
        fields.insert(name.to_owned(), value);
    }
    put(
        &mut fields,
        "timeline",
        tab.timeline.map_or(Json::Null, |(zoom, scroll, y)| {
            Json::Array(vec![zoom.into(), scroll.0.into(), y.into()])
        }),
    );
    put(
        &mut fields,
        "viewer",
        tab.viewer.map_or(Json::Null, |(zoom, [x, y], fit)| {
            Json::Array(vec![
                zoom.into(),
                Json::Array(vec![x.into(), y.into()]),
                fit.into(),
            ])
        }),
    );
    // JSON objects already sort closed and folded rows by name. Expanded rows
    // are the one set represented by an array rather than an object.
    let mut expanded: Vec<_> = tab.expanded.iter().map(String::as_str).collect();
    expanded.sort_unstable();
    put(&mut fields, "expanded", expanded.into());
    put(&mut fields, "closed", write_reveals(&tab.closed));
    put(&mut fields, "folded", write_reveals(&tab.folded));
    put(&mut fields, "graph", graph.into());
    put(
        &mut fields,
        "layers",
        Json::Array(layers.iter().map(|p| p.as_str().into()).collect()),
    );
    put(&mut fields, "props", write_props(props));
    put(
        &mut fields,
        "keys",
        Json::Array(
            keys.iter()
                .map(|key| {
                    let mut object = Map::new();
                    put(&mut object, "path", key.path.as_str().into());
                    put(&mut object, "attr", key.attr.as_str().into());
                    put(&mut object, "time", key.time.0.into());
                    Json::Object(object)
                })
                .collect(),
        ),
    );
    put(&mut fields, "curves", write_props(curves));
    Json::Object(fields)
}

fn write_props(props: &[(PrimPath, String)]) -> Json {
    Json::Array(
        props
            .iter()
            .map(|(p, attr)| Json::Array(vec![p.as_str().into(), attr.as_str().into()]))
            .collect(),
    )
}

fn write_reveals(rows: &HashMap<impl AsRef<str>, Reveal>) -> Json {
    let mut object = Map::new();
    for (name, what) in rows {
        object.insert(name.as_ref().into(), write_reveal(what));
    }
    Json::Object(object)
}

fn write_reveal(what: &Reveal) -> Json {
    let (name, value) = match what {
        Reveal::Keyframed => return "Keyframed".into(),
        Reveal::Animated => return "Animated".into(),
        Reveal::Modified => return "Modified".into(),
        Reveal::Attrs(attrs) => (
            "Attrs",
            Json::Array(attrs.iter().map(|a| a.as_str().into()).collect()),
        ),
        Reveal::Props(props) => ("Props", write_props(props)),
        Reveal::Grouped(props) => ("Grouped", write_props(props)),
    };
    let mut object = Map::new();
    object.insert(name.into(), value);
    Json::Object(object)
}

// Parse the entire record before changing anything in the session.
pub(super) fn read(record: &Json) -> Option<(Tabs, Reveals)> {
    let [tabs, reveal] = record.as_array()?.as_slice() else {
        return None;
    };
    let tabs = tabs.as_object()?;
    let mut result = HashMap::with_capacity(tabs.len());
    for (name, tab) in tabs {
        result.insert(PrimPath::new(name).ok()?, Box::new(read_tab(tab)?));
    }
    Some((result, read_reveals(reveal)?))
}

// Like the original derived reader, accept both named and positional fields.
// Missing tab fields default; invalid fields fail the whole record.
fn field<'a>(row: &'a Json, name: &str, index: usize) -> Option<&'a Json> {
    match row {
        Json::Object(fields) => fields.get(name),
        Json::Array(fields) => fields.get(index),
        _ => None,
    }
}

// A JSON integer may exceed f64's exact range. Match serde's direct cast.
fn coordinate(value: &Json) -> Option<f32> {
    if let Some(n) = value.as_i64() {
        Some(n as f32)
    } else if let Some(n) = value.as_u64() {
        Some(n as f32)
    } else {
        Some(value.as_f64()? as f32)
    }
}

fn read_tab(row: &Json) -> Option<Tab> {
    if !row.is_object() && row.as_array()?.len() > 10 {
        return None;
    }
    let mut tab = Tab::default();
    if let Some(value) = field(row, "timeline", 0).filter(|v| !v.is_null()) {
        let [zoom, scroll, y] = value.as_array()?.as_slice() else {
            return None;
        };
        tab.timeline = Some((coordinate(zoom)?, Time(scroll.as_i64()?), coordinate(y)?));
    }
    if let Some(value) = field(row, "viewer", 1).filter(|v| !v.is_null()) {
        let [zoom, pan, fit] = value.as_array()?.as_slice() else {
            return None;
        };
        let [x, y] = pan.as_array()?.as_slice() else {
            return None;
        };
        let zoom = if zoom.is_null() {
            None
        } else {
            Some(coordinate(zoom)?)
        };
        tab.viewer = Some((zoom, [coordinate(x)?, coordinate(y)?], fit.as_bool()?));
    }
    if let Some(value) = field(row, "expanded", 2) {
        let names = value.as_array()?;
        let expanded = &mut *tab.expanded;
        expanded.reserve(names.len());
        for name in names {
            expanded.insert(name.as_str()?.to_owned());
        }
    }
    if let Some(value) = field(row, "closed", 3) {
        let rows = value.as_object()?;
        let closed = &mut *tab.closed;
        closed.reserve(rows.len());
        for (name, what) in rows {
            closed.insert(name.clone(), read_reveal(what)?);
        }
    }
    if let Some(value) = field(row, "folded", 4) {
        *tab.folded = read_reveals(value)?;
    }
    if let Some(value) = field(row, "graph", 5) {
        tab.graph = value.as_bool()?;
    }
    if let Some(value) = field(row, "layers", 6) {
        let layers = value.as_array()?;
        tab.layers.reserve(layers.len());
        for p in layers {
            tab.layers.push(PrimPath::new(p.as_str()?).ok()?);
        }
    }
    if let Some(value) = field(row, "props", 7) {
        tab.props = read_props(value)?;
    }
    if let Some(value) = field(row, "keys", 8) {
        let keys = value.as_array()?;
        tab.keys.reserve(keys.len());
        for key in keys {
            if !key.is_object() && key.as_array()?.len() != 3 {
                return None;
            }
            tab.keys.push(KeyRef::new(
                PrimPath::new(field(key, "path", 0)?.as_str()?).ok()?,
                field(key, "attr", 1)?.as_str()?,
                Time(field(key, "time", 2)?.as_i64()?),
            ));
        }
    }
    if let Some(value) = field(row, "curves", 9) {
        tab.curves = read_props(value)?;
    }
    Some(tab)
}

fn read_props(value: &Json) -> Option<Props> {
    let entries = value.as_array()?;
    let mut props = Vec::with_capacity(entries.len());
    for entry in entries {
        let [path, name] = entry.as_array()?.as_slice() else {
            return None;
        };
        props.push((
            PrimPath::new(path.as_str()?).ok()?,
            name.as_str()?.to_owned(),
        ));
    }
    Some(props)
}

fn read_reveals(value: &Json) -> Option<Reveals> {
    let rows = value.as_object()?;
    let mut result = HashMap::with_capacity(rows.len());
    for (name, what) in rows {
        result.insert(PrimPath::new(name).ok()?, read_reveal(what)?);
    }
    Some(result)
}

fn read_reveal(value: &Json) -> Option<Reveal> {
    let (name, payload) = match value {
        Json::String(name) => (name.as_str(), &Json::Null),
        Json::Object(obj) if obj.len() == 1 => {
            let (name, payload) = obj.iter().next()?;
            (name.as_str(), payload)
        }
        _ => return None,
    };
    match name {
        "Keyframed" if payload.is_null() => Some(Reveal::Keyframed),
        "Animated" if payload.is_null() => Some(Reveal::Animated),
        "Modified" if payload.is_null() => Some(Reveal::Modified),
        "Attrs" => {
            let names = payload.as_array()?;
            let mut attrs = Vec::with_capacity(names.len());
            for a in names {
                attrs.push(a.as_str()?.to_owned());
            }
            Some(Reveal::Attrs(attrs))
        }
        "Props" => Some(Reveal::Props(read_props(payload)?)),
        "Grouped" => Some(Reveal::Grouped(read_props(payload)?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type Legacy = (HashMap<PrimPath, Box<Tab>>, Reveals);

    #[test]
    fn both_readers_agree_on_old_records_and_the_new_writer() {
        let saved = json!([{
            "/A": {
                "timeline":[0.25, -850000000000000001_i64, 255.5],
                "viewer":[null, [0.1, -6.5], false],
                "expanded":["Z","A","Z"],
                "closed":{"group#1":{"Grouped":[["/A/B","opacity"],["/A/A","x"]]}},
                "folded":{"/A/B":"Keyframed","/A/A":"Animated"},
                "layers":["/A/B","/A/A"],"graph":true,
                "keys":[{"path":"/A/B","attr":"scale","time":i64::MAX}],
                "props":[["/A/B","y"],["/A/B","x"]],"curves":[["/A/B","x"]],
                "unknown":true
            },
            "/B": {"viewer":[1.25, [-3, 5], true]}, "/C": {}
        }, {"/A/B":{"Attrs":["y","x"]}, "/A/A":{"Props":[["/A/A","x"]]}, "/B/C":"Modified"}]);
        let old: Legacy = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(read(&saved).unwrap(), old);
        let mut s = Session::default();
        (s.tabs, s.reveal) = old.clone();
        s.open_comp(&PrimPath::new("/A").unwrap());
        let next = s.tab_state();
        assert_eq!(serde_json::from_value::<Legacy>(next.clone()).unwrap(), old);
        assert_eq!(read(&next).unwrap(), old);
        assert_eq!(next[0]["/A"]["expanded"], json!(["A", "Z"]));
        s.selected_layers.reverse();
        assert_eq!(s.tab_state()[0]["/A"]["layers"], json!(["/A/A", "/A/B"]));
    }

    #[test]
    fn positional_defaults_and_malformed_records_match_the_derived_reader() {
        for data in [
            json!([ {"/A":[null,null,[],{},{},true,[],[],[["/p","a",2]]]}, {} ]),
            json!([ {"/A":[]}, {"/p":{"Modified":null}} ]),
            json!([ {"/A":{"timeline":[9007199791611905_i64,1,0]}}, {} ]),
            json!([ {"/A":{"timeline":[0,1]}}, {} ]),
            json!([ {"/A":{"props":[["bad","a"]]}}, {} ]),
            json!([ {"/A":{"graph":null}}, {} ]),
            json!([ {"/A":{"viewer":[1,[1],false]}}, {} ]),
            json!([ {"/A":{"keys":[["/p","attr",0,1]]}}, {} ]),
            json!([ {"/A":{"folded":{"bad":"Animated"}}}, {} ]),
            json!([ {"/A":{}}, {"/p":{"Attrs":[],"Props":[]}} ]),
            json!([ {"/A":{}}, {"/p":"unknown"} ]),
            json!([{}, {}, {}]),
        ] {
            let old = serde_json::from_value::<Legacy>(data.clone()).ok();
            assert_eq!(read(&data), old, "{data}");
        }
    }

    #[test]
    fn malformed_tail_does_not_replace_the_active_selection() {
        let mut s = Session::default();
        s.open_comp(&PrimPath::new("/A").unwrap());
        s.graph_editor = true;
        s.selected_layers.push(PrimPath::new("/A/B").unwrap());
        let before = s.tab_state();
        s.restore_tabs(&Stage::new(), &json!([{}, {"/A":"Invalid"}]));
        assert_eq!(s.tab_state(), before);
    }
}
