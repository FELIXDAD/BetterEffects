//! The LUTs and Looks that come with After Effects, by the names Lumetri's menus have for
//! them, read from the After Effects on this computer. A project has the name alone: what
//! these files hold is Adobe's, and goes nowhere from here.
//!
//! Drawn as After Effects 26.2.1 does (docs/reference/ae/lumetri-luts.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use crate::lut::Interpolation;
use crate::lutfile::{self, Itx};
use crate::math::Affine;
use crate::transform::{ColorOp, ColorTransform};

/// What there is of one on this computer.
#[derive(Clone, Debug)]
pub enum AeLut {
    Here(Arc<Here>),
    /// There is no After Effects.
    NoAe,
    /// None of them has it.
    NotThere,
    /// What the file holds is encrypted.
    Locked,
    /// Of a kind BAE does not read, or with something in it that it does not know.
    Unread,
}

/// One that was read.
pub struct Here {
    pub path: PathBuf,
    pub transform: ColorTransform,
}

impl std::fmt::Debug for Here {
    /// (What it holds is not for a log.)
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.path.display())
    }
}

/// The `Lumetri` folders of the After Effects on this computer, the best first; the version
/// a project says it is of (26) is asked with.
type Find = dyn Fn(Option<u32>) -> Vec<PathBuf> + Send + Sync;

static FIND: OnceLock<(Box<Find>, fn())> = OnceLock::new();

/// Where to look, once somebody wants one, and what to do when one that was asked for in the
/// background is there. (The first who says so counts.)
pub fn look_in(find: impl Fn(Option<u32>) -> Vec<PathBuf> + Send + Sync + 'static, there: fn()) {
    let _ = FIND.set((Box::new(find), there));
}

type Asked = Arc<OnceLock<AeLut>>;
/// Each by its name and the version it is for.
type AllAsked = HashMap<(String, Option<u32>), Asked>;

/// What was asked for: looked for once.
static ASKED: LazyLock<Mutex<AllAsked>> = LazyLock::new(Default::default);

/// The place of `name`, and whether it is new.
fn asked(name: &str, version: Option<u32>) -> (Asked, bool) {
    let mut all = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (name.to_owned(), version);
    let new = !all.contains_key(&key);
    (all.entry(key).or_default().clone(), new)
}

/// The LUT or Look `name` for a project of After Effects `version` (26); waits for it.
pub fn get(name: &str, version: Option<u32>) -> AeLut {
    let (asked, _) = asked(name, version);
    asked.get_or_init(|| read(name, version)).clone()
}

/// [`get`] that waits for nothing: `None` while it is looked for, in the background.
pub fn ask(name: &str, version: Option<u32>) -> Option<AeLut> {
    let (asked, new) = asked(name, version);
    if new {
        let (asked, name) = (asked.clone(), name.to_owned());
        let look = move || {
            asked.get_or_init(|| read(&name, version));
            if let Some((_, there)) = FIND.get() {
                there();
            }
        };
        // (Without a thread for it whoever draws looks for it.)
        let _ = std::thread::Builder::new()
            .name("bae-ae-luts".into())
            .spawn(look);
    }
    asked.get().cloned()
}

fn read(name: &str, version: Option<u32>) -> AeLut {
    let folders = FIND.get().map(|(find, _)| find(version));
    let folders = folders.unwrap_or_default();
    let mut found = match folders.is_empty() {
        true => AeLut::NoAe,
        false => AeLut::NotThere,
    };
    for folder in folders {
        match in_folder(&folder.join("LUTs"), name, &KINDS) {
            AeLut::NotThere => {}
            here @ AeLut::Here(_) => return here,
            other => found = other,
        }
    }
    found
}

/// Where After Effects has them, all of which it looks in for a name (26.2.1).
const PLACES: [&str; 3] = ["Technical", "Creative", "Legacy"];
/// The kinds of file there are; the last two BAE does not read.
const KINDS: [&str; 5] = ["cube", "look", "itx", "ilut", "lut"];
/// Those of them that are one LUT.
const LUTS: [&str; 4] = ["cube", "itx", "ilut", "lut"];

fn in_folder(luts: &Path, name: &str, kinds: &[&str]) -> AeLut {
    // (A name, not a path.)
    if name.is_empty() || name.contains(['/', '\\']) {
        return AeLut::NotThere;
    }
    let files = PLACES.iter().flat_map(|place| {
        let place = luts.join(place);
        let file = move |kind: &&str| place.join(format!("{name}.{kind}"));
        kinds.iter().map(move |kind| (file(kind), *kind))
    });
    let mut files = files.filter(|(path, _)| path.is_file());
    let Some((path, kind)) = files.next() else {
        return AeLut::NotThere;
    };
    let Ok(data) = std::fs::read(&path) else {
        return AeLut::Unread;
    };
    let text = || String::from_utf8_lossy(&data);
    let transform = match kind {
        "cube" => lutfile::parse_cube(name, &text(), Interpolation::Linear).ok(),
        // (A LUT of a `.look` is not one itself: it could be of its own name.)
        "look" => match look(&text(), &|name| in_folder(luts, name, &LUTS)) {
            Ok(transform) => Some(transform),
            Err(why) => return why,
        },
        "itx" => match lutfile::parse_itx(name, &data) {
            Ok(Itx::Lut(lut)) => Some(ColorTransform::from_ops([ColorOp::Lut3d(Arc::new(lut))])),
            Ok(Itx::Encrypted) => return AeLut::Locked,
            Err(_) => None,
        },
        _ => None,
    };
    transform.map_or(AeLut::Unread, |transform| {
        AeLut::Here(Arc::new(Here { path, transform }))
    })
}

/// A `.look`: steps one after the other, of which BAE knows a LUT (another file, `other`
/// has it) and "Primary" that changes nothing but the saturation. (The small table at its
/// end is only a preview: After Effects goes by the steps.)
fn look(text: &str, other: &dyn Fn(&str) -> AeLut) -> Result<ColorTransform, AeLut> {
    let mut out = ColorTransform::identity();
    for step in text.split("<shader>").skip(1) {
        let step = step.split("</shader>").next().unwrap_or_default();
        // `<name>"value"</name>`, one after the other.
        let values = step.split('<').filter_map(|tag| {
            let (name, value) = tag.split_once('>')?;
            Some((name, value.trim().strip_prefix('"')?.split('"').next()?))
        });
        let values: Vec<(&str, &str)> = values.collect();
        let value = |name: &str| values.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
        if value("visible") == Some("0") {
            continue;
        }
        let whole = value("opacity").is_none_or(|o| o == "1");
        if !whole
            || [value("mask"), value("vectormask")]
                .iter()
                .flatten()
                .any(|m| *m != "0")
        {
            return Err(AeLut::Unread);
        }
        match value("name") {
            Some("LUT") => {
                let file = value("LUT").ok_or(AeLut::Unread)?;
                // (Some name a .cube that is there as .itx.)
                let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
                match other(name) {
                    AeLut::Here(lut) => out = out.then(&lut.transform),
                    why => return Err(why),
                }
            }
            Some("Primary") => {
                let primary = primary(&values).ok_or(AeLut::Unread)?;
                if primary != Affine::IDENTITY {
                    out.push(ColorOp::Matrix(primary));
                }
            }
            _ => return Err(AeLut::Unread),
        }
    }
    Ok(out)
}

/// What a "Primary" step does: how strong the colours are around the luminance it says.
/// `None` where it does anything else.
fn primary(values: &[(&str, &str)]) -> Option<Affine> {
    let (mut saturation, mut weights) = (1., [0.299, 0.587, 0.114]);
    for (name, value) in values {
        // "D0", "N0.5": a letter, then the number.
        let number = value.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let number = number.parse::<f64>();
        let part = name.split('.').next()?;
        let usual = match part {
            "name" | "customname" | "visible" | "opacity" | "mask" | "vectormask" => continue,
            "parameters" | "placeholder" | "NeutralGray" | "lowMid" | "midHigh" => continue,
            // (Where the contrast turns, and which tab of its panel was open.)
            _ if part.starts_with("Pivot") || part.starts_with("Tab") => continue,
            "luminance" => {
                let axis = ["luminance.X", "luminance.Y", "luminance.Z"];
                weights[axis.iter().position(|a| a == name)?] = number.ok()?;
                continue;
            }
            // (Before the rest of the step and after it, of which there is nothing.)
            "Saturation" | "PostSat" => {
                saturation *= number.ok()?;
                continue;
            }
            "saturationLMH" | "postSaturationLMH" => 1.,
            _ => 0.,
        };
        if number.ok()? != usual {
            return None;
        }
    }
    let row = |to: usize| {
        let gray = weights.map(|w| w * (1. - saturation));
        std::array::from_fn(|from| gray[from] + if from == to { saturation } else { 0. })
    };
    Some(match saturation == 1. {
        true => Affine::IDENTITY,
        false => Affine::from_mat3([row(0), row(1), row(2)]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAY: &str = r#"<look><shaders>
      <shader><name>"Primary"</name><visible>"1"</visible><opacity>"1"</opacity><mask>"0"</mask>
        <parameters><gain.Z>"D0"</gain.Z><Saturation>"D1"</Saturation><PostSat>"D1"</PostSat>
        <Pivot>"N0.5"</Pivot></parameters></shader>
      <shader><name>"LUT"</name><visible>"1"</visible>
        <parameters><LUT>"Half.cube"</LUT></parameters></shader>
      <shader><name>"Primary"</name><visible>"1"</visible>
        <parameters><PostSat>"D0"</PostSat><luminance.X>"N0.25"</luminance.X>
        <luminance.Y>"N0.5"</luminance.Y><luminance.Z>"N0.25"</luminance.Z></parameters></shader>
      </shaders><LUT><size>"2"</size><data>"0000"</data></LUT></look>"#;

    /// One of `n` nodes a side, each at `f` of where it is, as `.itx`.
    fn itx(n: u32, encrypted: u32, f: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<u8> {
        let mut out = b"ITX3".to_vec();
        out.extend([n, 3, encrypted].iter().flat_map(|v| v.to_le_bytes()));
        out.extend(
            [0., 0., 0., 1., 1., 1_f32]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
        let at = |i: u32| i as f32 / (n - 1) as f32;
        for i in 0..n * n * n {
            let to = f([at(i % n), at(i / n % n), at(i / n / n)]);
            out.extend(to.iter().flat_map(|v| v.to_le_bytes()));
        }
        out
    }

    /// (All in one: where to look is said once for the whole program.)
    #[test]
    fn they_are_found_by_name_in_the_best_after_effects() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LOOKED: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!("bae-ae-luts-{}", std::process::id()));
        let half = |by: f32| format!("LUT_1D_SIZE 2\n0 0 0\n{by} {by} {by}\n");
        let write = |year: &str, file: &str, data: &[u8]| {
            let path = home.join(year).join("LUTs").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        };
        write("26", "Technical/Half.cube", half(0.5).as_bytes());
        write("25", "Technical/Half.cube", half(0.25).as_bytes());
        write("25", "Creative/Old.cube", half(0.75).as_bytes());
        write("26", "Creative/Gray.look", GRAY.as_bytes());
        let gain = GRAY.replace(r#"<gain.Z>"D0""#, r#"<gain.Z>"N0.2""#);
        write("26", "Creative/Gain.look", gain.as_bytes());
        let itself = GRAY.replace("Half.cube", "Itself.cube");
        write("26", "Creative/Itself.look", itself.as_bytes());
        write("26", "Legacy/Swap.itx", &itx(3, 0, |[r, g, b]| [b, g, r]));
        write("26", "Creative/Locked.itx", &itx(2, 1, |c| c));
        write("26", "Legacy/Script.ilut", b"red = in;");
        write("26", "Technical/Broken.cube", b"LUT_3D_SIZE 2\n0 0 0\n");
        let folders = home.clone();
        look_in(
            move |version| {
                LOOKED.fetch_add(1, Ordering::Relaxed);
                let years = match version {
                    Some(0) => &[][..],
                    Some(25) => &["25", "26"],
                    _ => &["26", "25"],
                };
                years.iter().map(|y| folders.join(y)).collect()
            },
            || {},
        );
        let color = [0.8, 0.4, 0.2];
        let of = |name: &str, version| match get(name, version) {
            AeLut::Here(lut) => Ok(lut
                .transform
                .apply_f64(color)
                .map(|v| (v * 1e4).round() / 1e4)),
            other => Err(format!("{other:?}")),
        };
        assert_eq!(of("Half", None), Ok([0.4, 0.2, 0.1]));
        assert_eq!(of("Half", Some(25)), Ok([0.2, 0.1, 0.05]));
        assert_eq!(of("Old", Some(26)), Ok([0.6, 0.3, 0.15]));
        // Its LUT, then no colour: 0.25 × 0.4 + 0.5 × 0.2 + 0.25 × 0.1.
        assert_eq!(of("Gray", None), Ok([0.225; 3]));
        assert_eq!(of("Swap", None), Ok([0.2, 0.4, 0.8]));
        for (name, version, why) in [
            ("Locked", None, "Locked"),
            ("Script", None, "Unread"),
            ("Gain", None, "Unread"),
            ("Itself", None, "NotThere"),
            ("Broken", None, "Unread"),
            ("Nobody's", None, "NotThere"),
            ("../Technical/Half", None, "NotThere"),
            ("Half", Some(0), "NoAe"),
        ] {
            assert_eq!(of(name, version), Err(why.to_owned()), "{name}");
        }
        // Looked for once, and in the background it is there soon.
        let looked = LOOKED.load(Ordering::Relaxed);
        assert_eq!(of("Half", None), Ok([0.4, 0.2, 0.1]));
        assert!(matches!(ask("Half", None), Some(AeLut::Here(_))));
        assert_eq!(LOOKED.load(Ordering::Relaxed), looked);
        assert!(!matches!(ask("Old", None), Some(AeLut::NotThere)));
        assert_eq!(of("Old", None), Ok([0.6, 0.3, 0.15]));
        std::fs::remove_dir_all(home).unwrap();
    }
}
