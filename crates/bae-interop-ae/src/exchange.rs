//! Whether layers After Effects gave are the ones that were copied there. It keeps copied layers to
//! itself and gives those that are selected; for Premiere it puts XML on the clipboard with a clip
//! for each copied layer that shows footage, a solid or a comp, called as what it shows. Texts,
//! shapes, cameras and lights are not in it.

use std::collections::{BTreeSet, HashMap};

use bae_model::{PrimPath, PrimTree, Value};

use crate::format::Interchange;

impl Interchange {
    /// Whether the layers can be those the copy `exchange` was made of.
    pub fn can_be_the_copy(&self, exchange: &str) -> bool {
        let (copied, there) = (self.shown(), clips(exchange));
        copied.sure.is_subset(&there) && there.is_subset(&copied.all)
    }

    fn shown(&self) -> Shown {
        let mut shown = Shown::default();
        let Some(copied) = &self.copied else {
            return shown;
        };
        let mut items: HashMap<PrimPath, &PrimTree> = HashMap::new();
        for folder in ["comps", "assets"] {
            for item in self.root(folder).iter().flat_map(|f| &f.children) {
                if let Ok(path) = PrimPath::root()
                    .child(folder)
                    .and_then(|f| f.child(&item.name))
                {
                    items.insert(path, item);
                }
            }
        }
        let layers = |comp: &PrimPath| {
            let comp = items.get(comp);
            let folder = comp.and_then(|c| c.children.iter().find(|c| c.name == "layers"));
            folder.map_or(&[][..], |folder| &folder.children)
        };
        let of_comp = layers(&copied.comp).iter();
        let of_comp = of_comp.filter(|l| copied.layers.iter().any(|path| path.name() == l.name));
        let mut todo: Vec<(&PrimTree, bool)> = of_comp.map(|l| (l, true)).collect();
        let mut seen = BTreeSet::new();
        while let Some((layer, copied)) = todo.pop() {
            let source = value(layer, "source").and_then(Value::as_prim_ref);
            let Some((source, item)) = source.and_then(|s| Some((s, *items.get(s)?))) else {
                continue;
            };
            let name = text(item, "name").unwrap_or(&item.name).trim();
            shown.all.insert(name.to_owned());
            // (AE 26.0 leaves out what plays backwards. Missing footage may be, too.)
            let backwards = matches!(value(layer, "stretch"), Some(Value::Float(s)) if *s < 0.0);
            let missing = value(item, "ae:footageMissing") == Some(&Value::Bool(true));
            if copied && !backwards && !missing {
                shown.sure.insert(name.to_owned());
            }
            if seen.insert(source) {
                todo.extend(layers(source).iter().map(|l| (l, false)));
            }
        }
        shown
    }
}

/// What the layers show, called as in the project.
#[derive(Default)]
struct Shown {
    /// The copied ones, that Premiere gets in any case.
    sure: BTreeSet<String>,
    /// All of them, with those in the comps among them.
    all: BTreeSet<String>,
}

fn value<'t>(tree: &'t PrimTree, attr: &str) -> Option<&'t Value> {
    tree.spec.attrs.get(attr)?.value.as_ref()
}

fn text<'t>(tree: &'t PrimTree, attr: &str) -> Option<&'t str> {
    value(tree, attr)?.as_str()
}

/// What the clips of `exchange` are called: `<SubClip ObjectID="66" …>…<Name>Solid</Name>…`,
/// those of the comps among them too.
fn clips(exchange: &str) -> BTreeSet<String> {
    let mut clips = BTreeSet::new();
    for clip in exchange.split("<SubClip ").skip(1) {
        let Some((tag, inside)) = clip.split_once('>') else {
            continue;
        };
        // (`<SubClip ObjectRef="66"/>` only refers to one.)
        let inside = inside.split("</SubClip>").next().unwrap_or_default();
        let name = inside
            .split_once("<Name>")
            .and_then(|(_, n)| n.split_once("</Name>"));
        if let Some((name, _)) = name.filter(|_| !tag.ends_with('/')) {
            clips.insert(plain(name).trim().to_owned());
        }
    }
    clips
}

/// `text` of an XML without its `&amp;`.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split('&');
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let known = part.split_once(';').and_then(|(name, rest)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let number = match number.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(number.ok()?)?
                }
            };
            Some((c, rest))
        });
        match known {
            Some((c, rest)) => {
                out.push(c);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The clips as AE 26 writes them, those of a comp's layers among them.
    fn exchange(names: &[&str]) -> String {
        let clip = |(i, name): (usize, &&str)| {
            format!(
                "<VideoClipTrackItem ObjectID=\"{i}\"><SubClip ObjectRef=\"{i}0\"/></VideoClipTrackItem>\n\
                 <SubClip ObjectID=\"{i}0\" Version=\"6\">\n<Clip ObjectRef=\"3\"/>\n<Name>{name}</Name>\n</SubClip>\n\
                 <AudioComponentParam ObjectID=\"9\"><Name>Volume</Name></AudioComponentParam>"
            )
        };
        let clips: Vec<String> = names.iter().enumerate().map(clip).collect();
        format!(
            "<PremiereData><Sequence><Name>CopyPasteSequence</Name></Sequence>{}</PremiereData>",
            clips.concat()
        )
    }

    /// A comp of a solid, a picture that plays backwards, a text and a comp with a picture;
    /// `copied` of these.
    fn gave(copied: &[&str]) -> Interchange {
        let attrs = |pairs: &[(&str, serde_json::Value)]| {
            let attrs = pairs.iter();
            let attrs = attrs.map(|(k, v)| ((*k).to_owned(), json!({"value": v})));
            attrs.collect::<serde_json::Map<_, _>>()
        };
        let string = |s: &str| json!({"type": "string", "value": s});
        let of = |s: &str| json!({"type": "prim_ref", "value": s});
        let layer = |name: &str, source: Option<&str>, forwards: bool| {
            let stretch = json!({"type": "float", "value": if forwards { 100 } else { -100 }});
            let mut pairs = vec![("name", string(name)), ("stretch", stretch)];
            pairs.extend(source.map(|s| ("source", of(s))));
            json!({"name": name, "attrs": attrs(&pairs)})
        };
        let item = |name: &str, called: &str, layers: Vec<serde_json::Value>| {
            let layers = json!([{"name": "layers", "children": layers}]);
            json!({"name": name, "attrs": attrs(&[("name", string(called))]), "children": layers})
        };
        let folder =
            |name: &str, items: Vec<serde_json::Value>| json!({"name": name, "children": items});
        let layers = vec![
            layer("red", Some("/assets/solid"), true),
            layer("backwards", Some("/assets/logo"), false),
            layer("words", None, true),
            layer("inner", Some("/comps/inner"), true),
        ];
        let paths: Vec<String> = copied
            .iter()
            .map(|l| format!("/comps/main/layers/{l}"))
            .collect();
        let doc = json!({
            "format": "bae-interchange", "format_version": "0.2.0", "profile": "ae",
            "generator": {"name": "test", "version": "0"},
            "time": {"unit": "flicks", "flicks_per_second": 705_600_000, "key_time_base": "comp"},
            "prims": [
                folder("assets", vec![item("solid", "Red & <Blue>", vec![]), item("logo", "logo.png", vec![])]),
                folder("comps", vec![
                    item("main", "Main", layers),
                    item("inner", "Inner", vec![layer("picture", Some("/assets/logo"), true)]),
                ]),
            ],
            "copied": {"comp": "/comps/main", "layers": paths, "time": 0},
        });
        Interchange::from_slice(doc.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn another_selection_is_noticed() {
        let red = exchange(&["Red &amp; &lt;Blue&gt;"]);
        assert!(gave(&["red"]).can_be_the_copy(&red));
        assert!(
            gave(&["red", "words"]).can_be_the_copy(&red),
            "a text is not in it"
        );
        assert!(
            gave(&["red", "backwards"]).can_be_the_copy(&red),
            "it may be left out"
        );
        for other in [&["words"][..], &["inner"], &["red", "inner"]] {
            assert!(!gave(other).can_be_the_copy(&red), "{other:?}");
        }
        let comp = exchange(&["Inner", "logo.png"]);
        assert!(gave(&["inner"]).can_be_the_copy(&comp));
        assert!(!gave(&["red"]).can_be_the_copy(&comp));
        // Texts, shapes, cameras and lights: only that there is nothing else.
        assert!(gave(&["words"]).can_be_the_copy(&exchange(&[])));
        assert!(!gave(&["red"]).can_be_the_copy(&exchange(&[])));
    }
}
