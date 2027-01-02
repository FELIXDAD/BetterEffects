//! Data-only pointer sprites. The UI and the publication checker consume
//! exactly the same filenames, PNG decoder and bounds.
use super::{BTreeMap, Section, Value};
use image::{DynamicImage, Limits, codecs::png::PngDecoder};

pub const ACTOR_BYTES: usize = 2 * 1024 * 1024;
const ACTIONS: &str = "idle move grab drag trim key add delete type think done";

#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub who: String,
    pub size: u8,
    /// Position on the displayed square, from the top left, before mirroring.
    pub anchor: [u8; 2],
    pub flip: bool,
    pub color: Option<[u8; 3]>,
    pub portrait: Option<Sequence>,
    pub actions: BTreeMap<String, Sequence>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    pub frames: Vec<String>,
    pub fps: u8,
    /// Indices in the shared atlas, resolved once when reading the manifest.
    pub slots: Vec<u16>,
}

fn normalized(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn selector(value: &Value) -> Option<String> {
    let who = super::name(value)?;
    if who == "person:*" || who == "agent:*" {
        return Some(who);
    }
    let id = normalized(who.strip_prefix("agent:")?);
    (!id.is_empty() && !id.contains('*')).then(|| format!("agent:{id}"))
}

/// Resolve the connection name once per pointer or skin change. Exact
/// selectors override the short aliases, regardless of declaration order.
pub fn actor_for(actors: &[Actor], agent: bool, name: &str) -> Option<usize> {
    let find = |who: &str| actors.iter().position(|a| a.who == who);
    if !agent {
        return find("person:*");
    }
    let name = normalized(name.trim_start_matches("agent:"));
    let alias = match name.as_str() {
        "codex" | "chatgpt" | "chat-gpt" => "agent:gpt",
        "claudecode" | "claude-code" => "agent:claude",
        "deep-seek" => "agent:deepseek",
        _ => "agent:*",
    };
    find(&format!("agent:{name}"))
        .or_else(|| find(alias))
        .or_else(|| find("agent:*"))
}

fn sequence(value: Value) -> Result<Sequence, String> {
    let Value::Table(values) = value else {
        return Err("expected a frame table".into());
    };
    let mut s = Section {
        name: "actor",
        values,
    };
    let count = s.get("frames", Value::as_integer)?.unwrap_or(1);
    let fps = s.get("fps", Value::as_integer)?.unwrap_or(12);
    if !(1..=60).contains(&count) || !(1..=60).contains(&fps) {
        return Err("frames and fps must be in 1..60".into());
    }
    let file = s.get("file", super::name)?.ok_or("missing file")?;
    s.done()?;
    let stem = file
        .strip_prefix("actors/")
        .and_then(|f| f.strip_suffix(".png"))
        .unwrap_or("");
    let numbered = stem.matches("{n}").count();
    let plain = stem.replace("{n}", "0");
    if plain.is_empty()
        || numbered > 1
        || (numbered == 0 && count > 1)
        || !plain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(format!("invalid frame path {file}"));
    }
    Ok(Sequence {
        frames: (0..count)
            .map(|i| file.replace("{n}", &i.to_string()))
            .collect(),
        fps: fps as u8,
        slots: Vec::new(),
    })
}

pub(super) fn parse(value: Option<Value>) -> Result<Vec<Actor>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Value::Array(values) = value else {
        return Err("expected [[actor]]".into());
    };
    if values.len() > 8 || values.is_empty() {
        return Err("expected 1..8 actors".into());
    }
    let mut actors = Vec::<Actor>::new();
    let mut slots = BTreeMap::new();
    for value in values {
        let Value::Table(values) = value else {
            return Err("expected [[actor]]".into());
        };
        let mut s = Section {
            name: "actor",
            values,
        };
        let who = s.get("who", selector)?.ok_or("missing actor.who")?;
        if actors.iter().any(|a| a.who == who) {
            return Err(format!("duplicate actor {who}"));
        }
        let size = s.get("size", Value::as_integer)?.unwrap_or(32);
        if !(16..=64).contains(&size) {
            return Err(format!("{who}: size must be in 16..64"));
        }
        let size = size as u8;
        let anchor = s
            .get("anchor", |v| {
                let [x, y] = v.as_array()?.as_slice() else {
                    return None;
                };
                let coord = |p: &Value| u8::try_from(p.as_integer()?).ok().filter(|a| *a <= size);
                Some([coord(x)?, coord(y)?])
            })?
            .unwrap_or([size / 2, size]);
        let flip = s.get("flip", Value::as_bool)?.unwrap_or(false);
        let color = s.get("color", |v| super::color(v.as_str()?))?;
        let portrait = s
            .get("portrait", super::name)?
            .map(|path| {
                let mut file = super::Table::new();
                file.insert("file".into(), Value::String(path));
                sequence(Value::Table(file))
            })
            .transpose()?;
        let mut actions = BTreeMap::new();
        for (key, value) in s.values {
            if !ACTIONS.split_ascii_whitespace().any(|k| k == key) {
                return Err(format!("unknown action {who}.{key}"));
            }
            let clip = sequence(value).map_err(|e| format!("{who}.{key}: {e}"))?;
            actions.insert(key, clip);
        }
        if !actions.contains_key("idle") {
            return Err(format!("missing {who}.idle"));
        }
        for clip in actions.values_mut() {
            for name in &clip.frames {
                let next = slots.len() as u16;
                clip.slots.push(*slots.entry(name.clone()).or_insert(next));
            }
        }
        actors.push(Actor {
            who,
            size,
            anchor,
            flip,
            color,
            portrait,
            actions,
        });
    }
    Ok(actors)
}

pub(super) fn paths(actors: &[Actor]) -> impl Iterator<Item = &String> {
    actors
        .iter()
        .flat_map(|actor| actor.actions.values())
        .chain(actors.iter().filter_map(|a| a.portrait.as_ref()))
        .flat_map(|clip| &clip.frames)
}

#[derive(Debug)]
pub struct ActorAtlas {
    pub width: usize,
    pub height: usize,
    pub tile: usize,
    pub rgba: Vec<u8>,
    pub sizes: Vec<u16>,
}

/// Read each file once. Decode one frame at a time, keeping only the small
/// display-sized tiles. A large source image never requires a large texture.
pub fn decode_actors(
    actors: &[Actor],
    mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<Option<ActorAtlas>, String> {
    decode_actors_at(actors, 100, &mut read)
}

/// Rebuild from source at two pixels per display point, subject to the same
/// source and GPU limits as the initial decode.
pub fn decode_actors_at(
    actors: &[Actor],
    percent: u16,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<Option<ActorAtlas>, String> {
    let pixels = |a: &Actor| (u16::from(a.size) * 2 * percent.clamp(50, 200) + 50) / 100;
    let Some(max) = actors.iter().map(pixels).max() else {
        return Ok(None);
    };
    let mut unique = super::BTreeSet::new();
    let files: Vec<_> = paths(actors).filter(|path| unique.insert(*path)).collect();
    let mut sizes = Vec::new();
    for actor in actors {
        for slot in actor
            .actions
            .values()
            .flat_map(|clip| &clip.slots)
            .copied()
            .map(usize::from)
        {
            if slot >= sizes.len() {
                sizes.resize(slot + 1, 0u16);
            }
            sizes[slot] = sizes[slot].max(pixels(actor));
        }
    }
    if sizes.is_empty() || files.len() > 8 * (11 * 60 + 1) {
        return Err("invalid actor frame count".into());
    }
    let columns = (sizes.len() as f32).sqrt().ceil() as usize;
    let tile = usize::from(max).min(4096 / columns);
    for size in &mut sizes {
        *size = (*size).min(tile as u16);
    }
    let width = columns * tile;
    let height = sizes.len().div_ceil(columns) * tile;
    let mut rgba = vec![0; width * height * 4];
    let mut left = ACTOR_BYTES;
    for (index, path) in files.into_iter().enumerate() {
        let bytes = read(path).map_err(|e| format!("{path}: {e}"))?;
        left = left
            .checked_sub(bytes.len())
            .ok_or_else(|| format!("{path}: actors exceed 2 MiB"))?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(16 * 1024 * 1024);
        let error = |e: image::ImageError| format!("{path}: {e}");
        let png = PngDecoder::with_limits(std::io::Cursor::new(bytes), limits).map_err(error)?;
        if png.is_apng().map_err(error)? {
            return Err(format!("{path}: animated PNG"));
        }
        let frame = DynamicImage::from_decoder(png).map_err(error)?.into_rgba8();
        // Validate portrait PNGs here too. The large texture only exists on hover.
        let Some(&size) = sizes.get(index) else {
            continue;
        };
        let side = usize::from(size);
        let (w, h) = (frame.width() as usize, frame.height() as usize);
        let largest = w.max(h);
        let (tw, th) = ((side * w / largest).max(1), (side * h / largest).max(1));
        let x0 = index % columns * tile + (tile - tw) / 2;
        let y0 = index / columns * tile + (tile - th) / 2;
        let frame = image::imageops::thumbnail(&frame, tw as u32, th as u32);
        for (y, row) in frame.as_raw().chunks_exact(tw * 4).enumerate() {
            let dst = ((y0 + y) * width + x0) * 4;
            rgba[dst..dst + row.len()].copy_from_slice(row);
        }
    }
    Ok(Some(ActorAtlas {
        width,
        height,
        tile,
        rgba,
        sizes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::resolve_toml;

    fn package(who: &str) -> String {
        format!("[[actor]]\nwho='{who}'\nidle={{file='actors/rest.png'}}\n")
    }

    #[test]
    fn response_clamps_and_named_actors_override_aliases_and_wildcards() {
        let config = "skin_version=2\n[motion]\nmovement=-1\nappear=99\nbounce=9\ntint=-0.5\nlean=12\npose_fade=-0.5\n";
        let names = [
            "person:*",
            "agent:*",
            "agent:gpt",
            "agent:Claude",
            "agent:My Tool",
            "agent:codex",
        ];
        let skin = resolve_toml(&format!("{config}{}", names.map(package).concat())).unwrap();
        assert!(skin.motion_only);
        let s = skin.extension.style.motion;
        assert_eq!(
            (s.movement, s.appear, s.disappear, s.bounce, s.tint),
            (0.08, 0.35, 0.08, 0.25, 0.)
        );
        assert_eq!((s.lean, s.pose_fade), (10., 0.));
        let actors = &skin.extension.actors;
        assert_eq!(actor_for(actors, false, "ChatGPT"), Some(0));
        for (name, index) in [
            ("agent:Unknown", 1),
            ("CHAT GPT", 2),
            ("claude code", 3),
            ("claude-code", 3),
            ("myTOOL", 4),
            ("codex", 5),
        ] {
            assert_eq!(actor_for(actors, true, name), Some(index));
        }
        assert_eq!(actor_for(&actors[..5], true, "Codex"), Some(2));
        assert_eq!(actor_for(&[], true, "Claude"), None);
        assert!(resolve_toml(&format!("{config}movement=nan")).is_err());
        assert!(
            !resolve_toml("skin_version=2\n[colors]\ntext='#121212'\n[motion]\nbounce=0.1")
                .unwrap()
                .issues
                .is_empty()
        );
    }

    #[test]
    fn actor_rejects_bad_names_frames_origins_and_bounds() {
        let base = format!("skin_version=2\n{}", package("agent:sample"));
        for invalid in [
            "color='amber'",
            "portrait='../test.png'",
            "size=15",
            "size=65",
            "anchor=[-1,4]",
            "anchor=[0,33]",
            "anchor=[1]",
            "whoops={file='actors/a.png'}",
            "move={file='actors/../a.png'}",
            "type={file='actors/x.png',frames=3}",
            "type={file='actors/x.png',fps=0}",
            "move={file='actors/x-{n}.png',frames=61}",
            "move={file='actors/x.png',script='x'}",
        ] {
            assert!(
                resolve_toml(&format!("{base}{invalid}")).is_err(),
                "{invalid}"
            );
        }
        assert!(resolve_toml(&(base + &package("agent:Sam Ple"))).is_err());
        assert!(resolve_toml("skin_version=2\n[[actor]]\nwho='agent:*'").is_err());
        let many = (0..9)
            .map(|i| package(&format!("agent:{i}")))
            .collect::<String>();
        assert!(resolve_toml(&format!("skin_version=2\n{many}")).is_err());
        assert!(resolve_toml("skin_version=2\n[motion]\nbounce=nan").is_err());
    }

    #[test]
    fn actor_atlas_deduplicates_before_loading_and_bounds_every_image() {
        use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
        let source = format!(
            "skin_version=2\n{}move={{file='actors/a-{{n}}.png',frames=2}}\n{}",
            package("agent:*"),
            package("person:*")
        );
        let resolved = resolve_toml(&source).unwrap();
        let actors = &resolved.extension.actors;
        assert_eq!(resolved.assets.len(), 3);
        assert_eq!(actors[1].actions["idle"].slots, vec![0]);
        let png = |w: u32, red: u8| {
            let mut output = Vec::new();
            PngEncoder::new(&mut output)
                .write_image(
                    &[red, 0, 0, 255].repeat(w as usize),
                    w,
                    1,
                    ExtendedColorType::Rgba8,
                )
                .unwrap();
            output
        };
        let mut stripes = Vec::new();
        PngEncoder::new(&mut stripes)
            .write_image(
                &[0, 0, 0, 255, 255, 0, 0, 255].repeat(64 * 128),
                128,
                128,
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        let reduced = decode_actors(actors, |_| Ok(stripes.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(reduced.tile, 64);
        assert!((127..=128).contains(&reduced.rgba[0]));
        let enlarged = decode_actors_at(actors, 200, &mut |_| Ok(stripes.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(enlarged.tile, 128);
        assert_eq!((enlarged.rgba[0], enlarged.rgba[4]), (0, 255));
        let mut largest = resolved.extension.actors.clone();
        largest[0].size = 64;
        let atlas = decode_actors_at(&largest, 200, &mut |_| Ok(stripes.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(atlas.sizes[0], 256);
        let mut reads = 0;
        let atlas = decode_actors(actors, |_| {
            reads += 1;
            Ok(png(1, reads))
        })
        .unwrap()
        .unwrap();
        assert_eq!(reads, 3);
        assert_eq!((atlas.width, atlas.height, atlas.tile), (128, 128, 64));
        assert_eq!(
            (atlas.rgba[0], atlas.rgba[256], atlas.rgba[128 * 64 * 4]),
            (1, 2, 3)
        );
        assert!(decode_actors(actors, |_| Ok(png(1025, 0))).is_err());
        assert!(
            decode_actors(actors, |_| Ok(Vec::new()))
                .unwrap_err()
                .contains("actors/rest.png")
        );
        assert!(
            decode_actors(actors, |_| Ok(vec![0; ACTOR_BYTES + 1]))
                .unwrap_err()
                .contains("2 MiB")
        );
    }
}
