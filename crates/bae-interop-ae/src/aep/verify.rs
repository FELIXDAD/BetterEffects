//! Whether everything that was to be saved is in a file BAE wrote: read again
//! before it replaces anything.

use bae_model::ColdSort as _;
use std::collections::{BTreeMap, HashSet};

use bae_model::PrimTree;
use bae_model::effect::ae_name;

use super::{Chunk, Fields, format_error, parse_chunks, update};
use crate::{Error, Interchange};

/// `file` as it is, or an error when AE would not open it though BAE would:
/// two of its items, layers and comps' views have the same id (AE stops with
/// an internal error), one that is not a folder is without the records of its
/// views ("file data missing"), or a layer has to do with one that is not in
/// its comp ("cannot find layer ID"). No file of AE's own has any of these.
pub(super) fn sound(file: Vec<u8>) -> Result<Vec<u8>, Error> {
    match unsound(&file)? {
        Some(why) => Err(format_error(why)),
        None => Ok(file),
    }
}

/// What [`sound`] finds wrong with `file`.
pub(super) fn unsound(file: &[u8]) -> Result<Option<String>, Error> {
    /// The layers a layer has to do with: its parent, its matte, a light's
    /// picture (`ldta`) and
    /// those of its effects' parameters (`tdpi`).
    fn named(chunks: &[Chunk<'_>], out: &mut Vec<u32>) {
        for c in chunks {
            if c.is(b"ldta") {
                out.extend([132, 160].iter().filter_map(|at| Fields(c.data).u32(*at)));
                // An environment light's picture.
                let light = Fields(c.data).u8(131) == Some(1);
                out.extend(Fields(c.data).u32(40).filter(|_| light));
            } else if c.is(b"tdpi") {
                out.extend(Fields(c.data).u32(0));
            }
            named(&c.children, out);
        }
    }
    fn stranger(comp: &Chunk<'_>) -> Option<u32> {
        let layers = || comp.children.iter().filter(|c| c.is_list(b"Layr"));
        let id = |l: &Chunk<'_>| Fields(l.child(b"ldta")?.data).u32(0);
        let ids: HashSet<u32> = layers().filter_map(id).collect();
        let mut all = Vec::new();
        layers().for_each(|l| named(&l.children, &mut all));
        // 0 is none, as the numbers above all ids.
        let is_id = |n: &u32| (1..i32::MAX as u32).contains(n);
        all.into_iter()
            .filter(is_id)
            .find(|named| !ids.contains(named))
    }
    fn walk(chunks: &[Chunk<'_>], ids: &mut HashSet<u32>) -> Option<String> {
        // What the next view records are of.
        let mut without = None;
        for c in chunks {
            let id = match c.list.as_ref() {
                Some(b"Item") => c.child(b"idta").and_then(|d| Fields(d.data).u32(16)),
                Some(b"Layr" | b"DLay" | b"SLay" | b"CLay" | b"SecL") => {
                    c.child(b"ldta").and_then(|d| Fields(d.data).u32(0))
                }
                Some(b"Fold" | b"Sfdr") => {
                    if let Some(why) = walk(&c.children, ids) {
                        return Some(why);
                    }
                    continue;
                }
                _ => {
                    if c.is(b"fvdv") {
                        without = None;
                    }
                    continue;
                }
            };
            let id = id.unwrap_or(0);
            if !ids.insert(id) {
                return Some(format!("two things have the id {id}"));
            }
            // Folders have none.
            let viewed = c.list_child(b"Sfdr").is_none();
            if let Some(id) = std::mem::replace(&mut without, viewed.then_some(id)) {
                return Some(format!("{id} has no records of its views"));
            }
            if c.is_list(b"Item") {
                if let Some(layer) = stranger(c) {
                    return Some(format!("there is no layer {layer} in comp {id}"));
                }
                if let Some(why) = walk(&c.children, ids) {
                    return Some(why);
                }
            }
        }
        without.map(|id| format!("{id} has no records of its views"))
    }
    let chunks = parse_chunks(update::body(file)?, 0)?;
    Ok(walk(&chunks, &mut HashSet::new()))
}

/// How much there is of what a project is made of, comp by comp and layer by
/// layer.
struct Layer {
    effects: Vec<String>,
    masks: usize,
    shapes: usize,
    animators: usize,
    keyframes: usize,
}

fn list<'a>(t: &'a PrimTree, name: &str) -> &'a [PrimTree] {
    let list = t.children.iter().find(|c| c.name == name);
    list.map_or(&[], |c| &c.children)
}

fn text<'a>(t: &'a PrimTree, attr: &str) -> Option<&'a str> {
    t.spec.attrs.get(attr)?.value.as_ref()?.as_str()
}

fn count(t: &PrimTree, ty: impl Fn(&PrimTree) -> usize + Copy) -> usize {
    ty(t) + t.children.iter().map(|c| count(c, ty)).sum::<usize>()
}

fn layer(t: &PrimTree) -> Layer {
    let effects = list(t, "effects");
    // Those a layer has in 2D and in 3D, its position together or not.
    let transform = |(name, _): &(&bae_model::AttrName, _)| {
        let name = name.strip_prefix("ae:ADBE_Transform_Group:ADBE_");
        name.is_some_and(|n| matches!(n, "Scale" | "Rotate_Z" | "Opacity"))
    };
    let attrs = t.spec.attrs.iter().filter(transform);
    // And of the effects' parameters, but the ones that show what is in the
    // effect's own data.
    let parameters = |e: &PrimTree| -> usize {
        let mn = text(e, "match_name").unwrap_or_default();
        // Paint and Puppet have theirs in strokes and pins.
        if mn == super::paint::EFFECT || mn == super::puppet::EFFECT {
            return 0;
        }
        // Several of Lumetri's are one property in AE.
        let mut together = BTreeMap::new();
        let mut alone = 0;
        for (name, a) in &e.spec.attrs {
            let id = bae_model::effect::param_id(name);
            let Some(id) = id.filter(|id| !super::shown::is_shown(mn, *id)) else {
                continue;
            };
            let data = super::lumetri::in_data(id).filter(|_| mn == super::lumetri::EFFECT);
            match data {
                Some(data) => {
                    let most: &mut usize = together.entry(data).or_default();
                    *most = (*most).max(a.keyframes.len());
                }
                None => alone += a.keyframes.len(),
            }
        }
        alone + together.into_values().sum::<usize>()
    };
    Layer {
        effects: effects
            .iter()
            .map(|e| ae_name(text(e, "match_name").unwrap_or_default()).to_owned())
            .collect(),
        masks: list(t, "masks").len(),
        shapes: list(t, "contents")
            .iter()
            .map(|c| count(c, |t| usize::from(t.spec.attrs.contains_key("match_name"))))
            .sum(),
        animators: list(t, "animators").len(),
        keyframes: attrs.map(|(_, a)| a.keyframes.len()).sum::<usize>()
            + effects.iter().map(parameters).sum::<usize>(),
    }
}

fn display(t: &PrimTree) -> &str {
    text(t, "name").unwrap_or(&t.name)
}

fn file_id(t: &PrimTree) -> Option<u32> {
    super::write::id_in(t, "ae:id").or_else(|| super::write::id_in(t, bae_model::AE_ID))
}

// Only on failure. Shape items lack ids, so compare paths with multiplicity:
// several paths in the same group may have the same display name.
fn missing_names(a: &PrimTree, b: &PrimTree, shapes: bool) -> Vec<String> {
    fn collect(t: &PrimTree, parent: &str, out: &mut Vec<String>) {
        for child in &t.children {
            if child.spec.attrs.contains_key("match_name") {
                let name = format!("{parent}{}", display(child));
                collect(child, &format!("{name} › "), out);
                out.push(name);
            } else {
                collect(child, parent, out);
            }
        }
    }
    let names = |t: &PrimTree| {
        let mut out = Vec::new();
        if shapes {
            if let Some(root) = t.children.iter().find(|c| c.name == "contents") {
                collect(root, "", &mut out);
            }
        } else {
            out.extend(list(t, "layers").iter().map(|l| display(l).to_owned()));
        }
        out
    };
    let mut have = BTreeMap::<String, usize>::new();
    for name in names(b) {
        *have.entry(name).or_default() += 1;
    }
    names(a)
        .into_iter()
        .filter(|n| {
            if let Some(count) = have.get_mut(n)
                && *count > 0
            {
                *count -= 1;
                return false;
            }
            true
        })
        .collect()
}
/// What a file lacks, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The comp, or the comp and the layer (`Comp › Layer`); empty for the
    /// whole project.
    pub place: String,
    /// `comps`, `layers`, `effects`, `masks`, `shapes`, `animators`,
    /// `keyframes`, or `file` when it cannot be read.
    pub what: &'static str,
    /// How many there are, and how many there should be.
    pub count: (usize, usize),
    /// Layers or shape items absent when the file is opened again.
    pub names: Vec<String>,
}

/// What of `doc` is not in `written`, an `.aep` of it ([`ReadBack::missing`]).
pub fn missing(doc: &Interchange, written: &[u8], keyframes: bool) -> Option<Missing> {
    match ReadBack::of(written) {
        Ok(back) => back.missing(doc, keyframes),
        Err(missing) => Some(missing),
    }
}

/// A file as it is when it is opened again.
pub struct ReadBack(Interchange);

impl ReadBack {
    pub fn of(written: &[u8]) -> Result<ReadBack, Missing> {
        super::read_as_named(written, "written.aep", false)
            .map(ReadBack)
            .map_err(|_| Missing {
                place: String::new(),
                what: "file",
                count: (0, 1),
                names: Vec::new(),
            })
    }

    /// What of `doc` is not there: the first comp or layer that lacks something.
    /// `None`: all is. `keyframes`: count them too.
    pub fn missing(&self, doc: &Interchange, keyframes: bool) -> Option<Missing> {
        compared(doc, &self.0, keyframes)
    }

    /// `file`, which this was read from, so that `doc`, which it is of, has the
    /// same paths when it is opened again ([`super::path_names`]).
    pub fn with_path_names(&self, doc: &Interchange, file: Vec<u8>) -> Vec<u8> {
        super::path_names::keep(doc, &self.0, file)
    }
}

fn compared(doc: &Interchange, back: &Interchange, keyframes: bool) -> Option<Missing> {
    let lacks = |place: String, what, count| {
        Some(Missing {
            place,
            what,
            count,
            names: Vec::new(),
        })
    };
    fn comps(doc: &Interchange) -> Vec<&PrimTree> {
        doc.prims
            .iter()
            .filter(|t| t.name == "comps")
            .flat_map(|t| &t.children)
            .collect()
    }
    let (mut ours, mut theirs) = (comps(doc), comps(back));
    if ours.len() != theirs.len() {
        return lacks(String::new(), "comps", (theirs.len(), ours.len()));
    }
    // A changed item must not switch two same-named comps around. Only raw
    // interchange documents can lack the file ids assigned by with_ids.
    let numbered = ours.iter().chain(&theirs).all(|c| file_id(c).is_some());
    for side in [&mut ours, &mut theirs] {
        if numbered {
            side.cold_sort_by_key(|c| file_id(c));
        } else {
            side.cold_sort_by(|a, b| display(a).cmp(display(b)).then_with(|| a.name.cmp(&b.name)));
        }
    }
    for (a, b) in ours.into_iter().zip(theirs) {
        let (expected, saved) = (list(a, "layers"), list(b, "layers"));
        if expected.len() != saved.len() {
            return Some(Missing {
                place: display(a).into(),
                what: "layers",
                count: (saved.len(), expected.len()),
                names: missing_names(a, b, false),
            });
        }
        for (src, dst) in expected.iter().zip(saved) {
            let (a_layer, b_layer) = (layer(src), layer(dst));
            let of = |l: &Layer| {
                [
                    ("effects", l.effects.len()),
                    ("masks", l.masks),
                    ("shapes", l.shapes),
                    ("animators", l.animators),
                    ("keyframes", if keyframes { l.keyframes } else { 0 }),
                ]
            };
            let place = || format!("{} › {}", display(a), display(src));
            for ((what, is), (_, should)) in of(&b_layer).into_iter().zip(of(&a_layer)) {
                if is != should {
                    if what == "shapes" && is < should {
                        return Some(Missing {
                            place: place(),
                            what,
                            count: (is, should),
                            names: missing_names(src, dst, true),
                        });
                    }
                    return lacks(place(), what, (is, should));
                }
            }
            // As many, but other ones.
            if a_layer.effects != b_layer.effects {
                return lacks(place(), "effects", (0, a_layer.effects.len()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_named_comps_are_checked_by_id_even_when_shapes_are_missing() {
        use serde_json::json;
        let comp = |id, layers: Vec<serde_json::Value>| {
            json!({"name":format!("Scene{id}"),"attrs":{
            "name":{"value":{"type":"string","value":"Scene"}},
            "ae:id":{"value":{"type":"int","value":id}}
        },"children":[{"name":"layers","children":layers}]})
        };
        let layer = |n: usize| {
            let items: Vec<_> = (0..n).map(|i|json!({"name":format!("Dot{i}"),
                "attrs":{"match_name":{"value":{"type":"string","value":"ADBE Vector Shape - Ellipse"}}}})).collect();
            json!({"name":"Ink","children":[{"name":"contents","children":items}]})
        };
        let doc = |cs: Vec<serde_json::Value>| {
            let mut d = Interchange::new(Default::default());
            d.prims
                .push(serde_json::from_value(json!({"name":"comps","children":cs})).unwrap());
            d
        };
        let other = comp(2, vec![layer(1), json!({"name":"Top"})]);
        let ours = doc(vec![comp(1, vec![layer(2)]), other.clone()]);
        let back = doc(vec![other, comp(1, vec![layer(0)])]);
        let missing = compared(&ours, &back, false).unwrap();
        assert_eq!(missing.place, "Scene › Ink");
        assert_eq!(missing.names, ["Dot0", "Dot1"]);
        let fewer = doc(vec![comp(2, vec![layer(1)]), comp(1, vec![layer(2)])]);
        assert_eq!(compared(&ours, &fewer, false).unwrap().names, ["Top"]);
    }

    /// Every project AE made for the tests is sound: what is said of one that
    /// is not holds for BAE's.
    #[test]
    fn what_ae_writes_is_sound() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aep");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if !path.to_string_lossy().ends_with(".aep.gz") {
                continue;
            }
            let mut bytes = Vec::new();
            let file = std::fs::File::open(&path).unwrap();
            let mut gz = flate2::read::GzDecoder::new(file);
            std::io::Read::read_to_end(&mut gz, &mut bytes).unwrap();
            assert_eq!(unsound(&bytes).unwrap(), None, "{path:?}");
            count += 1;
        }
        assert!(count > 60);
    }
}
