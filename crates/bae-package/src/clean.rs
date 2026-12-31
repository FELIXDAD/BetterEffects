//! A project that goes to other people ([`bae_model::Stage::visible_copy`]) says by itself
//! nothing of who made it and where. [`look`] reads what was written once more before the file
//! gets its name. What somebody wrote stays as it is, an expression that reads a file above
//! all, and so does a plug-in's own data: [`says_folders`] finds what of that names a folder,
//! for the user to know.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use bae_model::asset::{attrs, is_absolute};
use bae_model::project::{parse_manifest, project_zip, sublayer_file};
use bae_model::{AttrSpec, AuthorId, BaezAsset, ProjectError, Stage, Sublayer, SublayerId, Value};

use crate::pack::{MANIFEST_KEY, VIEW};
use crate::report::SaysFolder;

const MANIFEST: &str = "project.json";

/// Reads the project written at `file` by `author` again: in it is what is to be in it, with
/// `files`, and nothing else. `stays`: its footage stays where it is, so where that is may be
/// said.
pub(crate) fn look(
    file: &Path,
    author: &AuthorId,
    files: &[BaezAsset],
    stays: bool,
    expected: &bae_model::Project,
) -> Result<(), ProjectError> {
    let wrong = |what: &str| Err(ProjectError::NotKept(what.to_owned()));
    let opened = fs::File::open(file).map_err(|source| ProjectError::Io {
        path: file.to_owned(),
        source,
    })?;
    let mut zip = project_zip(&opened, file)?;
    let root = SublayerId::root();
    let layer = sublayer_file(&root);
    let names = zip.file_names();
    let names: Vec<String> = names
        .map(|name| name.map_or_else(|_| "?".to_owned(), |name| name.into_owned()))
        .collect();
    let known = |name: &&String| {
        **name == MANIFEST || **name == layer || files.iter().any(|f| f.name == **name)
    };
    if let Some(name) = names.iter().find(|name| !known(name)) {
        return wrong(name);
    }
    if names.len() != files.len() + 2 {
        return wrong("entries");
    }
    for asset in files {
        let size = fs::metadata(&asset.source)
            .map_err(|source| ProjectError::Io {
                path: asset.source.clone(),
                source,
            })?
            .len();
        if zip.by_name(&asset.name)?.size() != size {
            return wrong(&asset.name);
        }
    }
    let mut read = |name: &str| {
        let mut bytes = Vec::new();
        let mut entry = zip.by_name(name)?;
        entry
            .read_to_end(&mut bytes)
            .map_err(|source| ProjectError::Io {
                path: file.to_owned(),
                source,
            })?;
        Ok::<_, ProjectError>(bytes)
    };
    // Opening migrates version 1 to 2 in memory, even when no side documents were
    // written. Compare the actual on-disk manifest before applying that migration.
    let bytes = read(MANIFEST)?;
    let wanted = serde_json::to_vec_pretty(&expected.manifest)
        .map_err(|e| ProjectError::Manifest(e.to_string()))?;
    if bytes != wanted {
        return wrong(MANIFEST);
    }
    let mut manifest = parse_manifest(&bytes)?;
    if stays {
        manifest.path_mappings.clear();
    }
    let known = |key: &String| [MANIFEST_KEY, VIEW].contains(&key.as_str());
    let json = serde_json::to_vec(&manifest).map_err(|e| ProjectError::Manifest(e.to_string()))?;
    if manifest.layer_stack != [root.clone()]
        || !manifest.path_mappings.is_empty()
        || !manifest.extra.keys().all(known)
        || names_folder(&json)
    {
        return wrong(MANIFEST);
    }
    let project = Sublayer::from_snapshot(root, &read(&layer)?)?;
    if project.authors().iter().any(|who| who != author.as_str()) {
        return wrong(&format!("{layer}, authors"));
    }
    let Some(want) = expected.stage.sublayer(&SublayerId::root()) else {
        return wrong(&layer);
    };
    let root = bae_model::PrimPath::root();
    if project.paths().count() != want.paths().count()
        || project.children(&root) != want.children(&root)
        || !project.meta_with_prefix("").eq(want.meta_with_prefix(""))
        || project.paths().any(|path| {
            project.spec(path) != want.spec(path) || project.children(path) != want.children(path)
        })
    {
        return wrong(&layer);
    }
    for path in project.paths().filter(|_| !stays) {
        let spec = project.spec(path).expect("listed");
        let places = [attrs::ORIGINAL, attrs::RELATIVE].iter();
        let places = places.filter_map(|attr| spec.attrs.get(attr)?.value.as_ref()?.as_str());
        let linked = spec.references.iter().filter_map(|r| r.project.as_deref());
        if places.chain(linked).any(is_absolute) {
            return wrong(path.as_str());
        }
    }
    Ok(())
}

/// What in `stage` names a folder of a computer, but for where footage is.
pub(crate) fn says_folders(stage: &Stage) -> Vec<SaysFolder> {
    let mut found = Vec::new();
    for path in stage.traverse() {
        for spec in stage.sublayers().filter_map(|layer| layer.spec(&path)) {
            for (attr, said) in &spec.attrs {
                if ![attrs::ORIGINAL, attrs::RELATIVE].contains(&attr.as_str()) && says_one(said) {
                    found.push(SaysFolder {
                        path: path.clone(),
                        attr: attr.as_str().to_owned(),
                    });
                }
            }
        }
    }
    found
}

fn says_one(said: &AttrSpec) -> bool {
    // (Every field by name: whoever adds one decides whether it can name a folder.)
    let AttrSpec {
        value,
        keyframes,
        expression,
    } = said;
    let keys = keyframes.values().map(|key| &key.value);
    value.iter().chain(keys).any(value_says)
        || expression
            .as_ref()
            .is_some_and(|e| names_folder(e.source.as_bytes()))
}

fn value_says(value: &Value) -> bool {
    match value {
        Value::String(text) | Value::Enum(text) => names_folder(text.as_bytes()),
        Value::TextDocument(text) => names_folder(text.text.as_bytes()),
        // A plug-in's, as Windows writes text, too.
        Value::Bytes(data) => {
            names_folder(data) || (0..2).any(|at| names_folder(&narrow(data, at)))
        }
        Value::Float(_)
        | Value::Int(_)
        | Value::Bool(_)
        | Value::Vec2(_)
        | Value::Vec3(_)
        | Value::Color(_)
        | Value::Bezier(_)
        | Value::AssetRef(_)
        | Value::PrimRef(_)
        | Value::FloatList(_)
        | Value::Time(_)
        | Value::FrameRate(_) => false,
    }
}

/// UTF-16 in `data` from `at` on, a byte for each character (255: none of ASCII).
fn narrow(data: &[u8], at: usize) -> Vec<u8> {
    let units = data.get(at..).unwrap_or_default().as_chunks::<2>().0;
    units
        .iter()
        .map(|unit| u8::try_from(u16::from_le_bytes(*unit)).map_or(255, |c| c.max(1)))
        .collect()
}

/// Whether there is a path in `text` that leads through a folder of a computer: on a disk of
/// Windows, a share, in somebody's home folder or on a volume. (`https://…` is none.)
fn names_folder(text: &[u8]) -> bool {
    // (Of several slashes the first: a plug-in's data can be millions of them.)
    let inside = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'\\');
    let begins = |at: usize| at == 0 || !inside(text[at - 1]);
    (0..text.len()).any(|at| begins(at) && path_at(&text[at..]))
}

fn path_at(text: &[u8]) -> bool {
    /// What comes after these is somebody's name, or a disk's.
    const ABOVE: [&[u8]; 5] = [b"Users", b"home", b"Volumes", b"mnt", b"media"];
    // (More than one after the other: a script and JSON write `\` as `\\`.)
    fn after_slashes(text: &[u8]) -> Option<&[u8]> {
        let n = text
            .iter()
            .take_while(|c| matches!(c, b'/' | b'\\'))
            .count();
        (n > 0).then(|| &text[n..])
    }
    // What is after the name `text` begins with.
    fn after_name(text: &[u8]) -> Option<&[u8]> {
        let part = |c: &&u8| **c >= b' ' && !b"/\\:*?\"<>|".contains(c);
        let n = text.iter().take(256).take_while(part).count();
        (1..256).contains(&n).then(|| &text[n..])
    }
    let folder = |text| after_slashes(text).and_then(after_name);
    match text {
        [disk, b':', rest @ ..] if disk.is_ascii_alphabetic() => {
            folder(rest).and_then(after_slashes).is_some()
        }
        [b'\\', b'\\', rest @ ..] if rest.first() != Some(&b'\\') => {
            let server = |c: &&u8| c.is_ascii_alphanumeric() || b"-_.".contains(c);
            let n = rest.iter().take_while(server).count();
            let share = folder(&rest[n..]).and_then(after_slashes);
            n > 1 && share.is_some() || above(text, &ABOVE, folder)
        }
        [b'/' | b'\\', ..] => above(text, &ABOVE, folder),
        _ => false,
    }
}

/// Whether `text`, which begins with a slash, is a path in one of the folders `above`.
fn above<'a>(
    text: &'a [u8],
    above: &[&[u8]],
    folder: impl Fn(&'a [u8]) -> Option<&'a [u8]>,
) -> bool {
    let slashes = text
        .iter()
        .take_while(|c| matches!(c, b'/' | b'\\'))
        .count();
    let first = &text[slashes..];
    let mut under = above.iter().filter_map(|name| first.strip_prefix(*name));
    under.any(|rest| folder(rest).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::{Op, PrimPath, PrimType, Project, Specifier};

    /// A file with more in it than it should have is not kept, and what was there before is.
    #[test]
    fn a_file_with_more_in_it_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.bae");
        let packer = AuthorId::new("system:package").unwrap();
        let looked = |project: &Project| {
            let verify = |file: &Path| look(file, &packer, &[], false, project);
            let before = fs::read(&file).ok();
            let written =
                project
                    .contents()
                    .write_verified_copy(&file, Default::default(), &verify);
            assert_eq!(written.is_err(), fs::read(&file).ok() == before);
            written.err().map(|error| error.to_string())
        };
        let made_by = |who: &AuthorId| {
            let mut project = Project::new();
            let make = Op::CreatePrim {
                path: PrimPath::new("/a").unwrap(),
                specifier: Specifier::Def,
                prim_type: Some(PrimType::FOLDER),
                index: None,
            };
            let made = project.stage.transact(who, "make", |tx| tx.apply(make));
            made.unwrap();
            project
        };
        assert_eq!(looked(&made_by(&packer)), None);
        let somebody = AuthorId::new("user:mei").unwrap();
        let refused = looked(&made_by(&somebody)).expect("somebody's name");
        assert!(refused.contains("authors"), "{refused}");
        for (key, value) in [("workspace", "Mine"), ("view", "/Users/me/a")] {
            let mut project = made_by(&packer);
            project.manifest.extra.insert(key.into(), value.into());
            let refused = looked(&project).expect(key);
            assert!(refused.contains(MANIFEST), "{refused}");
        }
        let mut two = made_by(&packer);
        let agent = Sublayer::new(SublayerId::new("agent/a").unwrap());
        two.stage.insert_sublayer(agent, 0).unwrap();
        assert!(looked(&two).is_some(), "another sublayer");
    }

    #[test]
    fn a_late_cancel_or_a_competing_write_keeps_the_destination() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.bae");
        fs::write(&file, "original").unwrap();
        let cancel = AtomicBool::new(false);
        let job = bae_model::WriteJob {
            cancel: Some(&cancel),
            ..Default::default()
        };
        let project = Project::new();
        let write = |stop| {
            project.contents().write_verified_copy(&file, job, &|_| {
                if stop {
                    cancel.store(true, Ordering::Release);
                } else {
                    fs::write(&file, "new work by a colleague").unwrap();
                }
                Ok(())
            })
        };
        assert!(matches!(write(true), Err(ProjectError::Cancelled)));
        assert_eq!(fs::read(&file).unwrap(), b"original");
        cancel.store(false, Ordering::Release);
        assert!(matches!(write(false), Err(ProjectError::OtherProject(_))));
        assert_eq!(fs::read(&file).unwrap(), b"new work by a colleague");
    }

    #[test]
    fn folders_are_found_wherever_they_are_said() {
        let yes = [
            r"C:\Users\Public\film.cube",
            "read E:/00_Work/Kunde/a.jsx first",
            r#"$.evalFile("C:\\Users\\Public\\a.jsx")"#,
            "#include '/Users/me/a.jsx'",
            "file:///Users/me/a.mov",
            r"\\nas\film\a.mov",
            "/Volumes/NAS",
            "// from /home/me/x.js\n5",
        ];
        for text in yes {
            assert!(names_folder(text.as_bytes()), "{text}");
            let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            for shift in [0, 1] {
                let mut data = vec![7; shift];
                data.extend(&wide);
                assert!(value_says(&Value::Bytes(data.into())), "{text}, {shift}");
            }
        }
        let no = [
            "",
            "Users and home",
            "https://example.com/Users/me/a",
            "http://example.com/home/x",
            "a/b/c, 1/2 and 3\\4",
            "/comps/main/layers/plate",
            r#"text.split("\\n\\t")"#,
            r"/^\\d+\\w+$/",
            "ratio 16:9/2",
            "C:film.cube",
            "../footage/a.mov",
        ];
        for text in no {
            assert!(!names_folder(text.as_bytes()), "{text}");
        }
        for byte in [0, b'/', b'\\', b'a'] {
            assert!(!value_says(&Value::Bytes(vec![byte; 4 << 20].into())));
        }
    }
}
