//! The names BAE's paths have, kept in an `.aep`.
//!
//! An `.aep` has the names the user sees; the reader makes the paths from them.
//! BAE's own may be others: a renamed layer keeps its path, and an item with one
//! of BAE's Chinese default names has the English one in it. What is random
//! starts from the path (`wiggle`, `random`, particles, grain, Dissolve), so it
//! would move otherwise once the project is opened again.
//!
//! Those that would be others are listed in the XMP metadata AE has after the
//! file's body, where AE and scripts keep what is no part of the project; AE
//! keeps what it does not know there. A file without such names is not touched.

use std::collections::{HashMap, HashSet};

use bae_model::{AttrSpec, PrimPath, PrimTree, PrimType, Value};

use super::settings::FILE_RATE;
use super::write::{children, id_in, sequence_length, string, value};
use crate::Interchange;
use crate::import::unique_name;

/// Where the list is, and its namespace.
const NAMESPACE: &str = "http://ns.bae/aep/1.0/";
const OPEN: &str = "<bae:paths>";
const CLOSE: &str = "</bae:paths>";

/// Where a prim is (`l37/effects/0`: the first effect of the layer with that id),
/// the name the user sees, and that of its path. (Another name there: another
/// prim, or one renamed in AE since.)
type Named = (String, String, String);

// An '@' address names a restored prim path. Extension data is a string;
// editing state is typed and limited to the attributes below.
fn extension(path: &str, name: &str) -> bool {
    name.starts_with("extension:data:")
        || (path == "/project" && name.starts_with("extension:effect:"))
}

/// BAE editing state. The pictures (including generated footage, masks and
/// camera keyframes) must still pass the ordinary AE writer and read-back.
/// Do not exempt a namespace: a new setting could change the picture.
pub(crate) fn editing(ty: &str, name: &str, a: &AttrSpec) -> bool {
    if a.expression.is_some() {
        return false;
    }
    if (ty, name) == ("Layer", "vision:fill_expansion") {
        let valid = |v: &Value| v.as_f64().is_some_and(|x| (0.0..=64.0).contains(&x));
        return !a.is_empty()
            && a.value.as_ref().is_none_or(valid)
            && a.keyframes.values().all(|k| valid(&k.value));
    }
    if a.is_animated() {
        return false;
    }
    let Some(value) = &a.value else { return false };
    match (ty, name, value) {
        ("Asset", "vision:fill_footage" | "timecode:drop_frame", Value::Bool(_))
        | ("Asset", "timecode:start_frame", Value::Int(_))
        | ("Layer", "vision:reference_frame", Value::Bool(_))
        | ("Layer", "roto:owner", Value::PrimRef(_))
        | ("Comp" | "Layer", "vr:role", Value::String(_))
        | ("Comp", "vr:master" | "vr:atlas" | "vr:scene", Value::PrimRef(_))
        | ("Layer", "vr:master", Value::PrimRef(_))
        | ("Comp", "vr:face", Value::String(_))
        | ("Comp", "vr:format" | "vr:aspect" | "vr:width" | "vr:order", Value::Int(_))
        | ("Comp", "vr:pan" | "vr:tilt", Value::Float(_))
        | ("Effect", "tracker:camera", Value::PrimRef(_))
        | ("Effect", "tracker:solution", Value::Bytes(_))
        | ("Effect", "tracker:ground" | "tracker:timing", Value::FloatList(_))
        | ("Effect", "tracker:needs_solve", Value::Bool(_))
        | ("Effect", "tracker:average_error", Value::Float(_))
        | ("Effect", "tracker:settings" | "tracker:method" | "tracker:points", Value::String(_)) => {
            true
        }
        ("Effect", key, Value::Bytes(_)) => key.starts_with("tracker:measured:"),
        ("Effect", key, Value::Vec2([low, high])) => {
            low < high
                && key
                    .strip_prefix("slider_range:")
                    .is_some_and(|s| s.parse::<u32>().is_ok())
        }
        _ => false,
    }
}

/// A change to BAE's editing state alone never requires a rewrite of the AE
/// body. In particular, keep the exact settings of uninstalled effects.
pub fn same_body(before: &[PrimTree], after: &[PrimTree]) -> bool {
    fn same(a: &bae_model::PrimSpec, b: &bae_model::PrimSpec) -> bool {
        if a == b {
            return true;
        }
        let bae_model::PrimSpec {
            specifier,
            prim_type,
            attrs,
            references,
        } = a;
        let Some(ty) = prim_type else { return false };
        let native =
            |(name, attr): &(&bae_model::AttrName, &AttrSpec)| !editing(ty.as_str(), name, attr);
        *specifier == b.specifier
            && *prim_type == b.prim_type
            && *references == b.references
            && attrs
                .iter()
                .filter(native)
                .eq(b.attrs.iter().filter(native))
    }
    before.len() == after.len()
        && before.iter().zip(after).all(|(a, b)| {
            a.name == b.name && same(&a.spec, &b.spec) && same_body(&a.children, &b.children)
        })
}

// Asset paths depend on the project folders. Use AE's item id and the file
// name so replacing the footage in AE does not tag the replacement as a fill.
fn item_key(t: &PrimTree) -> Option<String> {
    let file = string(t, "file:original")?.rsplit(['/', '\\']).next()?;
    Some(format!("!{}:{}", asset_id(t)?, file))
}

fn restore_edit(t: &mut PrimTree, name: &str, text: &str) {
    // Never let a foreign XMP entry overwrite a native value.
    // A fill can be offered for deletion. Only BAE's generated PNGs qualify.
    if name == "vision:fill_footage" {
        let Some(file) = string(t, "file:original") else {
            return;
        };
        let mut parts = file.rsplit(['/', '\\']);
        if parts.next() != Some("frame_00000000.png")
            || !parts.next().is_some_and(|s| s.starts_with("sequence-"))
            || parts.next() != Some("BAE Generated")
        {
            return;
        }
    }
    if let Some(ty) = &t.spec.prim_type
        && !t.spec.attrs.contains_key(name)
        && let Ok(a) = serde_json::from_str(text)
        && editing(ty.as_str(), name, &a)
    {
        t.spec.attrs.insert(name.into(), a);
    }
}

#[derive(Default)]
struct ExtensionLimits<'a> {
    plugins: HashMap<&'a str, usize>,
    data: usize,
    definitions: usize,
    count: usize,
}

impl<'a> ExtensionLimits<'a> {
    fn add(&mut self, attr: &'a str, size: usize) -> Result<(), crate::Error> {
        if let Some(key) = attr.strip_prefix("extension:data:") {
            let (id, _) = key
                .split_once(':')
                .ok_or_else(|| super::format_error("invalid extension data key"))?;
            let used = self.plugins.entry(id).or_default();
            *used += size;
            self.data += size;
            let limit = if size > 256 << 10 {
                "256 KiB"
            } else if *used > 1 << 20 {
                "1 MiB"
            } else if self.data > 4 << 20 {
                "4 MiB"
            } else {
                return Ok(());
            };
            // The attribute spelling escapes the dots of a reverse-DNS id.
            return Err(super::format_error(format!(
                "extension {} exceeds the .aep data limit ({limit})",
                id.replace('_', ".")
            )));
        }
        self.definitions += size;
        self.count += 1;
        if self.count > 64 || self.definitions > 1 << 20 || size > 256 << 10 {
            return Err(super::format_error("project effect limit exceeded"));
        }
        Ok(())
    }
}

/// Keep editing state and extension data alongside path names, independently of
/// whether the writer reused a body or encoded it from scratch.
pub fn with_extensions(doc: &Interchange, file: Vec<u8>) -> Result<Vec<u8>, crate::Error> {
    fn collect<'a>(
        tree: &'a PrimTree,
        index: usize,
        path: &mut String,
        list: &mut Vec<Named>,
        limits: &mut ExtensionLimits<'a>,
    ) -> Result<(), crate::Error> {
        let at = path.len();
        path.push('/');
        path.push_str(&tree.name);
        for (attr, spec) in &tree.spec.attrs {
            if extension(path, attr)
                && let Some(Value::String(data)) = &spec.value
                && !data.is_empty()
            {
                limits.add(attr, data.len())?;
                list.push((format!("@{path}"), attr.to_string(), data.clone()));
            } else if let Some(ty) = &tree.spec.prim_type
                && editing(ty.as_str(), attr, spec)
            {
                let key = if ty == &PrimType::ASSET {
                    let Some(key) = item_key(tree) else { continue };
                    key
                } else if ty == &PrimType::EFFECT
                    && let Some(mn) = string(tree, "match_name")
                {
                    // AE localizes the display name on save. As in the
                    // native effect list, require the slot and match name.
                    format!("@{}/#{index}:{mn}", &path[..at])
                } else {
                    format!("@{path}")
                };
                let text = serde_json::to_string(spec).expect("editing attribute");
                list.push((key, attr.to_string(), text));
            }
        }
        for (i, child) in tree.children.iter().enumerate() {
            collect(child, i, path, list, limits)?;
        }
        path.truncate(at);
        Ok(())
    }
    let mut list = listed(&file).unwrap_or_default();
    let before = list.len();
    list.retain(|(key, _, _)| !key.starts_with("@/") && !key.starts_with('!'));
    let old = list.len() != before;
    let kept = list.len();
    let mut path = String::new();
    let mut limits = ExtensionLimits::default();
    for (i, tree) in doc.prims.iter().enumerate() {
        collect(tree, i, &mut path, &mut list, &mut limits)?;
    }
    if !old && kept == list.len() {
        return Ok(file);
    }
    let bare = without(file);
    if list.is_empty() {
        return Ok(bare);
    }
    let bytes = put(bare, &serde_json::to_string(&list).expect("strings"));
    if listed(&bytes).is_none() {
        return Err(super::format_error("could not keep extension data in XMP"));
    }
    Ok(bytes)
}

fn restore_extensions(doc: &mut Interchange, data: Vec<Named>) {
    for (key, attr, text) in data {
        let Some(path) = key.strip_prefix('@') else {
            continue;
        };
        if attr.len() > 256 || (extension(path, &attr) && text.len() > 256 << 10) {
            continue;
        }
        let (path, effect) = match path.split_once("/#") {
            Some((group, slot)) => (group, Some(slot)),
            None => (path, None),
        };
        let mut trees = doc.prims.as_mut_slice();
        let mut parts = path.split('/').skip(1).peekable();
        while let Some(name) = parts.next() {
            let Some(tree) = trees.iter_mut().find(|t| t.name == name) else {
                break;
            };
            if parts.peek().is_none() {
                if let Some(slot) = effect {
                    if let Some((index, mn)) = slot.split_once(':')
                        && let Ok(i) = index.parse::<usize>()
                        && let Some(fx) = tree.children.get_mut(i)
                        && fx.spec.prim_type.as_ref() == Some(&PrimType::EFFECT)
                        && string(fx, "match_name") == Some(mn)
                    {
                        restore_edit(fx, &attr, &text);
                    }
                } else if extension(path, &attr) {
                    if tree.spec.prim_type.as_ref().is_some_and(|ty| {
                        ty == &PrimType::PROJECT
                            || ty == &PrimType::LAYER
                            || ty == &PrimType::EFFECT
                    }) {
                        super::set(&mut tree.spec, &attr, Value::String(text));
                    }
                } else if tree.spec.prim_type.as_ref() != Some(&PrimType::ASSET) {
                    restore_edit(tree, &attr, &text);
                }
                break;
            }
            trees = tree.children.as_mut_slice();
        }
    }
}

/// `file`, an `.aep` of `doc` ([`super::with_ids`]) that `back` was read from, with
/// the names of the paths of `doc` it would be opened without.
pub(super) fn keep(doc: &Interchange, back: &Interchange, file: Vec<u8>) -> Vec<u8> {
    let bare = without(file);
    let mut list = Vec::new();
    let theirs: HashMap<String, &PrimTree> = numbered(back).collect();
    for (id, ours) in numbered(doc) {
        if let Some(theirs) = theirs.get(&id) {
            compare(&id, ours, theirs, &mut list);
        }
    }
    // AE has just one rate for a sequence. Keep the import rate for BAE's
    // Interpret Footage, keyed by item and the range and rate AE received.
    let mut original = HashMap::new();
    for t in children(&doc.prims, "assets") {
        if let Some(Value::FrameRate(rate)) = value(t, FILE_RATE)
            && string(t, "kind") == Some("sequence")
            && let Some(id) = asset_id(t)
        {
            original.insert(id, rate);
        }
    }
    // Compare against the actual encoded range, pattern and rounded AE rate.
    if !original.is_empty() {
        for t in children(&back.prims, "assets") {
            if let Some(id) = asset_id(t)
                && let Some(rate) = original.get(&id)
                && let Some(shown) = sequence(t)
            {
                list.push((
                    format!("s{id}"),
                    shown,
                    format!("{}_{}", rate.num, rate.den),
                ));
            }
        }
    }
    if list.is_empty() {
        return bare;
    }
    let json = serde_json::to_string(&list).expect("texts");
    put(bare, &json)
}

fn asset_id(t: &PrimTree) -> Option<u32> {
    id_in(t, "ae:id").or_else(|| id_in(t, bae_model::AE_ID))
}

fn sequence(t: &PrimTree) -> Option<String> {
    let pattern = string(t, "sequence:pattern")?;
    let Value::FrameRate(rate) = value(t, "frame_rate")? else {
        return None;
    };
    let first = value(t, "sequence:first_frame")
        .and_then(Value::as_f64)
        .unwrap_or_default();
    let count = sequence_length(t);
    Some(format!(
        "{}:{}:{first}:{count}:{pattern}",
        rate.num, rate.den
    ))
}

/// The comps and layers of a project, by their ids in the file.
fn numbered(doc: &Interchange) -> impl Iterator<Item = (String, &PrimTree)> {
    let id = |t: &PrimTree, kind: &str| {
        let value = |k: &str| t.spec.attrs.get(k).and_then(|a| a.value.as_ref());
        match value("ae:id").or(value(bae_model::AE_ID)) {
            Some(Value::Int(id)) => Some(format!("{kind}{id}")),
            _ => None,
        }
    };
    children(&doc.prims, "comps").iter().flat_map(move |comp| {
        let layers = children(&comp.children, "layers").iter();
        let layers = layers.filter_map(move |l| Some((id(l, "l")?, l)));
        id(comp, "c").map(|id| (id, comp)).into_iter().chain(layers)
    })
}

/// Whether something in `t` may be random by where it is: an expression.
fn moves(t: &PrimTree) -> bool {
    t.spec.attrs.values().any(|a| a.expression.is_some()) || t.children.iter().any(moves)
}

/// Lists what of `ours`, at `place`, has another path in `theirs`: itself, its
/// effects, and what else has expressions.
fn compare(place: &str, ours: &PrimTree, theirs: &PrimTree, list: &mut Vec<Named>) {
    if ours.name != theirs.name
        && let Some(shown) = string(ours, "name")
        && Some(shown) == string(theirs, "name")
    {
        list.push((place.to_owned(), shown.to_owned(), ours.name.clone()));
    }
    for group in &ours.children {
        if group.name == "layers" {
            continue;
        }
        let there = children(&theirs.children, &group.name);
        if there.len() != group.children.len() {
            continue;
        }
        for (i, (a, b)) in group.children.iter().zip(there).enumerate() {
            let effect = a.spec.prim_type.as_ref() == Some(&PrimType::EFFECT);
            if effect || moves(a) {
                compare(&format!("{place}/{}/{i}", group.name), a, b, list);
            }
        }
    }
}

/// `doc` as it was read from `file`, with the names of its paths as [`keep`] left
/// them in the file.
pub(super) fn restore(doc: &mut Interchange, file: &[u8]) {
    let Some(list) = listed(file) else {
        return;
    };
    let (data, list): (Vec<_>, Vec<_>) = list
        .into_iter()
        .partition(|(key, _, _)| key.starts_with("@/"));
    let mut items = HashMap::<_, Vec<_>>::new();
    let names = list.into_iter().filter_map(|(key, name, text)| {
        if key.starts_with('!') {
            items.entry(key).or_default().push((name, text));
            None
        } else {
            Some((key, name, text))
        }
    });
    let names = names.filter(|(_, _, path)| bae_model::validate_name(path).is_ok());
    let mut names = Names {
        of: names
            .map(|(place, shown, path)| (place, (shown, path)))
            .collect(),
        lists: HashSet::new(),
        moved: HashMap::new(),
    };
    if let Some(assets) = doc.prims.iter_mut().find(|t| t.name == "assets") {
        for t in &mut assets.children {
            if !items.is_empty()
                && let Some(data) = item_key(t).and_then(|key| items.remove(&key))
            {
                for (attr, text) in data {
                    restore_edit(t, &attr, &text);
                }
            }
            if let Some(id) = asset_id(t)
                && let Some((saved, original)) = names.of.get(&format!("s{id}"))
                && sequence(t).as_ref() == Some(saved)
                && let Some((num, den)) = original.split_once('_')
                && let (Ok(num), Ok(den)) = (num.parse(), den.parse())
                && (1.0..=65535.).contains(&bae_model::FrameRate::new(num, den).as_f64())
            {
                let rate = bae_model::FrameRate::new(num, den);
                let duration = rate.frame_to_time(sequence_length(t));
                super::set(&mut t.spec, FILE_RATE, Value::FrameRate(rate));
                super::set(&mut t.spec, "duration", Value::Time(duration));
            }
        }
    }
    for place in names.of.keys() {
        let mut place = place.as_str();
        while let Some((list, _)) = place.rsplit_once('/') {
            names.lists.insert(list.to_owned());
            place = list.rsplit_once('/').map_or("", |(prim, _)| prim);
        }
    }
    if let Some(comps) = doc.prims.iter_mut().find(|t| t.name == "comps") {
        names.give(&mut comps.children, "/comps", "/comps", &Of::Ids("c"));
    }
    let moved = names.moved;
    if moved.is_empty() {
        return restore_extensions(doc, data);
    }
    // (What refers to something in a renamed prim refers to it by its path too.)
    let to = |p: &PrimPath| {
        let mut above = Some(p.clone());
        while let Some(from) = above {
            if let Some(to) = moved.get(&from) {
                return p.reparent(&from, to);
            }
            above = from.parent();
        }
        None
    };
    doc.prims.iter_mut().for_each(|t| retarget(t, &to));
    // References in editing state already use the restored names.
    restore_extensions(doc, data);
}

/// How the prims of a list are told apart: by their ids, or by their places in it.
enum Of {
    Ids(&'static str),
    Places(String),
}

struct Names {
    /// By where they are: the name shown, and that of the path.
    of: HashMap<String, (String, String)>,
    /// The lists with some of them.
    lists: HashSet<String>,
    /// What has another path now.
    moved: HashMap<PrimPath, PrimPath>,
}

impl Names {
    /// Gives `trees`, in what was `from` and is `to` now, their names, and what is in
    /// them.
    fn give(&mut self, trees: &mut [PrimTree], from: &str, to: &str, of: &Of) {
        let place = |i: usize, t: &PrimTree| match of {
            Of::Places(list) => Some(format!("{list}/{i}")),
            Of::Ids(kind) => match t.spec.attrs.get(bae_model::AE_ID)?.value {
                Some(Value::Int(id)) => Some(format!("{kind}{id}")),
                _ => None,
            },
        };
        let places = trees.iter().enumerate().map(|(i, t)| place(i, t));
        let places: Vec<_> = places.collect();
        let before: Vec<String> = trees.iter().map(|t| t.name.clone()).collect();
        let mut taken = HashSet::new();
        // First those that are listed: the others give way, as in the project.
        let mut others = Vec::new();
        for (i, t) in trees.iter_mut().enumerate() {
            let known = places[i].as_ref().and_then(|p| self.of.remove(p));
            let known = known.filter(|(shown, _)| string(t, "name") == Some(shown));
            match known {
                Some((_, path)) if taken.insert(path.clone()) => t.name = path,
                _ => others.push(i),
            }
        }
        for i in others {
            let name = unique_name(&trees[i].name, |n| taken.contains(n));
            taken.insert(name.clone());
            trees[i].name = name;
        }
        for ((t, was), place) in trees.iter_mut().zip(before).zip(places) {
            let (from, to) = (format!("{from}/{was}"), format!("{to}/{}", t.name));
            if from != to
                && let (Ok(from), Ok(to)) = (PrimPath::new(&from), PrimPath::new(&to))
            {
                self.moved.insert(from, to);
            }
            for group in &mut t.children {
                let of = match &place {
                    _ if group.name == "layers" => Of::Ids("l"),
                    Some(place) => Of::Places(format!("{place}/{}", group.name)),
                    None => continue,
                };
                if matches!(&of, Of::Places(list) if !self.lists.contains(list)) {
                    continue;
                }
                let (from, to) = (
                    format!("{from}/{}", group.name),
                    format!("{to}/{}", group.name),
                );
                self.give(&mut group.children, &from, &to, &of);
            }
        }
    }
}

fn retarget(t: &mut PrimTree, to: &impl Fn(&PrimPath) -> Option<PrimPath>) {
    for a in t.spec.attrs.values_mut() {
        let keys = a.keyframes.values_mut().map(|k| &mut k.value);
        for v in a.value.iter_mut().chain(keys) {
            if let Value::PrimRef(p) | Value::AssetRef(p) = v
                && let Some(now) = to(p)
            {
                *p = now;
            }
        }
    }
    t.children.iter_mut().for_each(|c| retarget(c, to));
}

/// Where the metadata after the file's body starts.
pub(super) fn body_end(file: &[u8]) -> Option<usize> {
    let len = u32::from_be_bytes(file.get(4..8)?.try_into().ok()?) as usize;
    len.checked_add(8).filter(|end| *end <= file.len())
}

/// The list in `file`, if there is one.
fn listed(file: &[u8]) -> Option<Vec<Named>> {
    let xmp = std::str::from_utf8(&file[body_end(file)?..]).ok()?;
    let start = xmp.find(OPEN)? + OPEN.len();
    let end = start + xmp[start..].find(CLOSE)?;
    let text = xmp[start..end]
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    serde_json::from_str(&text).ok()
}

/// `file` without a list.
pub(super) fn without(mut file: Vec<u8>) -> Vec<u8> {
    let Some(body) = body_end(&file) else {
        return file;
    };
    if let Some((from, to)) = std::str::from_utf8(&file[body..]).ok().and_then(list_range) {
        file.drain(body + from..body + to);
    }
    file
}

/// The list in the XMP trailer, with its wrapper when BAE wrote it.
pub(super) fn list_range(xmp: &str) -> Option<(usize, usize)> {
    let open = xmp.find(OPEN)?;
    let close = open + xmp[open..].find(CLOSE)? + CLOSE.len();
    // (With what it stands in, when it is alone there, as BAE writes it.)
    let (before, after) = (&xmp[..open], &xmp[close..]);
    let alone = format!("<rdf:Description rdf:about=\"\" xmlns:bae=\"{NAMESPACE}\">");
    match before.ends_with(&alone) && after.starts_with("</rdf:Description>") {
        true => Some((open - alone.len(), close + "</rdf:Description>".len())),
        false => Some((open, close)),
    }
}

/// `file` with the list `json`.
fn put(mut file: Vec<u8>, json: &str) -> Vec<u8> {
    let Some(body) = body_end(&file) else {
        return file;
    };
    let text = json
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let part = format!(
        "<rdf:Description rdf:about=\"\" xmlns:bae=\"{NAMESPACE}\">{OPEN}{text}{CLOSE}</rdf:Description>"
    );
    let end = std::str::from_utf8(&file[body..])
        .ok()
        .and_then(|xmp| xmp.rfind("</rdf:RDF>"));
    match end {
        Some(at) => {
            let rest = file.split_off(body + at);
            file.extend(part.as_bytes());
            file.extend(rest);
        }
        None if file.len() == body => {
            let packet = format!(
                "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{part}</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
            );
            file.extend(packet.as_bytes());
        }
        // Something else is there: it stays.
        None => {}
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(xmp: &str) -> Vec<u8> {
        let mut file = b"RIFX\0\0\0\x04Egg!".to_vec();
        file.extend(xmp.as_bytes());
        file
    }

    #[test]
    fn editing_state_survives_localization_but_not_a_replacement_effect() {
        let mut doc = Interchange::new(crate::format::Generator {
            name: "test".into(),
            version: "1".into(),
        });
        let mut spec = bae_model::PrimSpec::def(PrimType::EFFECT);
        let set = super::super::set;
        set(
            &mut spec,
            "match_name",
            Value::String("Test/Tracker".into()),
        );
        let mut effects = PrimTree {
            name: "effects".into(),
            spec: Default::default(),
            children: vec![PrimTree {
                name: "Tracker".into(),
                spec,
                children: Vec::new(),
            }],
        };
        let key = "tracker:solution";
        let solution = Value::Bytes(vec![3, 4, 5].into());
        set(&mut effects.children[0].spec, key, solution.clone());
        doc.prims.push(effects);
        let bytes = with_extensions(&doc, file("")).unwrap();
        let fx = &mut doc.prims[0].children[0];
        fx.name = "Localized".into();
        fx.spec.attrs.remove(key);
        let mut replaced = doc.clone();
        set(
            &mut replaced.prims[0].children[0].spec,
            "match_name",
            Value::String("Other".into()),
        );
        restore(&mut doc, &bytes);
        restore(&mut replaced, &bytes);
        assert_eq!(value(&doc.prims[0].children[0], key), Some(&solution));
        assert!(value(&replaced.prims[0].children[0], key).is_none());
    }

    #[test]
    fn only_an_editing_change_can_reuse_the_ae_body() {
        let original = [PrimTree {
            name: "Card".into(),
            spec: bae_model::PrimSpec::def(PrimType::LAYER),
            children: Vec::new(),
        }];
        let mut now = original.clone();
        let key = "vision:fill_expansion";
        super::super::set(&mut now[0].spec, key, Value::Int(7));
        assert!(same_body(&original, &now));
        assert!(same_body(&now, &original));
        let with_note = now.clone();
        super::super::set(&mut now[0].spec, "enabled", Value::Bool(false));
        assert!(!same_body(&original, &now));
        assert!(!same_body(&with_note, &now));
        assert!(!same_body(&now, &with_note));
        let mut invalid = original.clone();
        super::super::set(&mut invalid[0].spec, key, Value::Int(65));
        assert!(!same_body(&original, &invalid));
        assert!(!same_body(&with_note, &invalid));
        let mut renamed = with_note;
        renamed[0].name.push('2');
        assert!(!same_body(&original, &renamed));
    }

    #[test]
    fn only_typed_editing_state_follows_its_owner() {
        let path = PrimPath::new("/comps/Main/layers/Card/effects/Brush").unwrap();
        for (ty, key, v) in [
            (PrimType::LAYER, "roto:owner", Value::PrimRef(path)),
            (PrimType::LAYER, "vision:reference_frame", Value::Bool(true)),
            (
                PrimType::EFFECT,
                "tracker:measured:abc",
                Value::Bytes(vec![0, 1, 255].into()),
            ),
            (PrimType::COMP, "vr:role", Value::String("edit2d".into())),
            (PrimType::COMP, "vr:order", Value::Int(3)),
            (
                PrimType::EFFECT,
                "slider_range:0102",
                Value::Vec2([-3., 57.]),
            ),
            (PrimType::ASSET, "timecode:start_frame", Value::Int(1800)),
        ] {
            let mut item = PrimTree {
                name: "item".into(),
                spec: bae_model::PrimSpec::def(ty),
                children: Vec::new(),
            };
            super::super::set(&mut item.spec, bae_model::AE_ID, Value::Int(7));
            super::super::set(
                &mut item.spec,
                "file:original",
                Value::String("card.png".into()),
            );
            let mut doc = Interchange::new(crate::format::Generator {
                name: "test".into(),
                version: "1".into(),
            });
            doc.prims.push(PrimTree {
                name: "assets".into(),
                spec: Default::default(),
                children: vec![item],
            });
            let mut before = doc.clone();
            let item = &mut before.prims[0].children[0];
            super::super::set(&mut item.spec, key, v.clone());
            let bytes = with_extensions(&before, file("")).unwrap();
            let bare = with_extensions(&doc, bytes.clone()).unwrap();
            assert!(listed(&bare).is_none());
            restore(&mut doc, &bytes);
            let item = &mut doc.prims[0].children[0];
            assert_eq!(value(item, key), Some(&v));
            // No arbitrary model edits or cleanup permission for ordinary footage.
            let text = serde_json::to_string(&AttrSpec::with_value(Value::Bool(true))).unwrap();
            for name in ["enabled", "vision:fill_expansion", "vision:fill_footage"] {
                restore_edit(item, name, &text);
                assert!(value(item, name).is_none());
            }
        }
    }

    #[test]
    fn a_list_is_put_into_what_is_there_and_taken_out_again() {
        let ae = "<?xpacket begin=\"\u{feff}\"?><x:xmpmeta><rdf:RDF><rdf:Description rdf:about=\"\"><a>1</a></rdf:Description></rdf:RDF></x:xmpmeta>  <?xpacket end=\"w\"?>";
        let json =
            r#"[["l3/effects/0","Snow (obsolete)","Snow__obsolete_"],["c1","A & <B>","A____B_"]]"#;
        for before in [ae, ""] {
            let with = put(file(before), json);
            let list = listed(&with).unwrap();
            assert_eq!(serde_json::to_string(&list).unwrap(), json);
            // Another one takes its place.
            let again = put(without(with.clone()), json);
            assert_eq!(again, with);
        }
        assert_eq!(without(put(file(ae), json)), file(ae));
        // As AE writes what it read: among its own.
        let theirs = format!(
            "<rdf:RDF><rdf:Description {NAMESPACE}><b/>{OPEN}[]{CLOSE}</rdf:Description></rdf:RDF>"
        );
        assert_eq!(
            without(file(&theirs)),
            file(&theirs.replace(&format!("{OPEN}[]{CLOSE}"), ""))
        );
        // Something that is no metadata is left alone.
        assert_eq!(put(file("abc"), json), file("abc"));
        assert!(listed(&file("abc")).is_none());
        assert!(listed(b"RIFX").is_none());
    }

    #[test]
    fn a_prim_with_another_name_now_keeps_the_path_it_has_by_it() {
        let named = |path: &str, name: &str, id: i64| {
            let mut t = PrimTree {
                name: path.into(),
                spec: bae_model::PrimSpec::def(PrimType::LAYER),
                children: Vec::new(),
            };
            let mut set = |k: &str, v| {
                let v = bae_model::AttrSpec::with_value(v);
                t.spec.attrs.insert(k.into(), v);
            };
            set("name", Value::String(name.into()));
            set(bae_model::AE_ID, Value::Int(id));
            t
        };
        let mut comp = named("Main", "Main", 1);
        let mut below = named("B", "B", 3);
        let up = PrimPath::new("/comps/Main/layers/A").unwrap();
        let up = bae_model::AttrSpec::with_value(Value::PrimRef(up));
        below.spec.attrs.insert("parent".into(), up);
        comp.children.push(PrimTree {
            name: "layers".into(),
            spec: Default::default(),
            children: vec![named("A", "A", 2), below, named("C", "C", 4)],
        });
        let mut doc = Interchange::new(crate::format::Generator {
            name: "test".into(),
            version: "1".into(),
        });
        doc.prims.push(PrimTree {
            name: "comps".into(),
            spec: Default::default(),
            children: vec![comp],
        });
        // (`B` was the path of the first; the third had another name.)
        let json = r#"[["l2","A","B"],["l4","Old","Older"],["l9","A","Gone"],["l3","B","/no/"]]"#;
        restore(&mut doc, &put(file(""), json));
        let layers = &doc.prims[0].children[0].children[0].children;
        let names: Vec<_> = layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["B", "B_2", "C"]);
        let up = layers[1].spec.attrs["parent"].value.clone();
        let is = PrimPath::new("/comps/Main/layers/B").unwrap();
        assert_eq!(up, Some(Value::PrimRef(is)));
    }
}
